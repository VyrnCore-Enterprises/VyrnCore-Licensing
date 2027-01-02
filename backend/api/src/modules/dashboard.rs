//! Read model over several modules. "Sales" are confirmed or fulfilled orders
//! not refunded in full: what was actually
//! collected is reported separately. Currencies are never added together.
use super::reports::SOLD;
use crate::{
    error::ApiResult,
    http::{AppState, Auth},
};
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::AssertSqlSafe;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CurrencyTotal {
    currency: String,
    #[schema(value_type = String)]
    all_time: Decimal,
    #[schema(value_type = String)]
    this_month: Decimal,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct MonthSales {
    /// YYYY-MM, Europe/Rome.
    month: String,
    currency: String,
    #[schema(value_type = String)]
    total: Decimal,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct TopProduct {
    name: String,
    quantity: i64,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct RecentOrder {
    id: Uuid,
    number: String,
    billing_name: String,
    currency: String,
    status: String,
    #[schema(value_type = String)]
    total: Decimal,
    created_at: DateTime<Utc>,
}

/// Money actually collected, net of refunds, by the day it was settled.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Collected {
    currency: String,
    #[schema(value_type = String)]
    all_time: Decimal,
    #[schema(value_type = String)]
    this_month: Decimal,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Activity {
    active_subscriptions: i64,
    trialing_subscriptions: i64,
    /// Ending within 30 days.
    expiring_subscriptions: i64,
    past_due_subscriptions: i64,
    payments_succeeded_this_month: i64,
    payments_failed_this_month: i64,
}

#[derive(Serialize, ToSchema)]
pub struct Dashboard {
    collected: Vec<Collected>,
    #[serde(flatten)]
    activity: Activity,
    sales: Vec<CurrencyTotal>,
    trend: Vec<MonthSales>,
    pending_orders: i64,
    new_customers_this_month: i64,
    top_products: Vec<TopProduct>,
    recent_orders: Vec<RecentOrder>,
}

#[utoipa::path(get, path = "/admin/v1/dashboard", responses((status = 200, body = Dashboard)))]
pub async fn get_dashboard(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Dashboard>> {
    auth.require(Permission::ReportsRead)?;
    let pool = &state.pool;
    let sales = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT currency::text AS currency, sum(total) AS all_time,
                COALESCE(sum(total) FILTER (WHERE
                    date_trunc('month', created_at AT TIME ZONE 'Europe/Rome')
                    = date_trunc('month', now() AT TIME ZONE 'Europe/Rome')), 0) AS this_month
           FROM commerce.orders o WHERE {SOLD}
          GROUP BY currency ORDER BY currency"
    )))
    .fetch_all(pool)
    .await?;
    let trend = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT to_char(created_at AT TIME ZONE 'Europe/Rome', 'YYYY-MM') AS month,
                currency::text AS currency, sum(total) AS total
           FROM commerce.orders o
          WHERE {SOLD}
            AND created_at AT TIME ZONE 'Europe/Rome'
                >= date_trunc('month', now() AT TIME ZONE 'Europe/Rome') - interval '11 months'
          GROUP BY 1, 2 ORDER BY 1, 2"
    )))
    .fetch_all(pool)
    .await?;
    let pending_orders =
        sqlx::query_scalar("SELECT count(*) FROM commerce.orders WHERE status = 'pending'")
            .fetch_one(pool)
            .await?;
    let new_customers_this_month = sqlx::query_scalar(
        "SELECT count(*) FROM commerce.customers
          WHERE date_trunc('month', created_at AT TIME ZONE 'Europe/Rome')
                = date_trunc('month', now() AT TIME ZONE 'Europe/Rome')",
    )
    .fetch_one(pool)
    .await?;
    let top_products = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT p.name, sum(i.quantity)::bigint AS quantity
           FROM commerce.order_items i
           JOIN commerce.orders o ON o.id = i.order_id
           JOIN commerce.products p ON p.id = i.product_id
          WHERE {SOLD}
          GROUP BY p.id ORDER BY quantity DESC, p.name LIMIT 5"
    )))
    .fetch_all(pool)
    .await?;
    let recent_orders = sqlx::query_as(
        "SELECT id, number, billing_name, currency::text AS currency, status, total, created_at
           FROM commerce.orders ORDER BY created_at DESC, number DESC LIMIT 5",
    )
    .fetch_all(pool)
    .await?;
    let collected = sqlx::query_as(
        "WITH money AS (
             SELECT currency, amount, settled_at AS at FROM commerce.payments
              WHERE status = 'succeeded'
             UNION ALL
             SELECT p.currency, -r.amount, r.created_at FROM commerce.refunds r
               JOIN commerce.payments p ON p.id = r.payment_id)
         SELECT currency::text AS currency, sum(amount) AS all_time,
                COALESCE(sum(amount) FILTER (WHERE
                    date_trunc('month', at AT TIME ZONE 'Europe/Rome')
                    = date_trunc('month', now() AT TIME ZONE 'Europe/Rome')), 0) AS this_month
           FROM money GROUP BY currency ORDER BY currency",
    )
    .fetch_all(pool)
    .await?;
    let activity = sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM commerce.subscriptions WHERE status = 'active')
                AS active_subscriptions,
            (SELECT count(*) FROM commerce.subscriptions WHERE status = 'trialing')
                AS trialing_subscriptions,
            (SELECT count(*) FROM commerce.subscriptions WHERE status IN ('active', 'trialing')
                AND current_period_end <= now() + interval '30 days') AS expiring_subscriptions,
            (SELECT count(*) FROM commerce.subscriptions WHERE status = 'past_due')
                AS past_due_subscriptions,
            count(*) FILTER (WHERE status = 'succeeded') AS payments_succeeded_this_month,
            count(*) FILTER (WHERE status = 'failed') AS payments_failed_this_month
           FROM commerce.payments
          WHERE date_trunc('month', settled_at AT TIME ZONE 'Europe/Rome')
                = date_trunc('month', now() AT TIME ZONE 'Europe/Rome')",
    )
    .fetch_one(pool)
    .await?;
    Ok(Json(Dashboard {
        collected,
        activity,
        sales,
        trend,
        pending_orders,
        new_customers_this_month,
        top_products,
        recent_orders,
    }))
}
