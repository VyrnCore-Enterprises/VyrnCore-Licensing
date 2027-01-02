//! Subscription lifecycle and the billing run that renews and expires them.
use super::{customers, fulfilment, order_store, orders::totals, pricing, settings};
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
    validate::{self, CURRENCIES},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use commerce_platform::{audit, rbac::Permission};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// The renewal order is issued this long before the period ends, so it can be paid in time.
const RENEWAL_LEAD_DAYS: i32 = 14;
/// An unpaid renewal expires the subscription after this long.
const PAST_DUE_DAYS: i32 = 30;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Subscription {
    id: Uuid,
    customer_id: Uuid,
    customer_name: String,
    product_id: Uuid,
    product_name: String,
    plan_name: String,
    pending_plan_name: Option<String>,
    currency: String,
    quantity: i32,
    #[schema(value_type = String)]
    unit_price: Decimal,
    status: String,
    auto_renew: bool,
    current_period_start: DateTime<Utc>,
    current_period_end: DateTime<Utc>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Event {
    event: String,
    actor_name: Option<String>,
    occurred_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct BillingOrder {
    id: Uuid,
    number: String,
    status: String,
    #[schema(value_type = String)]
    total: Decimal,
    #[schema(value_type = String)]
    paid: Decimal,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct SubscriptionDetail {
    #[serde(flatten)]
    subscription: Subscription,
    events: Vec<Event>,
    orders: Vec<BillingOrder>,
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
pub struct TrialInput {
    customer_id: Uuid,
    plan_id: Uuid,
    currency: String,
    quantity: i32,
    auto_renew: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Cancel {
    at_period_end: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Toggle {
    enabled: bool,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanChange {
    plan_id: Uuid,
}

const COLUMNS: &str = "s.id, s.customer_id, c.name AS customer_name, s.product_id,
    pr.name AS product_name, p.name AS plan_name, pp.name AS pending_plan_name,
    s.currency::text AS currency, s.quantity, s.unit_price, s.status, s.auto_renew,
    s.current_period_start, s.current_period_end
    FROM commerce.subscriptions s
    JOIN commerce.customers c ON c.id = s.customer_id
    JOIN commerce.products pr ON pr.id = s.product_id
    JOIN commerce.pricing_plans p ON p.id = s.plan_id
    LEFT JOIN commerce.pricing_plans pp ON pp.id = s.pending_plan_id";

#[utoipa::path(get, path = "/admin/v1/subscriptions", params(Filter, validate::Paging),
    responses((status = 200, body = [Subscription])))]
pub async fn list_subscriptions(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<Subscription>>> {
    auth.require(Permission::SubscriptionsRead)?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS}
          WHERE ($1::uuid IS NULL OR s.customer_id = $1) AND ($2::text IS NULL OR s.status = $2)
            AND ($3::text IS NULL OR strpos(lower(c.name), lower($3)) > 0
                 OR strpos(lower(pr.name), lower($3)) > 0)
          ORDER BY s.current_period_end, s.id LIMIT $4 OFFSET $5"
    )))
    .bind(filter.customer_id)
    .bind(filter.status.filter(|s| !s.is_empty()))
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/subscriptions/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = SubscriptionDetail), (status = 404)))]
pub async fn get_subscription(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SubscriptionDetail>> {
    auth.require(Permission::SubscriptionsRead)?;
    let subscription = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE s.id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let events = sqlx::query_as(
        "SELECT e.event, u.display_name AS actor_name, e.occurred_at
           FROM commerce.subscription_events e LEFT JOIN commerce.users u ON u.id = e.actor
          WHERE e.subscription_id = $1 ORDER BY e.id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let orders = sqlx::query_as(
        "SELECT o.id, o.number, o.status, o.total, o.created_at,
                COALESCE((SELECT sum(p.amount - COALESCE((SELECT sum(r.amount)
                              FROM commerce.refunds r WHERE r.payment_id = p.id), 0))
                            FROM commerce.payments p
                           WHERE p.order_id = o.id AND p.status = 'succeeded'), 0) AS paid
           FROM commerce.orders o
          WHERE o.subscription_id = $1
             OR o.id = (SELECT origin_order_id FROM commerce.subscriptions WHERE id = $1)
          ORDER BY o.created_at",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(SubscriptionDetail {
        subscription,
        events,
        orders,
    }))
}

/// Starts a free trial. Paid subscriptions start from a paid order instead.
#[utoipa::path(post, path = "/admin/v1/subscriptions", request_body = TrialInput,
    responses((status = 201), (status = 409), (status = 422)))]
pub async fn start_trial(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<TrialInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::SubscriptionsWrite)?;
    validate::one_of("currency", &body.currency, &CURRENCIES)?;
    if !(1..=100_000).contains(&body.quantity) {
        return Err(ApiError::invalid("quantity must be 1-100000"));
    }
    let mut tx = state.pool.begin().await?;
    customers::billing_snapshot(&mut tx, body.customer_id)
        .await?
        .ok_or_else(|| ApiError::invalid("customer not found or not active"))?;
    let sellable = pricing::sellable(&mut tx, body.plan_id, body.customer_id, &body.currency)
        .await?
        .ok_or_else(|| ApiError::invalid("the plan is not on sale in this currency"))?;
    let days: i32 =
        sqlx::query_scalar("SELECT trial_days FROM commerce.pricing_plans WHERE id = $1")
            .bind(body.plan_id)
            .fetch_one(&mut *tx)
            .await?;
    if days == 0 {
        return Err(ApiError::invalid(
            "the plan has no trial: create an order instead",
        ));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO commerce.subscriptions (customer_id, product_id, plan_id, currency, quantity,
             unit_price, payment_method, status, auto_renew, trial, anchor, periods_paid,
             current_period_start, current_period_end)
         VALUES ($1, $2, $3, $4, $5, $6, 'bank_transfer', 'trialing', $7, true,
                 now() + make_interval(days => $8), 0, now(), now() + make_interval(days => $8))
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(body.customer_id)
    .bind(sellable.product_id)
    .bind(body.plan_id)
    .bind(&body.currency)
    .bind(body.quantity)
    .bind(sellable.list_price)
    .bind(body.auto_renew)
    .bind(days)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or_else(|| {
        ApiError::conflict(
            "trial_used",
            "this customer already had a trial of the product",
        )
    })?;
    fulfilment::grant(
        &mut tx,
        body.customer_id,
        sellable.product_id,
        body.quantity,
        None,
        Some(id),
    )
    .await?;
    fulfilment::log_subscription(&mut tx, id, "trial_started", Some(auth.principal.user_id))
        .await?;
    auth.audit(
        &mut tx,
        "subscription.trial",
        "subscription",
        id,
        None,
        Some(json!({ "customer_id": body.customer_id, "plan_id": body.plan_id })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

struct Locked {
    status: String,
    product_id: Uuid,
    customer_id: Uuid,
    currency: String,
    periods_paid: i32,
    overdue: bool,
    auto_renew: bool,
}

async fn lock(conn: &mut PgConnection, id: Uuid) -> ApiResult<Locked> {
    let (status, product_id, customer_id, currency, periods_paid, overdue, auto_renew) =
        sqlx::query_as(
            "SELECT status, product_id, customer_id, currency::text, periods_paid,
                current_period_end <= now(), auto_renew
           FROM commerce.subscriptions WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Locked {
        status,
        product_id,
        customer_id,
        currency,
        periods_paid,
        overdue,
        auto_renew,
    })
}

fn live(subscription: &Locked) -> ApiResult<()> {
    if matches!(subscription.status.as_str(), "cancelled" | "expired") {
        return Err(ApiError::conflict(
            "invalid_transition",
            "the subscription has ended",
        ));
    }
    Ok(())
}

async fn record(
    auth: &Auth,
    conn: &mut PgConnection,
    id: Uuid,
    action: &str,
    after: Value,
) -> Result<(), sqlx::Error> {
    fulfilment::log_subscription(conn, id, action, Some(auth.principal.user_id)).await?;
    auth.audit(
        conn,
        &format!("subscription.{action}"),
        "subscription",
        id,
        None,
        Some(after),
    )
    .await
}

#[utoipa::path(post, path = "/admin/v1/subscriptions/{id}/cancel", params(("id" = Uuid, Path)),
    request_body = Cancel, responses((status = 204), (status = 404), (status = 409)))]
pub async fn cancel(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Cancel>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SubscriptionsWrite)?;
    let mut tx = state.pool.begin().await?;
    live(&lock(&mut tx, id).await?)?;
    if body.at_period_end {
        set_renewal(&mut tx, id, false, auth.principal.user_id).await?;
        record(&auth, &mut tx, id, "cancel_scheduled", json!({})).await?;
    } else {
        fulfilment::end_subscription(&mut tx, id, "cancelled", Some(auth.principal.user_id))
            .await?;
        auth.audit(
            &mut tx,
            "subscription.cancelled",
            "subscription",
            id,
            None,
            None,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The website's cancellation: only the customer's own, and only at period end.
pub(crate) async fn cancel_for_customer(
    pool: &sqlx::PgPool,
    customer: Uuid,
    id: Uuid,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    let owned: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM commerce.subscriptions WHERE id = $1 AND customer_id = $2)",
    )
    .bind(id)
    .bind(customer)
    .fetch_one(&mut *tx)
    .await?;
    if !owned {
        return Err(ApiError::not_found());
    }
    live(&lock(&mut tx, id).await?)?;
    sqlx::query("UPDATE commerce.subscriptions SET auto_renew = false WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    fulfilment::cancel_open_renewals(&mut tx, id, None).await?;
    fulfilment::log_subscription(&mut tx, id, "cancel_scheduled", None).await?;
    tx.commit().await?;
    Ok(())
}

async fn set_renewal(
    conn: &mut PgConnection,
    id: Uuid,
    enabled: bool,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE commerce.subscriptions SET auto_renew = $2 WHERE id = $1")
        .bind(id)
        .bind(enabled)
        .execute(&mut *conn)
        .await?;
    if !enabled {
        fulfilment::cancel_open_renewals(conn, id, Some(actor)).await?;
    }
    Ok(())
}

#[utoipa::path(put, path = "/admin/v1/subscriptions/{id}/auto-renew", params(("id" = Uuid, Path)),
    request_body = Toggle, responses((status = 204), (status = 404), (status = 409)))]
pub async fn set_auto_renew(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Toggle>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SubscriptionsWrite)?;
    let mut tx = state.pool.begin().await?;
    live(&lock(&mut tx, id).await?)?;
    set_renewal(&mut tx, id, body.enabled, auth.principal.user_id).await?;
    record(
        &auth,
        &mut tx,
        id,
        if body.enabled {
            "renewal_on"
        } else {
            "renewal_off"
        },
        json!({ "auto_renew": body.enabled }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/admin/v1/subscriptions/{id}/suspend", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404), (status = 409)))]
pub async fn suspend(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SubscriptionsWrite)?;
    let mut tx = state.pool.begin().await?;
    let current = lock(&mut tx, id).await?;
    live(&current)?;
    if current.status == "suspended" {
        return Err(ApiError::conflict(
            "invalid_transition",
            "already suspended",
        ));
    }
    sqlx::query("UPDATE commerce.subscriptions SET status = 'suspended' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    record(
        &auth,
        &mut tx,
        id,
        "suspended",
        json!({ "from": current.status }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/admin/v1/subscriptions/{id}/resume", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404), (status = 409)))]
pub async fn resume(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SubscriptionsWrite)?;
    let mut tx = state.pool.begin().await?;
    let current = lock(&mut tx, id).await?;
    if current.status != "suspended" {
        return Err(ApiError::conflict("invalid_transition", "not suspended"));
    }
    // The period ran out while suspended and nothing renews it: there is nothing to resume.
    if current.overdue && !current.auto_renew {
        let actor = Some(auth.principal.user_id);
        fulfilment::end_subscription(&mut tx, id, "expired", actor).await?;
        auth.audit(
            &mut tx,
            "subscription.resumed",
            "subscription",
            id,
            None,
            Some(json!({ "to": "expired" })),
        )
        .await?;
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    // Resuming never grants time that was not paid for.
    let status = match (current.overdue, current.periods_paid) {
        (true, _) => "past_due",
        (false, 0) => "trialing",
        (false, _) => "active",
    };
    sqlx::query("UPDATE commerce.subscriptions SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut *tx)
        .await?;
    record(&auth, &mut tx, id, "resumed", json!({ "to": status })).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Upgrade or downgrade to another recurring plan of the same product, from the next renewal.
#[utoipa::path(put, path = "/admin/v1/subscriptions/{id}/plan", params(("id" = Uuid, Path)),
    request_body = PlanChange, responses((status = 204), (status = 409), (status = 422)))]
pub async fn change_plan(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<PlanChange>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SubscriptionsWrite)?;
    let mut tx = state.pool.begin().await?;
    let current = lock(&mut tx, id).await?;
    live(&current)?;
    let sellable = pricing::sellable(
        &mut tx,
        body.plan_id,
        current.customer_id,
        &current.currency,
    )
    .await?
    .filter(|s| s.product_id == current.product_id)
    .ok_or_else(|| ApiError::invalid("choose a plan of the same product and currency"))?;
    let recurring: bool = sqlx::query_scalar(
        "SELECT billing <> 'one_time' FROM commerce.pricing_plans WHERE id = $1",
    )
    .bind(body.plan_id)
    .fetch_one(&mut *tx)
    .await?;
    if !recurring {
        return Err(ApiError::invalid("choose a recurring plan"));
    }
    sqlx::query(
        "UPDATE commerce.subscriptions
            SET pending_plan_id = CASE WHEN plan_id = $2 THEN NULL ELSE $2 END WHERE id = $1",
    )
    .bind(id)
    .bind(body.plan_id)
    .execute(&mut *tx)
    .await?;
    // A renewal already issued has the old price: the next run issues it again.
    fulfilment::cancel_open_renewals(&mut tx, id, Some(auth.principal.user_id)).await?;
    record(
        &auth,
        &mut tx,
        id,
        "plan_change_scheduled",
        json!({ "plan_id": body.plan_id, "list_price": sellable.list_price }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct BillingRun {
    pub renewal_orders: u32,
    pub past_due: u32,
    pub expired: u32,
}

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    customer_id: Uuid,
    product_id: Uuid,
    currency: String,
    quantity: i32,
    payment_method: String,
    plan_id: Uuid,
    /// The agreed price, or the list price of the plan being changed to.
    unit_price: Option<Decimal>,
}

/// Issues renewal orders, marks unpaid periods past due and expires what has ended.
/// Safe to run at any time and from several servers: runs are serialised.
pub async fn run_billing(pool: &PgPool) -> Result<BillingRun, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('commerce.billing'))")
        .execute(&mut *tx)
        .await?;
    let mut run = BillingRun::default();

    let due: Vec<Due> = sqlx::query_as(
        "SELECT s.id, s.customer_id, s.product_id, s.currency::text AS currency, s.quantity,
                s.payment_method, COALESCE(s.pending_plan_id, s.plan_id) AS plan_id,
                CASE WHEN s.pending_plan_id IS NULL THEN s.unit_price
                     ELSE (SELECT amount FROM commerce.product_prices pp
                            WHERE pp.plan_id = s.pending_plan_id AND pp.currency = s.currency
                              AND pp.valid_to IS NULL) END AS unit_price
           FROM commerce.subscriptions s
          WHERE s.status IN ('trialing', 'active', 'past_due') AND s.auto_renew
            AND s.current_period_end <= now() + make_interval(days => $1)
            AND NOT EXISTS (SELECT 1 FROM commerce.orders o WHERE o.subscription_id = s.id
                             AND o.provisioned_at IS NULL AND o.status <> 'cancelled')
          FOR UPDATE OF s",
    )
    .bind(RENEWAL_LEAD_DAYS)
    .fetch_all(&mut *tx)
    .await?;
    for subscription in due {
        if issue_renewal(&mut tx, subscription).await? {
            run.renewal_orders += 1;
        }
    }

    let ended: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, auto_renew FROM commerce.subscriptions
          WHERE status IN ('trialing', 'active') AND current_period_end <= now() FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, auto_renew) in ended {
        if auto_renew {
            sqlx::query("UPDATE commerce.subscriptions SET status = 'past_due' WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            fulfilment::log_subscription(&mut tx, id, "past_due", None).await?;
            run.past_due += 1;
        } else {
            fulfilment::end_subscription(&mut tx, id, "expired", None).await?;
            run.expired += 1;
        }
    }

    let unpaid: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM commerce.subscriptions
          WHERE status = 'past_due' AND current_period_end <= now() - make_interval(days => $1)
          FOR UPDATE",
    )
    .bind(PAST_DUE_DAYS)
    .fetch_all(&mut *tx)
    .await?;
    for id in unpaid {
        fulfilment::end_subscription(&mut tx, id, "expired", None).await?;
        run.expired += 1;
    }
    tx.commit().await?;
    Ok(run)
}

async fn issue_renewal(conn: &mut PgConnection, due: Due) -> Result<bool, sqlx::Error> {
    // No order for an archived customer or a plan without a price: left to expire.
    let Some(billing) = customers::billing_snapshot(conn, due.customer_id).await? else {
        return Ok(false);
    };
    let Some(unit_price) = due.unit_price else {
        return Ok(false);
    };
    let (description, vat_rate): (String, Option<Decimal>) = sqlx::query_as(
        "SELECT pr.name || ' — ' || p.name, pr.vat_rate FROM commerce.pricing_plans p
           JOIN commerce.products pr ON pr.id = p.product_id WHERE p.id = $1",
    )
    .bind(due.plan_id)
    .fetch_one(&mut *conn)
    .await?;
    let line = totals::Line {
        quantity: due.quantity,
        unit_price,
        vat_rate: match vat_rate {
            Some(rate) => rate,
            None => settings::default_vat_rate(conn).await?,
        },
    };
    let computed = totals::compute(std::slice::from_ref(&line), &totals::Discount::None);
    let quote = order_store::Quote::from_items(vec![order_store::Item {
        product_id: due.product_id,
        plan_id: due.plan_id,
        description,
        quantity: line.quantity,
        unit_price,
        discount: Decimal::ZERO,
        vat_rate: line.vat_rate,
        tax: computed[0].tax,
        total: computed[0].net + computed[0].tax,
    }]);
    let (order, number) = order_store::insert(
        conn,
        order_store::NewOrder {
            customer_id: due.customer_id,
            billing,
            currency: &due.currency,
            payment_method: &due.payment_method,
            coupon_id: None,
            discount_id: None,
            notes: "Rinnovo abbonamento",
            created_by: None,
            subscription_id: Some(due.id),
        },
        &quote,
    )
    .await?;
    audit::record(
        conn,
        audit::Entry {
            actor: None,
            action: "subscription.renewal_order",
            entity_type: "order",
            entity_id: order.to_string(),
            request_id: None,
            before: None,
            after: Some(json!({ "number": number, "total": quote.total })),
        },
    )
    .await?;
    // A free renewal needs no payment.
    fulfilment::settle(conn, order, None).await?;
    Ok(true)
}

#[utoipa::path(post, path = "/admin/v1/subscriptions/run-billing",
    responses((status = 200, body = BillingRun), (status = 403)))]
pub async fn run_billing_now(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<BillingRun>> {
    auth.require(Permission::SubscriptionsWrite)?;
    Ok(Json(run_billing(&state.pool).await?))
}
