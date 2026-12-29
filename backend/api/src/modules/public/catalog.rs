//! What is on sale on the website, and the customer's own profile.
use super::{Customer, Identity};
use crate::{
    error::{ApiError, ApiResult},
    http::AppState,
    validate,
};
use axum::{Json, extract::State, http::StatusCode};
use commerce_platform::audit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use uuid::Uuid;

/// Only products marked visible on the website, with their list prices (VAT excluded).
#[utoipa::path(get, path = "/public/v1/products", responses((status = 200)))]
pub async fn list_products(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let products: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                    'id', p.id, 'sku', p.sku, 'name', p.name, 'description', p.description,
                    'type', p.product_type, 'version', p.product_version,
                    'documentation_url', p.documentation_url,
                    'plans', (SELECT COALESCE(jsonb_agg(jsonb_build_object(
                                  'id', l.id, 'name', l.name, 'billing', l.billing,
                                  'interval_count', l.interval_count,
                                  'prices', (SELECT COALESCE(jsonb_agg(jsonb_build_object(
                                                 'currency', x.currency, 'amount', x.amount::text)
                                                 ORDER BY x.currency), '[]')
                                               FROM commerce.product_prices x
                                              WHERE x.plan_id = l.id AND x.valid_to IS NULL))
                                  ORDER BY l.name), '[]')
                                FROM commerce.pricing_plans l
                               WHERE l.product_id = p.id AND l.active AND l.customer_id IS NULL))
                    ORDER BY p.name), '[]')
           FROM commerce.products p
          WHERE p.status = 'active' AND p.available AND p.website_visible",
    )
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(products))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Profile {
    id: Uuid,
    kind: String,
    name: String,
    email: String,
    vat_number: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    /// person or company
    kind: String,
    name: String,
    email: String,
    #[serde(default)]
    vat_number: String,
    #[serde(default)]
    tax_code: String,
}

#[utoipa::path(get, path = "/public/v1/me", responses((status = 200, body = Profile), (status = 403)))]
pub async fn get_profile(
    Customer(id): Customer,
    State(state): State<AppState>,
) -> ApiResult<Json<Profile>> {
    let profile = sqlx::query_as(
        "SELECT id, kind, name, email, vat_number FROM commerce.customers WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(profile))
}

/// Creates the customer profile of a new website account. An existing customer is never
/// claimed this way: an administrator links it.
#[utoipa::path(post, path = "/public/v1/me", request_body = Registration,
    responses((status = 201), (status = 409), (status = 422)))]
pub async fn register(
    Identity(claims): Identity,
    State(state): State<AppState>,
    Json(body): Json<Registration>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    validate::one_of("kind", &body.kind, &["person", "company"])?;
    let name = validate::required("name", &body.name, 200)?;
    let email = validate::required("email", &body.email, 320)?;
    if !email.contains('@') {
        return Err(ApiError::invalid("email is not valid"));
    }
    validate::max("vat_number", &body.vat_number, 32)?;
    validate::max("tax_code", &body.tax_code, 32)?;
    let id = Uuid::new_v4();
    let tax_code = body.tax_code.trim().to_ascii_uppercase();
    let sealed = if tax_code.is_empty() {
        None
    } else {
        Some(
            state
                .cipher
                .encrypt(&tax_code, id.as_bytes())
                .map_err(|e| ApiError::storage(std::io::Error::other(e)))?,
        )
    };
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO commerce.customers (id, kind, name, email, vat_number, tax_code_enc,
             identity_issuer, identity_subject)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(&body.kind)
    .bind(name)
    .bind(email)
    .bind(body.vat_number.trim())
    .bind(sealed)
    .bind(state.integrations.verifier()?.issuer())
    .bind(&claims.sub)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: None,
            action: "customer.registered",
            entity_type: "customer",
            entity_id: id.to_string(),
            request_id: None,
            before: None,
            after: Some(json!({ "channel": "website" })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}
