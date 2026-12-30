//! What a customer is entitled to use, and the features each product grants.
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
use sqlx::PgPool;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Feature {
    id: Uuid,
    product_id: Uuid,
    key: String,
    name: String,
    limit_value: Option<i32>,
    active: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FeatureInput {
    product_id: Uuid,
    key: String,
    name: String,
    limit_value: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Active {
    active: bool,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Assignment {
    id: Uuid,
    customer_id: Uuid,
    customer_name: String,
    product_name: String,
    feature_key: String,
    limit_value: Option<i64>,
    source: String,
    valid: bool,
    valid_until: Option<DateTime<Utc>>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    customer_id: Option<Uuid>,
    product_id: Option<Uuid>,
    /// Customer, product or feature.
    q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct GrantInput {
    customer_id: Uuid,
    product_id: Uuid,
    feature_key: String,
    limit_value: Option<i64>,
    valid_until: Option<DateTime<Utc>>,
}

#[derive(Deserialize, IntoParams)]
pub struct CheckQuery {
    customer_id: Uuid,
    product_id: Uuid,
    /// Defaults to "access".
    feature: Option<String>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Check {
    pub granted: bool,
    /// Sum of the valid limits; null when unlimited or not granted.
    pub limit: Option<i64>,
    /// Null when it does not expire or is not granted.
    pub valid_until: Option<DateTime<Utc>>,
}

/// The server's answer to "may this customer use this?".
pub async fn check(
    pool: &PgPool,
    customer: Uuid,
    product: Uuid,
    feature: &str,
) -> Result<Check, sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*) > 0 AS granted,
                CASE WHEN bool_or(a.limit_value IS NULL) THEN NULL
                     ELSE sum(a.limit_value)::bigint END AS \"limit\",
                CASE WHEN bool_or(s.valid_until IS NULL) THEN NULL
                     ELSE max(s.valid_until) END AS valid_until
           FROM commerce.entitlement_assignments a
           JOIN commerce.entitlement_state s ON s.id = a.id AND s.valid
          WHERE a.customer_id = $1 AND a.product_id = $2 AND a.feature_key = $3",
    )
    .bind(customer)
    .bind(product)
    .bind(feature)
    .fetch_one(pool)
    .await
}

#[utoipa::path(get, path = "/admin/v1/features", params(Filter),
    responses((status = 200, body = [Feature])))]
pub async fn list_features(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
) -> ApiResult<Json<Vec<Feature>>> {
    auth.require(Permission::CatalogRead)?;
    let rows = sqlx::query_as(
        "SELECT id, product_id, key, name, limit_value, active FROM commerce.entitlements
          WHERE $1::uuid IS NULL OR product_id = $1 ORDER BY key",
    )
    .bind(filter.product_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// Applies to what is bought from now on.
#[utoipa::path(post, path = "/admin/v1/features", request_body = FeatureInput,
    responses((status = 201), (status = 409), (status = 422)))]
pub async fn create_feature(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<FeatureInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::CatalogWrite)?;
    let name = validate::required("name", &body.name, 100)?;
    check_key(&body.key)?;
    if body.key == "access" || body.limit_value.is_some_and(|l| l <= 0) {
        return Err(ApiError::invalid(
            "\"access\" is implicit and limits must be positive",
        ));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.entitlements (product_id, key, name, limit_value)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(body.product_id)
    .bind(&body.key)
    .bind(name)
    .bind(body.limit_value)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "feature.create",
        "feature",
        id,
        None,
        Some(json!({ "key": body.key })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

fn check_key(key: &str) -> ApiResult<()> {
    let valid = (2..=64).contains(&key.len())
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
    if !valid {
        return Err(ApiError::invalid(
            "a feature key uses lowercase letters, digits, dot and underscore",
        ));
    }
    Ok(())
}

#[utoipa::path(put, path = "/admin/v1/features/{id}/active", params(("id" = Uuid, Path)),
    request_body = Active, responses((status = 204), (status = 404)))]
pub async fn set_feature_active(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Active>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CatalogWrite)?;
    let mut tx = state.pool.begin().await?;
    let changed = sqlx::query("UPDATE commerce.entitlements SET active = $2 WHERE id = $1")
        .bind(id)
        .bind(body.active)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(ApiError::not_found());
    }
    auth.audit(
        &mut tx,
        "feature.active",
        "feature",
        id,
        None,
        Some(json!({ "active": body.active })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/admin/v1/entitlements", params(Filter, validate::Paging),
    responses((status = 200, body = [Assignment])))]
pub async fn list_assignments(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<Assignment>>> {
    auth.require(Permission::LicensesRead)?;
    let rows = sqlx::query_as(
        "SELECT a.id, a.customer_id, c.name AS customer_name, p.name AS product_name,
                a.feature_key, a.limit_value, a.source, s.valid, s.valid_until
           FROM commerce.entitlement_assignments a
           JOIN commerce.entitlement_state s ON s.id = a.id
           JOIN commerce.customers c ON c.id = a.customer_id
           JOIN commerce.products p ON p.id = a.product_id
          WHERE ($1::uuid IS NULL OR a.customer_id = $1) AND ($2::uuid IS NULL OR a.product_id = $2)
            AND ($3::text IS NULL OR strpos(lower(c.name), lower($3)) > 0
                 OR strpos(lower(p.name), lower($3)) > 0
                 OR strpos(lower(a.feature_key), lower($3)) > 0)
          ORDER BY a.valid_from DESC, a.feature_key, a.id LIMIT $4 OFFSET $5",
    )
    .bind(filter.customer_id)
    .bind(filter.product_id)
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/entitlements/check", params(CheckQuery),
    responses((status = 200, body = Check)))]
pub async fn check_entitlement(
    auth: Auth,
    State(state): State<AppState>,
    Query(query): Query<CheckQuery>,
) -> ApiResult<Json<Check>> {
    auth.require(Permission::LicensesRead)?;
    let feature = query.feature.as_deref().unwrap_or("access");
    Ok(Json(
        check(&state.pool, query.customer_id, query.product_id, feature).await?,
    ))
}

/// A manual grant, for what no order covers.
#[utoipa::path(post, path = "/admin/v1/entitlements", request_body = GrantInput,
    responses((status = 201), (status = 422)))]
pub async fn grant_entitlement(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<GrantInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::LicensesWrite)?;
    if body.feature_key != "access" {
        check_key(&body.feature_key)?;
    }
    if body.limit_value.is_some_and(|l| l <= 0) {
        return Err(ApiError::invalid("limits must be positive"));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.entitlement_assignments
             (customer_id, product_id, feature_key, limit_value, source, valid_until)
         VALUES ($1, $2, $3, $4, 'manual', $5) RETURNING id",
    )
    .bind(body.customer_id)
    .bind(body.product_id)
    .bind(&body.feature_key)
    .bind(body.limit_value)
    .bind(body.valid_until)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "entitlement.grant",
        "entitlement",
        id,
        None,
        Some(json!({ "customer_id": body.customer_id, "feature": body.feature_key })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/entitlements/{id}/revoke", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404)))]
pub async fn revoke_entitlement(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::LicensesWrite)?;
    let mut tx = state.pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE commerce.entitlement_assignments SET revoked_at = now()
          WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError::not_found());
    }
    auth.audit(&mut tx, "entitlement.revoke", "entitlement", id, None, None)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
