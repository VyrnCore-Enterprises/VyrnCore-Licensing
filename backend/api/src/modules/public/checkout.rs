//! Website orders and their payment on the provider's page.
use super::Customer;
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, idempotency_key},
    modules::{
        fulfilment,
        integrations::stripe::{SessionRequest, Stripe},
        order_store::{self, NewOrder},
        orders, pricing,
    },
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Line {
    plan_id: Uuid,
    quantity: i32,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Cart {
    currency: String,
    /// card or bank_transfer
    payment_method: String,
    coupon_code: Option<String>,
    items: Vec<Line>,
}

fn provider(state: &AppState) -> ApiResult<Arc<Stripe>> {
    state.integrations.stripe.clone().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "payments_unavailable",
            "card payments are not configured",
        )
    })
}

/// Places an order for the signed-in customer. Prices come from the price list only.
#[utoipa::path(post, path = "/public/v1/checkout", request_body = Cart,
    params(("Idempotency-Key" = String, Header, description = "Unique per intended order")),
    responses((status = 201), (status = 422), (status = 503)))]
pub async fn checkout(
    Customer(customer): Customer,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Cart>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let key = idempotency_key(&headers)?;
    if !matches!(body.payment_method.as_str(), "card" | "bank_transfer") {
        return Err(ApiError::invalid(
            "payment_method must be card or bank_transfer",
        ));
    }
    if body.payment_method == "card" {
        provider(&state)?;
    }
    let serialised = serde_json::to_vec(&body).map_err(|_| ApiError::invalid("invalid cart"))?;
    let hash = format!("{:x}", Sha256::digest(serialised));

    let mut tx = state.pool.begin().await?;
    // One order at a time per customer, so a repeated key finds the first one.
    sqlx::query("SELECT 1 FROM commerce.customers WHERE id = $1 FOR UPDATE")
        .bind(customer)
        .execute(&mut *tx)
        .await?;
    let existing: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, number, web_hash FROM commerce.orders WHERE customer_id = $1 AND web_key = $2",
    )
    .bind(customer)
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    let (id, number) = match existing {
        Some((id, number, stored)) => {
            if stored != hash {
                return Err(ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "idempotency_key_reused",
                    "this Idempotency-Key was used for a different order",
                ));
            }
            (id, number)
        }
        None => {
            let lines: Vec<(Uuid, i32)> =
                body.items.iter().map(|i| (i.plan_id, i.quantity)).collect();
            let hidden: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM commerce.pricing_plans l
                   JOIN commerce.products p ON p.id = l.product_id
                  WHERE l.id = ANY($1) AND NOT p.website_visible",
            )
            .bind(lines.iter().map(|l| l.0).collect::<Vec<_>>())
            .fetch_one(&mut *tx)
            .await?;
            if hidden > 0 {
                return Err(ApiError::invalid("a plan is not on sale in this currency"));
            }
            let priced = orders::price_web(
                &mut tx,
                customer,
                &body.currency,
                &body.payment_method,
                body.coupon_code.clone(),
                &lines,
            )
            .await?;
            let (id, number) = order_store::insert(
                &mut tx,
                NewOrder {
                    customer_id: customer,
                    billing: priced.billing,
                    currency: &body.currency,
                    payment_method: &body.payment_method,
                    coupon_id: priced.coupon_id,
                    discount_id: priced.discount_id,
                    notes: "",
                    created_by: None,
                    subscription_id: None,
                },
                &priced.quote,
            )
            .await?;
            if let Some(coupon) = priced.coupon_id {
                pricing::count_redemption(&mut tx, coupon, 1).await?;
            }
            sqlx::query("UPDATE commerce.orders SET web_key = $2, web_hash = $3 WHERE id = $1")
                .bind(id)
                .bind(&key)
                .bind(&hash)
                .execute(&mut *tx)
                .await?;
            // A free order is complete as it is.
            fulfilment::settle(&mut tx, id, None).await?;
            (id, number)
        }
    };
    tx.commit().await?;

    let payment_url = match body.payment_method.as_str() {
        "card" => match payment_page(&state, customer, id).await? {
            Page::Open(url) => Some(url),
            Page::Processing | Page::NothingDue => None,
        },
        _ => None,
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "number": number, "payment_url": payment_url })),
    ))
}

/// A payment page for an unpaid order of this customer, including renewals.
#[utoipa::path(post, path = "/public/v1/orders/{id}/pay", params(("id" = Uuid, Path)),
    responses((status = 200), (status = 404), (status = 409), (status = 503)))]
pub async fn pay(
    Customer(customer): Customer,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let url = match payment_page(&state, customer, id).await? {
        Page::Open(url) => Some(url),
        Page::NothingDue => None,
        Page::Processing => {
            return Err(ApiError::conflict(
                "payment_processing",
                "a payment for this order is being processed",
            ));
        }
    };
    Ok(Json(json!({ "payment_url": url })))
}

enum Page {
    Open(String),
    /// Paid with a delayed method: the money is on its way.
    Processing,
    NothingDue,
}

/// The open page of the order, or a new one for what is still due.
async fn payment_page(state: &AppState, customer: Uuid, order: Uuid) -> ApiResult<Page> {
    let stripe = provider(state)?;
    let _slot = stripe.calls.try_acquire().map_err(|_| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "payments_busy",
            "too many payments are starting, retry shortly",
        )
    })?;
    let mut tx = state.pool.begin().await?;
    // The lock keeps two requests from opening two payments for the same money.
    let (number, currency, total, status, closed): (String, String, Decimal, String, bool) =
        sqlx::query_as(
            "SELECT number, currency::text, total, status, deprovisioned_at IS NOT NULL
               FROM commerce.orders WHERE id = $1 AND customer_id = $2 FOR UPDATE",
        )
        .bind(order)
        .bind(customer)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if status == "cancelled" || closed {
        return Err(ApiError::conflict("order_closed", "the order is closed"));
    }
    if fulfilment::renews_ended_subscription(&mut tx, order).await? {
        return Err(ApiError::conflict(
            "subscription_ended",
            "the subscription has ended",
        ));
    }
    let open: Option<(String, bool)> = sqlx::query_as(
        "SELECT s.url, s.expires_at = 'infinity' FROM commerce.checkout_sessions s
           JOIN commerce.payments p ON p.id = s.payment_id
          WHERE p.order_id = $1 AND p.status = 'pending' AND s.expires_at > now()
          LIMIT 1",
    )
    .bind(order)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((url, processing)) = open {
        return Ok(if processing {
            Page::Processing
        } else {
            Page::Open(url)
        });
    }
    // A pending bank transfer recorded by staff counts: never ask for the same money twice.
    let (committed, attempts): (Decimal, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(p.amount - COALESCE(
                    (SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0))
                    FILTER (WHERE p.status = 'succeeded'
                            OR (p.status = 'pending' AND p.provider = 'manual')), 0),
                count(*) FILTER (WHERE p.provider <> 'manual')
           FROM commerce.payments p WHERE p.order_id = $1",
    )
    .bind(order)
    .fetch_one(&mut *tx)
    .await?;
    let due = total - committed;
    if due <= Decimal::ZERO {
        return Ok(Page::NothingDue);
    }
    // An expired page not yet reported by the provider must not stay pending.
    sqlx::query(
        "UPDATE commerce.payments SET status = 'failed', settled_at = now()
          WHERE order_id = $1 AND status = 'pending' AND provider <> 'manual'",
    )
    .bind(order)
    .execute(&mut *tx)
    .await?;
    let session = stripe
        .create_session(SessionRequest {
            order_id: &order.to_string(),
            order_number: &number,
            amount: due,
            currency: &currency,
            site_url: &state.integrations.site_url,
            // The same attempt, retried, gets the same session from the provider.
            idempotency_key: &format!("order-{order}-{attempts}-{}", due.normalize()),
        })
        .await
        .map_err(|error| {
            tracing::error!(%error, "payment provider error");
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "payment_provider_error",
                "the payment provider did not accept the request",
            )
        })?;
    let payment: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.payments (order_id, amount, currency, method, status, provider,
             provider_reference)
         VALUES ($1, $2, $3, 'card', 'pending', 'stripe', $4) RETURNING id",
    )
    .bind(order)
    .bind(due)
    .bind(&currency)
    .bind(&session.id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO commerce.checkout_sessions (payment_id, url, expires_at) VALUES ($1, $2, $3)",
    )
    .bind(payment)
    .bind(&session.url)
    .bind(session.expires_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Page::Open(session.url))
}
