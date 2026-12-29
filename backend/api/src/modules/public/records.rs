//! The customer's own orders, subscriptions, licences and rights. Every query is
//! filtered by the customer of the token; a record of someone else is "not found".
use super::Customer;
use crate::{
    error::{ApiError, ApiResult},
    http::AppState,
    modules::{licenses, subscriptions},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use uuid::Uuid;

async fn rows(state: &AppState, sql: &'static str, customer: Uuid) -> ApiResult<Json<Value>> {
    let value: Value = sqlx::query_scalar(sql)
        .bind(customer)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(value))
}

#[utoipa::path(get, path = "/public/v1/orders", responses((status = 200)))]
pub async fn list_orders(
    Customer(customer): Customer,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    rows(
        &state,
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                    'id', o.id, 'number', o.number, 'status', o.status,
                    'currency', o.currency, 'total', o.total::text,
                    'paid', o.provisioned_at IS NOT NULL, 'created_at', o.created_at,
                    'items', (SELECT jsonb_agg(jsonb_build_object(
                                  'description', i.description, 'quantity', i.quantity,
                                  'total', i.total::text) ORDER BY i.line_no)
                                FROM commerce.order_items i WHERE i.order_id = o.id))
                    ORDER BY o.created_at DESC), '[]')
           FROM commerce.orders o WHERE o.customer_id = $1",
        customer,
    )
    .await
}

#[utoipa::path(get, path = "/public/v1/subscriptions", responses((status = 200)))]
pub async fn list_subscriptions(
    Customer(customer): Customer,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    rows(
        &state,
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                    'id', s.id, 'product', p.name, 'plan', l.name, 'status', s.status,
                    'auto_renew', s.auto_renew, 'current_period_end', s.current_period_end,
                    'currency', s.currency, 'unit_price', s.unit_price::text,
                    'quantity', s.quantity) ORDER BY s.created_at DESC), '[]')
           FROM commerce.subscriptions s
           JOIN commerce.products p ON p.id = s.product_id
           JOIN commerce.pricing_plans l ON l.id = s.plan_id
          WHERE s.customer_id = $1",
        customer,
    )
    .await
}

/// Stops the renewal; what was paid for stays until the end of the period.
#[utoipa::path(post, path = "/public/v1/subscriptions/{id}/cancel", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404), (status = 409)))]
pub async fn cancel_subscription(
    Customer(customer): Customer,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    subscriptions::cancel_for_customer(&state.pool, customer, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/public/v1/licenses", responses((status = 200)))]
pub async fn list_licenses(
    Customer(customer): Customer,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    rows(
        &state,
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                    'id', l.id, 'product', p.name, 'status', s.state, 'key_hint', l.key_hint,
                    'max_activations', l.max_activations,
                    'active_activations', (SELECT count(*) FROM commerce.license_activations a
                        WHERE a.license_id = l.id AND a.deactivated_at IS NULL),
                    'expires_at', s.valid_until)
                    ORDER BY p.name, l.id), '[]')
           FROM commerce.licenses l
           JOIN commerce.license_state s ON s.id = l.id
           JOIN commerce.products p ON p.id = l.product_id
          WHERE l.customer_id = $1",
        customer,
    )
    .await
}

/// A new key, shown once. A previous key of the licence stops working.
#[utoipa::path(post, path = "/public/v1/licenses/{id}/key", params(("id" = Uuid, Path)),
    responses((status = 200), (status = 404), (status = 409)))]
pub async fn license_key(
    Customer(customer): Customer,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let mut tx = state.pool.begin().await?;
    let owned: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM commerce.licenses WHERE id = $1 AND customer_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(customer)
    .fetch_optional(&mut *tx)
    .await?;
    if owned.is_none() {
        return Err(ApiError::not_found());
    }
    let key = licenses::issue_key(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(json!({ "key": key })))
}

#[utoipa::path(get, path = "/public/v1/entitlements", responses((status = 200)))]
pub async fn list_entitlements(
    Customer(customer): Customer,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    rows(
        &state,
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
                    'sku', p.sku, 'feature', e.feature_key, 'limit', e.limit_value,
                    'valid_until', s.valid_until) ORDER BY p.sku, e.feature_key), '[]')
           FROM commerce.entitlement_assignments e
           JOIN commerce.entitlement_state s ON s.id = e.id
           JOIN commerce.products p ON p.id = e.product_id
          WHERE e.customer_id = $1 AND s.valid",
        customer,
    )
    .await
}
