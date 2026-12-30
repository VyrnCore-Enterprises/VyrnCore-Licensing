//! Orders: server-side pricing, idempotent creation and an append-only status history.
pub mod totals;

use super::{
    customers, fulfilment,
    order_store::{self, Item, NewOrder, Quote},
    pricing, settings,
};
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth, idempotency_key},
    validate::{self, CURRENCIES},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use totals::{Discount, Line};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemInput {
    plan_id: Uuid,
    quantity: i32,
    /// Overrides the list price. Requires pricing.write.
    #[schema(value_type = Option<String>)]
    unit_price: Option<Decimal>,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OrderInput {
    customer_id: Uuid,
    currency: String,
    payment_method: String,
    coupon_code: Option<String>,
    discount_id: Option<Uuid>,
    #[serde(default)]
    notes: String,
    items: Vec<ItemInput>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OrderSummary {
    id: Uuid,
    number: String,
    customer_id: Uuid,
    billing_name: String,
    currency: String,
    status: String,
    #[schema(value_type = String)]
    total: Decimal,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct OrderHeader {
    id: Uuid,
    number: String,
    customer_id: Uuid,
    billing_name: String,
    billing_vat: String,
    currency: String,
    status: String,
    payment_method: String,
    #[schema(value_type = String)]
    subtotal: Decimal,
    #[schema(value_type = String)]
    discount_total: Decimal,
    #[schema(value_type = String)]
    tax_total: Decimal,
    #[schema(value_type = String)]
    total: Decimal,
    notes: String,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct HistoryEntry {
    status: String,
    note: String,
    /// Null when the system made the change.
    changed_by_name: Option<String>,
    changed_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct OrderDetail {
    #[serde(flatten)]
    order: OrderHeader,
    items: Vec<Item>,
    history: Vec<HistoryEntry>,
    /// Collected minus refunded.
    #[schema(value_type = String)]
    paid: Decimal,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    customer_id: Option<Uuid>,
    status: Option<String>,
    /// Text to look for.
    q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusChange {
    status: String,
    #[serde(default)]
    note: String,
}

pub(crate) struct Priced {
    pub quote: Quote,
    pub billing: (String, String),
    pub coupon_id: Option<Uuid>,
    pub discount_id: Option<Uuid>,
}

/// A website cart: list prices and, at most, a coupon.
pub(crate) async fn price_web(
    conn: &mut PgConnection,
    customer: Uuid,
    currency: &str,
    payment_method: &str,
    coupon_code: Option<String>,
    lines: &[(Uuid, i32)],
) -> ApiResult<Priced> {
    let input = OrderInput {
        customer_id: customer,
        currency: currency.into(),
        payment_method: payment_method.into(),
        coupon_code,
        discount_id: None,
        notes: String::new(),
        items: lines
            .iter()
            .map(|&(plan_id, quantity)| ItemInput {
                plan_id,
                quantity,
                unit_price: None,
            })
            .collect(),
    };
    price(conn, false, &input, true).await
}

/// The one place where an order is priced, used by both quote and create.
/// Amounts always come from the database, never from the client.
async fn price(
    conn: &mut PgConnection,
    may_override: bool,
    input: &OrderInput,
    lock: bool,
) -> ApiResult<Priced> {
    validate::one_of("currency", &input.currency, &CURRENCIES)?;
    validate::one_of(
        "payment_method",
        &input.payment_method,
        &["bank_transfer", "card", "cash", "other"],
    )?;
    validate::max("notes", &input.notes, 2000)?;
    if input.items.is_empty() || input.items.len() > 100 {
        return Err(ApiError::invalid("an order has 1 to 100 lines"));
    }
    if !may_override && input.items.iter().any(|i| i.unit_price.is_some()) {
        return Err(ApiError::forbidden(
            "permission_denied",
            format!("permission {} is required", Permission::PricingWrite.key()),
        ));
    }
    let billing = customers::billing_snapshot(conn, input.customer_id)
        .await?
        .ok_or_else(|| ApiError::invalid("customer not found or not active"))?;
    let default_vat = settings::default_vat_rate(conn).await?;

    let mut lines = Vec::new();
    let mut products = Vec::new();
    for item in &input.items {
        if !(1..=100_000).contains(&item.quantity) {
            return Err(ApiError::invalid("quantity must be 1-100000"));
        }
        let sellable = pricing::sellable(conn, item.plan_id, input.customer_id, &input.currency)
            .await?
            .ok_or_else(|| ApiError::invalid("a plan is not on sale in this currency"))?;
        let unit_price = item.unit_price.unwrap_or(sellable.list_price);
        validate::amount("unit_price", unit_price)?;
        lines.push(Line {
            quantity: item.quantity,
            unit_price,
            vat_rate: sellable.vat_rate.unwrap_or(default_vat),
        });
        products.push((sellable.product_id, sellable.description));
    }

    let applied = pricing::usable_discount(
        conn,
        input
            .coupon_code
            .as_deref()
            .filter(|c| !c.trim().is_empty()),
        input.discount_id,
        &input.currency,
        lock,
    )
    .await?;
    let discount = match &applied {
        Some(a) if a.kind == "percent" => Discount::Percent(a.value),
        Some(a) => Discount::Fixed(a.value),
        None => Discount::None,
    };

    let computed = totals::compute(&lines, &discount);
    let items: Vec<Item> = input
        .items
        .iter()
        .zip(lines)
        .zip(products)
        .zip(&computed)
        .map(|(((input, line), (product_id, description)), t)| Item {
            product_id,
            plan_id: input.plan_id,
            description,
            quantity: line.quantity,
            unit_price: line.unit_price,
            discount: t.discount,
            vat_rate: line.vat_rate,
            tax: t.tax,
            total: t.net - t.discount + t.tax,
        })
        .collect();
    Ok(Priced {
        quote: Quote {
            subtotal: computed.iter().map(|t| t.net).sum(),
            discount_total: computed.iter().map(|t| t.discount).sum(),
            tax_total: computed.iter().map(|t| t.tax).sum(),
            total: items.iter().map(|i| i.total).sum(),
            items,
        },
        billing,
        coupon_id: applied.as_ref().and_then(|a| a.coupon_id),
        discount_id: applied.map(|a| a.discount_id),
    })
}

#[utoipa::path(post, path = "/admin/v1/orders/quote", request_body = OrderInput,
    responses((status = 200, body = Quote), (status = 422)))]
pub async fn quote_order(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<OrderInput>,
) -> ApiResult<Json<Quote>> {
    auth.require(Permission::OrdersWrite)?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(
        price(
            &mut conn,
            auth.principal.can(Permission::PricingWrite),
            &body,
            false,
        )
        .await?
        .quote,
    ))
}

#[utoipa::path(post, path = "/admin/v1/orders", request_body = OrderInput,
    params(("Idempotency-Key" = String, Header, description = "Unique per intended order")),
    responses((status = 201), (status = 403), (status = 422)))]
pub async fn create_order(
    auth: Auth,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<OrderInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::OrdersWrite)?;
    let key = idempotency_key(&headers)?;
    let user = auth.principal.user_id;
    let serialised = serde_json::to_vec(&body).map_err(|_| ApiError::invalid("invalid order"))?;
    let hash = format!("{:x}", Sha256::digest(serialised));

    let mut tx = state.pool.begin().await?;
    // A concurrent request with the same key waits here until the first one ends.
    let claimed = sqlx::query(
        "INSERT INTO commerce.idempotency_keys (user_id, key, request_hash)
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(user)
    .bind(&key)
    .bind(&hash)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !claimed {
        let (stored_hash, order_id, number): (String, Uuid, String) = sqlx::query_as(
            "SELECT k.request_hash, o.id, o.number
               FROM commerce.idempotency_keys k JOIN commerce.orders o ON o.id = k.order_id
              WHERE k.user_id = $1 AND k.key = $2",
        )
        .bind(user)
        .bind(&key)
        .fetch_one(&mut *tx)
        .await?;
        if stored_hash != hash {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "idempotency_key_reused",
                "this Idempotency-Key was used for a different order",
            ));
        }
        return Ok((
            StatusCode::CREATED,
            Json(json!({ "id": order_id, "number": number })),
        ));
    }

    let priced = price(
        &mut tx,
        auth.principal.can(Permission::PricingWrite),
        &body,
        true,
    )
    .await?;
    let (id, number) = order_store::insert(
        &mut tx,
        NewOrder {
            customer_id: body.customer_id,
            billing: priced.billing,
            currency: &body.currency,
            payment_method: &body.payment_method,
            coupon_id: priced.coupon_id,
            discount_id: priced.discount_id,
            notes: &body.notes,
            created_by: Some(user),
            subscription_id: None,
        },
        &priced.quote,
    )
    .await?;
    if let Some(coupon) = priced.coupon_id {
        pricing::count_redemption(&mut tx, coupon, 1).await?;
    }
    sqlx::query(
        "UPDATE commerce.idempotency_keys SET order_id = $3 WHERE user_id = $1 AND key = $2",
    )
    .bind(user)
    .bind(&key)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "order.create",
        "order",
        id,
        None,
        Some(json!({ "number": number, "total": priced.quote.total, "currency": body.currency })),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "number": number })),
    ))
}

#[utoipa::path(get, path = "/admin/v1/orders", params(Filter, validate::Paging),
    responses((status = 200, body = [OrderSummary])))]
pub async fn list_orders(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<OrderSummary>>> {
    auth.require(Permission::OrdersRead)?;
    let rows = sqlx::query_as(
        "SELECT id, number, customer_id, billing_name, currency::text AS currency, status, total,
                created_at
           FROM commerce.orders
          WHERE ($1::uuid IS NULL OR customer_id = $1) AND ($2::text IS NULL OR status = $2)
            AND ($3::text IS NULL OR strpos(lower(number), lower($3)) > 0
                 OR strpos(lower(billing_name), lower($3)) > 0)
          ORDER BY created_at DESC, number DESC
          LIMIT $4 OFFSET $5",
    )
    .bind(filter.customer_id)
    .bind(filter.status.filter(|s| !s.is_empty()))
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/orders/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = OrderDetail), (status = 404)))]
pub async fn get_order(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OrderDetail>> {
    auth.require(Permission::OrdersRead)?;
    let order = sqlx::query_as(
        "SELECT id, number, customer_id, billing_name, billing_vat, currency::text AS currency,
                status, payment_method, subtotal, discount_total, tax_total, total, notes,
                created_at
           FROM commerce.orders WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let items = sqlx::query_as(
        "SELECT product_id, plan_id, description, quantity, unit_price, discount, vat_rate, tax,
                total
           FROM commerce.order_items WHERE order_id = $1 ORDER BY line_no",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let history = sqlx::query_as(
        "SELECT h.status, h.note, u.display_name AS changed_by_name, h.changed_at
           FROM commerce.order_status_history h LEFT JOIN commerce.users u ON u.id = h.changed_by
          WHERE h.order_id = $1 ORDER BY h.id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let paid = sqlx::query_scalar(
        "SELECT COALESCE(sum(p.amount - COALESCE(
                    (SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0)), 0)
           FROM commerce.payments p WHERE p.order_id = $1 AND p.status = 'succeeded'",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(OrderDetail {
        paid,
        order,
        items,
        history,
    }))
}

fn allowed_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("pending", "confirmed")
            | ("confirmed", "fulfilled")
            | ("pending" | "confirmed", "cancelled")
    )
}

#[utoipa::path(put, path = "/admin/v1/orders/{id}/status", params(("id" = Uuid, Path)),
    request_body = StatusChange, responses((status = 204), (status = 404), (status = 409)))]
pub async fn set_order_status(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<StatusChange>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::OrdersWrite)?;
    validate::max("note", &body.note, 500)?;
    let mut tx = state.pool.begin().await?;
    let (current, coupon): (String, Option<Uuid>) =
        sqlx::query_as("SELECT status, coupon_id FROM commerce.orders WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(ApiError::not_found)?;
    if !allowed_transition(&current, &body.status) {
        return Err(ApiError::conflict(
            "invalid_transition",
            format!("an order cannot go from {current} to {}", body.status),
        ));
    }
    let actor = Some(auth.principal.user_id);
    if body.status == "cancelled" {
        let collected: bool = sqlx::query_scalar(
            "SELECT COALESCE(sum(p.amount - COALESCE(
                        (SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0)), 0) > 0
               FROM commerce.payments p WHERE p.order_id = $1 AND p.status = 'succeeded'",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if collected {
            return Err(ApiError::conflict(
                "has_payments",
                "refund the payments before cancelling the order",
            ));
        }
    }
    sqlx::query("UPDATE commerce.orders SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(&body.status)
        .execute(&mut *tx)
        .await?;
    order_store::add_history(&mut tx, id, &body.status, &body.note, actor).await?;
    if body.status == "cancelled" {
        if let Some(coupon) = coupon {
            pricing::count_redemption(&mut tx, coupon, -1).await?;
        }
        fulfilment::fail_pending_payments(&mut tx, id).await?;
        // Only a free order can have been activated without a payment to refund.
        let activated: bool = sqlx::query_scalar(
            "SELECT provisioned_at IS NOT NULL AND total = 0 FROM commerce.orders WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if activated {
            fulfilment::revoke(&mut tx, id, actor).await?;
        }
    } else {
        // Confirming does not activate an unpaid order: only a free one is settled here.
        fulfilment::settle(&mut tx, id, actor).await?;
    }
    auth.audit(
        &mut tx,
        "order.status_changed",
        "order",
        id,
        Some(json!({ "status": current })),
        Some(json!({ "status": body.status })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
