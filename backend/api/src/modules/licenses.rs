//! Licence administration. Keys are random, shown once and stored only as a hash.
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
    validate,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// 125 bits of randomness, without the letters that are easy to misread.
fn new_key() -> ApiResult<String> {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut random = [0u8; 25];
    getrandom::fill(&mut random)
        .map_err(|e| ApiError::storage(std::io::Error::other(e.to_string())))?;
    let mut key = String::from("VC");
    for (i, byte) in random.iter().enumerate() {
        if i % 5 == 0 {
            key.push('-');
        }
        key.push(ALPHABET[usize::from(byte & 31)] as char);
    }
    Ok(key)
}

pub fn hash_key(key: &str) -> String {
    format!("{:x}", Sha256::digest(key.trim().to_ascii_uppercase()))
}

pub async fn log_event(
    conn: &mut PgConnection,
    license: Uuid,
    event: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO commerce.license_events (license_id, event) VALUES ($1, $2)")
        .bind(license)
        .bind(event)
        .execute(conn)
        .await?;
    Ok(())
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct License {
    id: Uuid,
    customer_id: Uuid,
    customer_name: String,
    product_name: String,
    /// Last characters of the key; empty until a key is generated.
    key_hint: String,
    status: String,
    max_activations: i32,
    active_activations: i64,
    expires_at: Option<DateTime<Utc>>,
    subscription_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Activation {
    id: Uuid,
    device_id: String,
    device_name: String,
    activated_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    deactivated_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Event {
    event: String,
    occurred_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct LicenseDetail {
    #[serde(flatten)]
    license: License,
    activations: Vec<Activation>,
    events: Vec<Event>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    customer_id: Option<Uuid>,
    /// Text to look for.
    q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LicenseInput {
    customer_id: Uuid,
    product_id: Uuid,
    max_activations: i32,
    expires_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusChange {
    status: String,
    #[serde(default)]
    reason: String,
}

const COLUMNS: &str = "l.id, l.customer_id, c.name AS customer_name, p.name AS product_name,
    l.key_hint, s.state AS status, l.max_activations,
    (SELECT count(*) FROM commerce.license_activations a
      WHERE a.license_id = l.id AND a.deactivated_at IS NULL) AS active_activations,
    s.valid_until AS expires_at, l.subscription_id
    FROM commerce.licenses l
    JOIN commerce.license_state s ON s.id = l.id
    JOIN commerce.customers c ON c.id = l.customer_id
    JOIN commerce.products p ON p.id = l.product_id";

#[utoipa::path(get, path = "/admin/v1/licenses", params(Filter, validate::Paging),
    responses((status = 200, body = [License])))]
pub async fn list_licenses(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<License>>> {
    auth.require(Permission::LicensesRead)?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE ($1::uuid IS NULL OR l.customer_id = $1)
            AND ($2::text IS NULL OR strpos(lower(c.name), lower($2)) > 0
                 OR strpos(lower(p.name), lower($2)) > 0
                 OR strpos(lower(l.key_hint), lower($2)) > 0)
          ORDER BY l.created_at DESC, l.id LIMIT $3 OFFSET $4"
    )))
    .bind(filter.customer_id)
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/licenses/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = LicenseDetail), (status = 404)))]
pub async fn get_license(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<LicenseDetail>> {
    auth.require(Permission::LicensesRead)?;
    let license = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE l.id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let activations = sqlx::query_as(
        "SELECT id, device_id, device_name, activated_at, last_seen_at, deactivated_at
           FROM commerce.license_activations WHERE license_id = $1
          ORDER BY activated_at DESC LIMIT 200",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let events = sqlx::query_as(
        "SELECT event, occurred_at FROM commerce.license_events WHERE license_id = $1
          ORDER BY id DESC LIMIT 200",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(LicenseDetail {
        license,
        activations,
        events,
    }))
}

/// Issued by hand, outside any order (partner, replacement, internal use).
#[utoipa::path(post, path = "/admin/v1/licenses", request_body = LicenseInput,
    responses((status = 201), (status = 403), (status = 422)))]
pub async fn create_license(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<LicenseInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::LicensesWrite)?;
    if !(1..=100_000).contains(&body.max_activations) {
        return Err(ApiError::invalid("max_activations must be 1-100000"));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.licenses (customer_id, product_id, max_activations, expires_at)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(body.customer_id)
    .bind(body.product_id)
    .bind(body.max_activations)
    .bind(body.expires_at)
    .fetch_one(&mut *tx)
    .await?;
    log_event(&mut tx, id, "issued").await?;
    auth.audit(
        &mut tx,
        "license.create",
        "license",
        id,
        None,
        Some(json!({ "customer_id": body.customer_id, "product_id": body.product_id })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Returns a new key, once. A previous key of the licence stops working.
#[utoipa::path(post, path = "/admin/v1/licenses/{id}/key", params(("id" = Uuid, Path)),
    responses((status = 200), (status = 404), (status = 409)))]
pub async fn generate_key(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    auth.require(Permission::LicensesWrite)?;
    let mut tx = state.pool.begin().await?;
    let key = issue_key(&mut tx, id).await?;
    auth.audit(&mut tx, "license.key_generated", "license", id, None, None)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({ "key": key })))
}

/// Replaces the key of a licence; only its hash and last characters are kept.
pub async fn issue_key(conn: &mut PgConnection, id: Uuid) -> ApiResult<String> {
    let status: String =
        sqlx::query_scalar("SELECT status FROM commerce.licenses WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(ApiError::not_found)?;
    if status == "revoked" {
        return Err(ApiError::conflict(
            "license_revoked",
            "the licence is revoked",
        ));
    }
    let key = new_key()?;
    sqlx::query("UPDATE commerce.licenses SET key_hash = $2, key_hint = $3 WHERE id = $1")
        .bind(id)
        .bind(hash_key(&key))
        .bind(&key[key.len() - 5..])
        .execute(&mut *conn)
        .await?;
    log_event(conn, id, "key_generated").await?;
    Ok(key)
}

#[utoipa::path(put, path = "/admin/v1/licenses/{id}/status", params(("id" = Uuid, Path)),
    request_body = StatusChange, responses((status = 204), (status = 404), (status = 409)))]
pub async fn set_license_status(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<StatusChange>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::LicensesWrite)?;
    validate::one_of("status", &body.status, &["active", "suspended", "revoked"])?;
    validate::max("reason", &body.reason, 500)?;
    let mut tx = state.pool.begin().await?;
    let current: String =
        sqlx::query_scalar("SELECT status FROM commerce.licenses WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(ApiError::not_found)?;
    if current == "revoked" {
        return Err(ApiError::conflict(
            "license_revoked",
            "a revocation is permanent",
        ));
    }
    sqlx::query("UPDATE commerce.licenses SET status = $2, revoked_reason = $3 WHERE id = $1")
        .bind(id)
        .bind(&body.status)
        .bind(if body.status == "revoked" {
            body.reason.trim()
        } else {
            ""
        })
        .execute(&mut *tx)
        .await?;
    log_event(&mut tx, id, &format!("status_{}", body.status)).await?;
    auth.audit(
        &mut tx,
        "license.status_changed",
        "license",
        id,
        Some(json!({ "status": current })),
        Some(json!({ "status": body.status, "reason": body.reason })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Frees the seat of a device that can no longer deactivate itself.
#[utoipa::path(put, path = "/admin/v1/activations/{id}/release", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404)))]
pub async fn release_activation(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::LicensesWrite)?;
    let mut tx = state.pool.begin().await?;
    let license: Uuid = sqlx::query_scalar(
        "UPDATE commerce.license_activations SET deactivated_at = now()
          WHERE id = $1 AND deactivated_at IS NULL RETURNING license_id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    log_event(&mut tx, license, "released").await?;
    auth.audit(
        &mut tx,
        "license.activation_released",
        "license",
        license,
        None,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_distinct_and_hashing_ignores_case() {
        let key = new_key().unwrap();
        assert_eq!(key.len(), 2 + 5 * 6);
        assert_ne!(key, new_key().unwrap());
        assert_eq!(
            hash_key(&key),
            hash_key(&format!(" {} ", key.to_lowercase()))
        );
    }
}
