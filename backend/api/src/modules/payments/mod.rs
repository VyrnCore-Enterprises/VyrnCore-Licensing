//! Payments and refunds. Recording money is what activates orders.
pub mod provider;

use super::{fulfilment, pricing};
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth, idempotency_key},
    validate,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use provider::{EventOutcome, ProviderEvent};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Payment {
    id: Uuid,
    order_id: Uuid,
    order_number: String,
    billing_name: String,
    #[schema(value_type = String)]
    amount: Decimal,
    #[schema(value_type = String)]
    refunded: Decimal,
    currency: String,
    method: String,
    status: String,
    provider: String,
    provider_reference: String,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    order_id: Option<Uuid>,
    customer_id: Option<Uuid>,
    status: Option<String>,
    /// Order number, customer name or provider reference.
    q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentInput {
    order_id: Uuid,
    #[schema(value_type = String)]
    amount: Decimal,
    method: String,
    /// `succeeded` when the money is in, `pending` while waiting for it.
    status: String,
    #[serde(default)]
    reference: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    status: String,
    #[serde(default)]
    reference: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RefundInput {
    #[schema(value_type = String)]
    amount: Decimal,
    reason: String,
}

fn money(value: Decimal) -> ApiResult<()> {
    validate::amount("amount", value)?;
    if value <= Decimal::ZERO || value.normalize().scale() > 2 {
        return Err(ApiError::invalid(
            "amount must be positive with at most 2 decimals",
        ));
    }
    Ok(())
}

#[utoipa::path(get, path = "/admin/v1/payments", params(Filter, validate::Paging),
    responses((status = 200, body = [Payment])))]
pub async fn list_payments(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<Payment>>> {
    auth.require(Permission::PaymentsRead)?;
    let rows = sqlx::query_as(
        "SELECT p.id, p.order_id, o.number AS order_number, o.billing_name, p.amount,
                COALESCE((SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0)
                    AS refunded,
                p.currency::text AS currency, p.method, p.status, p.provider,
                p.provider_reference, p.created_at
           FROM commerce.payments p JOIN commerce.orders o ON o.id = p.order_id
          WHERE ($1::uuid IS NULL OR p.order_id = $1) AND ($2::uuid IS NULL OR o.customer_id = $2)
            AND ($3::text IS NULL OR p.status = $3)
            AND ($4::text IS NULL OR strpos(lower(o.number), lower($4)) > 0
                 OR strpos(lower(o.billing_name), lower($4)) > 0
                 OR strpos(lower(p.provider_reference), lower($4)) > 0)
          ORDER BY p.created_at DESC, p.id LIMIT $5 OFFSET $6",
    )
    .bind(filter.order_id)
    .bind(filter.customer_id)
    .bind(filter.status.filter(|s| !s.is_empty()))
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

fn key_reused() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency_key_reused",
        "this Idempotency-Key was used for a different operation",
    )
}

#[utoipa::path(post, path = "/admin/v1/payments", request_body = PaymentInput,
    params(("Idempotency-Key" = String, Header, description = "Unique per intended payment")),
    responses((status = 201), (status = 409), (status = 422)))]
pub async fn record_payment(
    auth: Auth,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PaymentInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::PaymentsWrite)?;
    let key = idempotency_key(&headers)?;
    money(body.amount)?;
    validate::one_of(
        "method",
        &body.method,
        &["bank_transfer", "card", "cash", "other"],
    )?;
    validate::one_of("status", &body.status, &["succeeded", "pending"])?;
    validate::max("reference", &body.reference, 200)?;

    let mut tx = state.pool.begin().await?;
    // The order lock serialises payments, so together they can never exceed the total.
    let (status, currency, total, revoked): (String, String, Decimal, bool) = sqlx::query_as(
        "SELECT status, currency::text, total, deprovisioned_at IS NOT NULL
           FROM commerce.orders WHERE id = $1 FOR UPDATE",
    )
    .bind(body.order_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::invalid("order not found"))?;
    let existing: Option<(Uuid, Uuid, Decimal)> = sqlx::query_as(
        "SELECT id, order_id, amount FROM commerce.payments WHERE idempotency_key = $1",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((id, order, amount)) = existing {
        if order != body.order_id || amount != body.amount {
            return Err(key_reused());
        }
        return Ok((StatusCode::CREATED, Json(json!({ "id": id }))));
    }
    if status == "cancelled" || revoked {
        return Err(ApiError::conflict(
            "order_closed",
            "a cancelled or refunded order cannot be paid",
        ));
    }
    if fulfilment::renews_ended_subscription(&mut tx, body.order_id).await? {
        return Err(ApiError::conflict(
            "subscription_ended",
            "the subscription has ended: refund what was collected for this renewal",
        ));
    }
    let committed: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(p.amount - COALESCE(
                    (SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0)), 0)
           FROM commerce.payments p WHERE p.order_id = $1 AND p.status <> 'failed'",
    )
    .bind(body.order_id)
    .fetch_one(&mut *tx)
    .await?;
    if committed + body.amount > total {
        return Err(ApiError::conflict(
            "overpayment",
            "payments would exceed the order total",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.payments (order_id, amount, currency, method, status,
             provider_reference, idempotency_key, created_by, settled_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, CASE WHEN $5 = 'succeeded' THEN now() END)
         RETURNING id",
    )
    .bind(body.order_id)
    .bind(body.amount)
    .bind(&currency)
    .bind(&body.method)
    .bind(&body.status)
    .bind(body.reference.trim())
    .bind(&key)
    .bind(auth.principal.user_id)
    .fetch_one(&mut *tx)
    .await?;
    fulfilment::settle(&mut tx, body.order_id, Some(auth.principal.user_id)).await?;
    auth.audit(
        &mut tx,
        "payment.record",
        "payment",
        id,
        None,
        Some(json!({ "order_id": body.order_id, "amount": body.amount, "status": body.status })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Locks the order, then the payment: the same order everywhere, so no deadlocks.
async fn lock(conn: &mut PgConnection, payment: Uuid) -> ApiResult<(Uuid, String, Decimal)> {
    let order: Uuid = sqlx::query_scalar("SELECT order_id FROM commerce.payments WHERE id = $1")
        .bind(payment)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::not_found)?;
    sqlx::query("SELECT 1 FROM commerce.orders WHERE id = $1 FOR UPDATE")
        .bind(order)
        .execute(&mut *conn)
        .await?;
    let (status, amount): (String, Decimal) =
        sqlx::query_as("SELECT status, amount FROM commerce.payments WHERE id = $1")
            .bind(payment)
            .fetch_one(conn)
            .await?;
    Ok((order, status, amount))
}

async fn resolve(
    conn: &mut PgConnection,
    payment: Uuid,
    order: Uuid,
    succeeded: bool,
    reference: &str,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE commerce.payments SET status = $2, settled_at = now(),
                provider_reference = CASE WHEN $3 = '' THEN provider_reference ELSE $3 END
          WHERE id = $1",
    )
    .bind(payment)
    .bind(if succeeded { "succeeded" } else { "failed" })
    .bind(reference.trim())
    .execute(&mut *conn)
    .await?;
    fulfilment::settle(conn, order, actor).await
}

#[utoipa::path(put, path = "/admin/v1/payments/{id}/status", params(("id" = Uuid, Path)),
    request_body = Outcome, responses((status = 204), (status = 404), (status = 409)))]
pub async fn resolve_payment(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Outcome>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::PaymentsWrite)?;
    validate::one_of("status", &body.status, &["succeeded", "failed"])?;
    validate::max("reference", &body.reference, 200)?;
    let mut tx = state.pool.begin().await?;
    let (order, status, _) = lock(&mut tx, id).await?;
    if status != "pending" {
        return Err(ApiError::conflict(
            "invalid_transition",
            "only a pending payment can be resolved",
        ));
    }
    resolve(
        &mut tx,
        id,
        order,
        body.status == "succeeded",
        &body.reference,
        Some(auth.principal.user_id),
    )
    .await?;
    auth.audit(
        &mut tx,
        "payment.resolved",
        "payment",
        id,
        Some(json!({ "status": status })),
        Some(json!({ "status": body.status })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Records money given back. A full refund of the order revokes what it gave.
#[utoipa::path(post, path = "/admin/v1/payments/{id}/refunds", params(("id" = Uuid, Path),
        ("Idempotency-Key" = String, Header, description = "Unique per intended refund")),
    request_body = RefundInput, responses((status = 201), (status = 409), (status = 422)))]
pub async fn refund_payment(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<RefundInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::PaymentsWrite)?;
    let key = idempotency_key(&headers)?;
    money(body.amount)?;
    let reason = validate::required("reason", &body.reason, 500)?;

    let mut tx = state.pool.begin().await?;
    let (order, status, amount) = lock(&mut tx, id).await?;
    let existing: Option<(Uuid, Uuid, Decimal)> = sqlx::query_as(
        "SELECT id, payment_id, amount FROM commerce.refunds WHERE idempotency_key = $1",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((refund, payment, stored)) = existing {
        if payment != id || stored != body.amount {
            return Err(key_reused());
        }
        return Ok((StatusCode::CREATED, Json(json!({ "id": refund }))));
    }
    let refunded: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(amount), 0) FROM commerce.refunds WHERE payment_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if status != "succeeded" || refunded + body.amount > amount {
        return Err(ApiError::conflict(
            "refund_not_allowed",
            "only collected money can be refunded",
        ));
    }
    let refund: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.refunds (payment_id, amount, reason, idempotency_key, created_by)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(body.amount)
    .bind(reason)
    .bind(&key)
    .bind(auth.principal.user_id)
    .fetch_one(&mut *tx)
    .await?;
    let nothing_left: bool = sqlx::query_scalar(
        "SELECT COALESCE(sum(p.amount), 0) = COALESCE((SELECT sum(r.amount) FROM commerce.refunds r
                  JOIN commerce.payments x ON x.id = r.payment_id WHERE x.order_id = $1), 0)
           FROM commerce.payments p WHERE p.order_id = $1 AND p.status = 'succeeded'",
    )
    .bind(order)
    .fetch_one(&mut *tx)
    .await?;
    // An order that was never activated stays open: the refund only undoes a payment.
    let activated: bool =
        sqlx::query_scalar("SELECT provisioned_at IS NOT NULL FROM commerce.orders WHERE id = $1")
            .bind(order)
            .fetch_one(&mut *tx)
            .await?;
    if nothing_left && activated {
        let actor = Some(auth.principal.user_id);
        fulfilment::fail_pending_payments(&mut tx, order).await?;
        fulfilment::revoke(&mut tx, order, actor).await?;
        let cancelled: Option<Option<Uuid>> = sqlx::query_scalar(
            "UPDATE commerce.orders SET status = 'cancelled'
              WHERE id = $1 AND status IN ('pending', 'confirmed') RETURNING coupon_id",
        )
        .bind(order)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(coupon) = cancelled {
            // As when staff cancel an order: the coupon becomes available again.
            if let Some(coupon) = coupon {
                pricing::count_redemption(&mut tx, coupon, -1).await?;
            }
            super::order_store::add_history(&mut tx, order, "cancelled", "rimborso totale", actor)
                .await?;
        }
    }
    auth.audit(
        &mut tx,
        "payment.refund",
        "payment",
        id,
        None,
        Some(json!({ "amount": body.amount, "full": nothing_left })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": refund }))))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Done,
    /// The notification was already processed.
    Duplicate,
    /// Unknown payment, or amount and currency do not match ours.
    Rejected,
}

/// Applies a notification already verified by its provider adapter.
pub async fn apply_event(
    pool: &PgPool,
    provider: &str,
    event: &ProviderEvent,
) -> Result<Applied, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let fresh = sqlx::query(
        "INSERT INTO commerce.webhook_events (provider, event_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(provider)
    .bind(&event.event_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !fresh {
        return Ok(Applied::Duplicate);
    }
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.id, p.order_id FROM commerce.payments p
           JOIN commerce.orders o ON o.id = p.order_id
          WHERE p.provider = $1 AND p.provider_reference = $2 AND p.amount = $3
            AND p.currency = $4
          FOR UPDATE OF o",
    )
    .bind(provider)
    .bind(&event.reference)
    .bind(event.amount)
    .bind(&event.currency)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((payment, order)) = found else {
        // Rolled back, so a later correct delivery is not treated as a duplicate.
        return Ok(Applied::Rejected);
    };
    let status: String = sqlx::query_scalar("SELECT status FROM commerce.payments WHERE id = $1")
        .bind(payment)
        .fetch_one(&mut *tx)
        .await?;
    // Money can arrive after the order was cancelled or the page replaced: it is recorded
    // all the same, so that it can be refunded. A cancelled order is never activated.
    match event.outcome {
        EventOutcome::Processing if status == "pending" => {
            sqlx::query(
                "UPDATE commerce.checkout_sessions SET expires_at = 'infinity'
                  WHERE payment_id = $1",
            )
            .bind(payment)
            .execute(&mut *tx)
            .await?;
        }
        EventOutcome::Paid if status == "pending" || status == "failed" => {
            resolve(&mut tx, payment, order, true, "", None).await?;
        }
        EventOutcome::Failed if status == "pending" => {
            resolve(&mut tx, payment, order, false, "", None).await?;
        }
        _ => {}
    }
    tx.commit().await?;
    Ok(Applied::Done)
}
