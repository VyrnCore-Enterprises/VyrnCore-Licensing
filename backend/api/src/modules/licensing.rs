//! The API used by licensed software, not by staff. The licence key is the credential;
//! the server alone decides whether a licence is valid. Nothing here is cacheable offline.
use super::licenses::{hash_key, log_event};
use crate::{
    error::{ApiError, ApiResult},
    http::AppState,
    validate,
};
use axum::{Json, extract::State, http::StatusCode};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Device {
    key: String,
    /// A stable identifier chosen by the software, 8-128 characters.
    device_id: String,
    #[serde(default)]
    device_name: String,
}

#[derive(Serialize, ToSchema)]
pub struct Validity {
    product_sku: String,
    product_name: String,
    expires_at: Option<DateTime<Utc>>,
    /// Feature key to limit (null: no limit).
    features: BTreeMap<String, Option<i64>>,
}

struct Found {
    id: Uuid,
    max_activations: i32,
}

async fn find(conn: &mut PgConnection, body: &Device) -> ApiResult<Found> {
    if !(8..=128).contains(&body.device_id.len()) {
        return Err(ApiError::invalid("device_id must be 8-128 characters"));
    }
    validate::max("device_name", &body.device_name, 100)?;
    let (id, max_activations) = sqlx::query_as(
        "SELECT id, max_activations FROM commerce.licenses WHERE key_hash = $1 FOR UPDATE",
    )
    .bind(hash_key(&body.key))
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "invalid_license",
            "unknown licence key",
        )
    })?;
    Ok(Found {
        id,
        max_activations,
    })
}

async fn state_of(conn: &mut PgConnection, license: Uuid) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT state FROM commerce.license_state WHERE id = $1")
        .bind(license)
        .fetch_one(conn)
        .await
}

fn refused(state: &str) -> ApiError {
    let code = match state {
        "revoked" => "license_revoked",
        "suspended" => "license_suspended",
        _ => "license_expired",
    };
    ApiError::forbidden(code, format!("the licence is {state}"))
}

async fn validity(conn: &mut PgConnection, license: Uuid) -> Result<Validity, sqlx::Error> {
    let (product_sku, product_name, expires_at, customer, product): (
        String,
        String,
        Option<DateTime<Utc>>,
        Uuid,
        Uuid,
    ) = sqlx::query_as(
        "SELECT p.sku, p.name, s.valid_until, l.customer_id, l.product_id
           FROM commerce.licenses l
           JOIN commerce.license_state s ON s.id = l.id
           JOIN commerce.products p ON p.id = l.product_id
          WHERE l.id = $1",
    )
    .bind(license)
    .fetch_one(&mut *conn)
    .await?;
    let features: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT a.feature_key,
                CASE WHEN bool_or(a.limit_value IS NULL) THEN NULL
                     ELSE sum(a.limit_value)::bigint END
           FROM commerce.entitlement_assignments a
           JOIN commerce.entitlement_state s ON s.id = a.id AND s.valid
          WHERE a.customer_id = $1 AND a.product_id = $2
          GROUP BY a.feature_key",
    )
    .bind(customer)
    .bind(product)
    .fetch_all(conn)
    .await?;
    Ok(Validity {
        product_sku,
        product_name,
        expires_at,
        features: features.into_iter().collect(),
    })
}

/// Binds a device to the licence. Repeating it for the same device is harmless.
#[utoipa::path(post, path = "/licensing/v1/activate", request_body = Device,
    responses((status = 200, body = Validity), (status = 403), (status = 404), (status = 409)))]
pub async fn activate(
    State(state): State<AppState>,
    Json(body): Json<Device>,
) -> ApiResult<Json<Validity>> {
    let mut tx = state.pool.begin().await?;
    // The licence row stays locked, so concurrent activations cannot pass the limit.
    let license = find(&mut tx, &body).await?;
    let current = state_of(&mut tx, license.id).await?;
    if current != "active" {
        log_event(
            &mut tx,
            license.id,
            &format!("activation_refused_{current}"),
        )
        .await?;
        tx.commit().await?;
        return Err(refused(&current));
    }
    let known = sqlx::query(
        "UPDATE commerce.license_activations SET last_seen_at = now()
          WHERE license_id = $1 AND device_id = $2 AND deactivated_at IS NULL",
    )
    .bind(license.id)
    .bind(&body.device_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !known {
        let used: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce.license_activations
              WHERE license_id = $1 AND deactivated_at IS NULL",
        )
        .bind(license.id)
        .fetch_one(&mut *tx)
        .await?;
        if used >= i64::from(license.max_activations) {
            log_event(&mut tx, license.id, "activation_refused_limit").await?;
            tx.commit().await?;
            return Err(ApiError::conflict(
                "activation_limit_reached",
                "every activation of this licence is in use",
            ));
        }
        sqlx::query(
            "INSERT INTO commerce.license_activations (license_id, device_id, device_name)
             VALUES ($1, $2, $3)",
        )
        .bind(license.id)
        .bind(&body.device_id)
        .bind(body.device_name.trim())
        .execute(&mut *tx)
        .await?;
        log_event(&mut tx, license.id, "activated").await?;
    }
    let result = validity(&mut tx, license.id).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[utoipa::path(post, path = "/licensing/v1/verify", request_body = Device,
    responses((status = 200, body = Validity), (status = 403), (status = 404)))]
pub async fn verify(
    State(state): State<AppState>,
    Json(body): Json<Device>,
) -> ApiResult<Json<Validity>> {
    let mut tx = state.pool.begin().await?;
    let license = find(&mut tx, &body).await?;
    let current = state_of(&mut tx, license.id).await?;
    if current != "active" {
        return Err(refused(&current));
    }
    let seen = sqlx::query(
        "UPDATE commerce.license_activations SET last_seen_at = now()
          WHERE license_id = $1 AND device_id = $2 AND deactivated_at IS NULL",
    )
    .bind(license.id)
    .bind(&body.device_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if seen == 0 {
        return Err(ApiError::forbidden(
            "not_activated",
            "this device is not activated",
        ));
    }
    let result = validity(&mut tx, license.id).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[utoipa::path(post, path = "/licensing/v1/deactivate", request_body = Device,
    responses((status = 204), (status = 404)))]
pub async fn deactivate(
    State(state): State<AppState>,
    Json(body): Json<Device>,
) -> ApiResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let license = find(&mut tx, &body).await?;
    let released = sqlx::query(
        "UPDATE commerce.license_activations SET deactivated_at = now()
          WHERE license_id = $1 AND device_id = $2 AND deactivated_at IS NULL",
    )
    .bind(license.id)
    .bind(&body.device_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if released == 1 {
        log_event(&mut tx, license.id, "deactivated").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
