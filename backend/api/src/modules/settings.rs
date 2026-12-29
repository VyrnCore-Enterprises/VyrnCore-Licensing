//! Company-wide commercial settings, protected by optimistic concurrency.
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
};
use axum::{Json, extract::State};
use commerce_platform::{audit, rbac::Permission};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    legal_name: String,
    vat_number: String,
    default_currency: String,
    /// Percentage as a decimal string, e.g. "22.0000".
    #[schema(value_type = String)]
    default_vat_rate: Decimal,
    /// Send back the version you read; a stale one is rejected.
    version: i32,
}

const SELECT: &str = "SELECT legal_name, vat_number, default_currency::text AS default_currency,
    default_vat_rate, version FROM commerce.commercial_settings";

#[utoipa::path(get, path = "/admin/v1/settings", responses((status = 200, body = Settings)))]
pub async fn get_settings(auth: Auth, State(state): State<AppState>) -> ApiResult<Json<Settings>> {
    auth.require(Permission::SettingsRead)?;
    Ok(Json(sqlx::query_as(SELECT).fetch_one(&state.pool).await?))
}

#[utoipa::path(put, path = "/admin/v1/settings", request_body = Settings,
    responses((status = 200, body = Settings), (status = 403), (status = 409), (status = 422)))]
pub async fn update_settings(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<Settings>,
) -> ApiResult<Json<Settings>> {
    auth.require(Permission::SettingsWrite)?;
    validate(&body)?;

    let mut tx = state.pool.begin().await?;
    let before: Settings = sqlx::query_as(
        "SELECT legal_name, vat_number, default_currency::text AS default_currency,
                default_vat_rate, version
           FROM commerce.commercial_settings FOR UPDATE",
    )
    .fetch_one(&mut *tx)
    .await?;
    if before.version != body.version {
        return Err(ApiError::conflict(
            "stale_version",
            "the settings were changed by someone else; reload and try again",
        ));
    }
    sqlx::query(
        "UPDATE commerce.commercial_settings
            SET legal_name = $1, vat_number = $2, default_currency = $3,
                default_vat_rate = $4, version = version + 1, updated_by = $5",
    )
    .bind(body.legal_name.trim())
    .bind(body.vat_number.trim())
    .bind(&body.default_currency)
    .bind(body.default_vat_rate)
    .bind(auth.principal.user_id)
    .execute(&mut *tx)
    .await?;
    let after: Settings = sqlx::query_as(SELECT).fetch_one(&mut *tx).await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: Some(auth.principal.user_id),
            action: "settings.update",
            entity_type: "commercial_settings",
            entity_id: "singleton".into(),
            request_id: auth.request_id.as_deref(),
            before: serde_json::to_value(&before).ok(),
            after: serde_json::to_value(&after).ok(),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(after))
}

/// Used by the order module for products without their own rate.
pub(crate) async fn default_vat_rate(
    conn: &mut sqlx::PgConnection,
) -> Result<Decimal, sqlx::Error> {
    sqlx::query_scalar("SELECT default_vat_rate FROM commerce.commercial_settings")
        .fetch_one(conn)
        .await
}

fn validate(s: &Settings) -> ApiResult<()> {
    if s.legal_name.len() > 200 {
        return Err(ApiError::invalid("legal_name is too long"));
    }
    if s.vat_number.len() > 32 {
        return Err(ApiError::invalid("vat_number is too long"));
    }
    if s.default_currency.len() != 3 || !s.default_currency.bytes().all(|b| b.is_ascii_uppercase())
    {
        return Err(ApiError::invalid(
            "default_currency must be a 3-letter ISO 4217 code",
        ));
    }
    let rate = s.default_vat_rate;
    if rate < Decimal::ZERO || rate > Decimal::ONE_HUNDRED || rate.normalize().scale() > 4 {
        return Err(ApiError::invalid(
            "default_vat_rate must be 0-100 with at most 4 decimals",
        ));
    }
    Ok(())
}
