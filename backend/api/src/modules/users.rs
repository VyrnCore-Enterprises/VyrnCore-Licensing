//! Internal users and their roles. Every change is serialised and audited.
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use commerce_platform::{
    audit,
    rbac::{self, Permission, Principal, SUPER_ADMIN},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Role {
    key: String,
    name: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct User {
    id: Uuid,
    display_name: String,
    email: String,
    status: String,
    roles: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewUser {
    display_name: String,
    email: String,
    /// `sub` claim issued by the configured identity provider.
    subject: String,
    roles: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoleAssignment {
    roles: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusChange {
    status: String,
}

#[utoipa::path(get, path = "/admin/v1/roles", responses((status = 200, body = [Role])))]
pub async fn list_roles(auth: Auth, State(state): State<AppState>) -> ApiResult<Json<Vec<Role>>> {
    auth.require(Permission::UsersRead)?;
    let roles = sqlx::query_as("SELECT key, name FROM commerce.roles ORDER BY name")
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(roles))
}

// Internal staff only, so a fixed cap is enough; customer lists will paginate.
#[utoipa::path(get, path = "/admin/v1/users", responses((status = 200, body = [User])))]
pub async fn list_users(auth: Auth, State(state): State<AppState>) -> ApiResult<Json<Vec<User>>> {
    auth.require(Permission::UsersRead)?;
    let users = sqlx::query_as(
        "SELECT u.id, u.display_name, u.email, u.status,
                COALESCE(array_agg(r.role_key ORDER BY r.role_key)
                         FILTER (WHERE r.role_key IS NOT NULL), '{}') AS roles
           FROM commerce.users u
           LEFT JOIN commerce.user_roles r ON r.user_id = u.id
          GROUP BY u.id
          ORDER BY lower(u.display_name), u.id
          LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(users))
}

#[utoipa::path(post, path = "/admin/v1/users", request_body = NewUser,
    responses((status = 201), (status = 403), (status = 409), (status = 422)))]
pub async fn create_user(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<NewUser>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    auth.require(Permission::UsersManage)?;
    let name = body.display_name.trim();
    let email = body.email.trim();
    let subject = body.subject.trim();
    if name.is_empty() || name.len() > 200 {
        return Err(ApiError::invalid("display_name must be 1-200 characters"));
    }
    if email.len() > 320
        || email
            .find('@')
            .is_none_or(|i| i == 0 || i == email.len() - 1)
    {
        return Err(ApiError::invalid("email is not valid"));
    }
    if subject.is_empty() || subject.len() > 255 {
        return Err(ApiError::invalid("subject must be 1-255 characters"));
    }

    let mut tx = state.pool.begin().await?;
    lock_user_admin(&mut tx).await?;
    let actor = reload_actor(&mut tx, &state, &auth).await?;
    let roles = validate_roles(&mut tx, body.roles).await?;
    if roles.contains(SUPER_ADMIN) && !actor.is_super_admin() {
        return Err(super_admin_only());
    }
    let id = insert_user(&mut tx, state.verifier.issuer(), subject, email, name).await?;
    write_roles(&mut tx, id, &roles, actor.user_id).await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: Some(actor.user_id),
            action: "user.create",
            entity_type: "user",
            entity_id: id.to_string(),
            request_id: auth.request_id.as_deref(),
            before: None,
            after: Some(json!({ "display_name": name, "email": email, "roles": roles })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/users/{id}/roles", params(("id" = Uuid, Path)),
    request_body = RoleAssignment,
    responses((status = 204), (status = 403), (status = 404), (status = 409)))]
pub async fn set_roles(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<RoleAssignment>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::UsersManage)?;
    let mut tx = state.pool.begin().await?;
    lock_user_admin(&mut tx).await?;
    let actor = reload_actor(&mut tx, &state, &auth).await?;
    forbid_self(&actor, id)?;
    let (_, before) = find_user(&mut tx, id).await?;
    let after = validate_roles(&mut tx, body.roles).await?;
    if before.contains(SUPER_ADMIN) != after.contains(SUPER_ADMIN) && !actor.is_super_admin() {
        return Err(super_admin_only());
    }
    sqlx::query("DELETE FROM commerce.user_roles WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    write_roles(&mut tx, id, &after, actor.user_id).await?;
    ensure_super_admin_remains(&mut tx).await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: Some(actor.user_id),
            action: "user.roles_changed",
            entity_type: "user",
            entity_id: id.to_string(),
            request_id: auth.request_id.as_deref(),
            before: Some(json!({ "roles": before })),
            after: Some(json!({ "roles": after })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/admin/v1/users/{id}/status", params(("id" = Uuid, Path)),
    request_body = StatusChange,
    responses((status = 204), (status = 403), (status = 404), (status = 409)))]
pub async fn set_status(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<StatusChange>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::UsersManage)?;
    if !["active", "disabled"].contains(&body.status.as_str()) {
        return Err(ApiError::invalid("status must be active or disabled"));
    }
    let mut tx = state.pool.begin().await?;
    lock_user_admin(&mut tx).await?;
    let actor = reload_actor(&mut tx, &state, &auth).await?;
    forbid_self(&actor, id)?;
    let (before, roles) = find_user(&mut tx, id).await?;
    if roles.contains(SUPER_ADMIN) && !actor.is_super_admin() {
        return Err(super_admin_only());
    }
    sqlx::query("UPDATE commerce.users SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(&body.status)
        .execute(&mut *tx)
        .await?;
    ensure_super_admin_remains(&mut tx).await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: Some(actor.user_id),
            action: "user.status_changed",
            entity_type: "user",
            entity_id: id.to_string(),
            request_id: auth.request_id.as_deref(),
            before: Some(json!({ "status": before })),
            after: Some(json!({ "status": body.status })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Serialises user administration until the transaction ends.
pub(crate) async fn lock_user_admin(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('commerce.user_admin'))")
        .execute(conn)
        .await?;
    Ok(())
}

pub(crate) async fn active_super_admins(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM commerce.user_roles r
           JOIN commerce.users u ON u.id = r.user_id
          WHERE r.role_key = $1 AND u.status = 'active'",
    )
    .bind(SUPER_ADMIN)
    .fetch_one(conn)
    .await
}

pub(crate) async fn insert_user(
    conn: &mut PgConnection,
    issuer: &str,
    subject: &str,
    email: &str,
    name: &str,
) -> Result<Uuid, sqlx::Error> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.users (display_name, email) VALUES ($1, $2) RETURNING id",
    )
    .bind(name)
    .bind(email)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO commerce.external_identity_references (user_id, issuer, subject)
         VALUES ($1, $2, $3)",
    )
    .bind(id)
    .bind(issuer)
    .bind(subject)
    .execute(conn)
    .await?;
    Ok(id)
}

/// The actor may have been demoted while waiting for the lock: check again.
async fn reload_actor(
    conn: &mut PgConnection,
    state: &AppState,
    auth: &Auth,
) -> ApiResult<Principal> {
    rbac::load_principal(conn, state.verifier.issuer(), &auth.subject)
        .await?
        .filter(|p| p.can(Permission::UsersManage))
        .ok_or_else(|| {
            ApiError::forbidden("permission_denied", "permission users.manage is required")
        })
}

async fn validate_roles(
    conn: &mut PgConnection,
    requested: Vec<String>,
) -> ApiResult<BTreeSet<String>> {
    let requested: BTreeSet<String> = requested.into_iter().collect();
    let known: Vec<String> = sqlx::query_scalar("SELECT key FROM commerce.roles")
        .fetch_all(conn)
        .await?;
    if let Some(unknown) = requested.iter().find(|r| !known.contains(r)) {
        return Err(ApiError::invalid(format!("unknown role {unknown}")));
    }
    Ok(requested)
}

async fn write_roles(
    conn: &mut PgConnection,
    user: Uuid,
    roles: &BTreeSet<String>,
    granted_by: Uuid,
) -> Result<(), sqlx::Error> {
    for role in roles {
        sqlx::query(
            "INSERT INTO commerce.user_roles (user_id, role_key, granted_by) VALUES ($1, $2, $3)",
        )
        .bind(user)
        .bind(role)
        .bind(granted_by)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn find_user(conn: &mut PgConnection, id: Uuid) -> ApiResult<(String, BTreeSet<String>)> {
    let status: String = sqlx::query_scalar("SELECT status FROM commerce.users WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let roles: Vec<String> =
        sqlx::query_scalar("SELECT role_key FROM commerce.user_roles WHERE user_id = $1")
            .bind(id)
            .fetch_all(conn)
            .await?;
    Ok((status, roles.into_iter().collect()))
}

async fn ensure_super_admin_remains(conn: &mut PgConnection) -> ApiResult<()> {
    if active_super_admins(conn).await? == 0 {
        return Err(ApiError::conflict(
            "last_super_admin",
            "at least one active Super Administrator is required",
        ));
    }
    Ok(())
}

fn forbid_self(actor: &Principal, target: Uuid) -> ApiResult<()> {
    if actor.user_id == target {
        return Err(ApiError::forbidden(
            "self_modification",
            "you cannot change your own roles or status",
        ));
    }
    Ok(())
}

fn super_admin_only() -> ApiError {
    ApiError::forbidden(
        "permission_denied",
        "only a Super Administrator can do this",
    )
}
