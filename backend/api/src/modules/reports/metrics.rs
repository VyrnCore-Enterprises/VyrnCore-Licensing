//! MRR, ARR and churn, computed from the paid periods of subscriptions.
//! Free trials have no paid period, so they never count.
use super::Params;
use crate::{
    error::ApiResult,
    http::{AppState, Auth},
};
use axum::{
    Json,
    extract::{Query, State},
};
use chrono::NaiveDate;
use commerce_platform::rbac::Permission;
use serde::Serialize;
use utoipa::ToSchema;

/// Monthly amounts are decimal strings, rounded to cents.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Movement {
    currency: String,
    /// At the start of the period.
    start_mrr: String,
    new_mrr: String,
    expansion_mrr: String,
    contraction_mrr: String,
    churned_mrr: String,
    /// Lapsed but still payable (past due): not yet churn.
    at_risk_mrr: String,
    /// At the end of the period, or now.
    mrr: String,
    arr: String,
    active_start: i64,
    active: i64,
    churned: i64,
    /// Percent of the subscriptions active at the start; null when there were none.
    churn_rate: Option<String>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct MonthMrr {
    month: String,
    currency: String,
    total: String,
}

#[derive(Serialize, ToSchema)]
pub struct Metrics {
    from: NaiveDate,
    to: NaiveDate,
    currencies: Vec<Movement>,
    /// MRR at the end of each of the 12 months up to `to`.
    trend: Vec<MonthMrr>,
}

#[utoipa::path(get, path = "/admin/v1/reports/metrics", params(Params),
    responses((status = 200, body = Metrics), (status = 403), (status = 422)))]
pub async fn get_metrics(
    auth: Auth,
    State(state): State<AppState>,
    Query(params): Query<Params>,
) -> ApiResult<Json<Metrics>> {
    auth.require(Permission::ReportsRead)?;
    let today = super::today_in_rome(&state.pool).await?;
    let filter = params.check(&auth, &["period", "product", "customer"], today)?;

    let currencies = sqlx::query_as(
        "WITH at AS (
             SELECT ($1::date)::timestamp AT TIME ZONE 'Europe/Rome' AS a,
                    LEAST(now(), ($2::date + 1)::timestamp AT TIME ZONE 'Europe/Rome') AS b),
         per AS (
             SELECT s.id, p.currency::text AS currency, s.status,
                    bool_or(p.starts_at <= at.a AND p.ends_at > at.a) AS was,
                    bool_or(p.starts_at <= at.b AND p.ends_at > at.b) AS still,
                    COALESCE(sum(p.monthly_amount)
                        FILTER (WHERE p.starts_at <= at.a AND p.ends_at > at.a), 0) AS before,
                    COALESCE(sum(p.monthly_amount)
                        FILTER (WHERE p.starts_at <= at.b AND p.ends_at > at.b), 0) AS after
               FROM commerce.subscription_periods p
               JOIN commerce.subscriptions s ON s.id = p.subscription_id
              CROSS JOIN at
              WHERE ($3::uuid IS NULL OR s.product_id = $3)
                AND ($4::uuid IS NULL OR s.customer_id = $4)
              GROUP BY s.id, p.currency)
         SELECT currency,
                round(COALESCE(sum(before), 0), 2)::text AS start_mrr,
                round(COALESCE(sum(after) FILTER (WHERE still AND NOT was), 0), 2)::text AS new_mrr,
                round(COALESCE(sum(after - before)
                    FILTER (WHERE was AND still AND after > before), 0), 2)::text AS expansion_mrr,
                round(COALESCE(sum(before - after)
                    FILTER (WHERE was AND still AND after < before), 0), 2)::text AS contraction_mrr,
                round(COALESCE(sum(before)
                    FILTER (WHERE was AND NOT still AND status <> 'past_due'), 0), 2)::text AS churned_mrr,
                round(COALESCE(sum(before)
                    FILTER (WHERE was AND NOT still AND status = 'past_due'), 0), 2)::text AS at_risk_mrr,
                round(sum(after), 2)::text AS mrr,
                round(sum(after) * 12, 2)::text AS arr,
                count(*) FILTER (WHERE was) AS active_start,
                count(*) FILTER (WHERE still) AS active,
                count(*) FILTER (WHERE was AND NOT still AND status <> 'past_due') AS churned,
                round(100.0 * count(*) FILTER (WHERE was AND NOT still AND status <> 'past_due')
                    / NULLIF(count(*) FILTER (WHERE was), 0), 2)::text AS churn_rate
           FROM per WHERE was OR still
          GROUP BY currency ORDER BY currency",
    )
    .bind(filter.from)
    .bind(filter.to)
    .bind(filter.product_id)
    .bind(filter.customer_id)
    .fetch_all(&state.pool)
    .await?;

    let trend = sqlx::query_as(
        "WITH months AS (
             SELECT m::date AS month,
                    LEAST(now(), (m + interval '1 month') AT TIME ZONE 'Europe/Rome') AS at
               FROM generate_series(date_trunc('month', $1::date::timestamp) - interval '11 months',
                                    date_trunc('month', $1::date::timestamp),
                                    interval '1 month') AS m)
         SELECT to_char(months.month, 'YYYY-MM') AS month, p.currency::text AS currency,
                round(sum(p.monthly_amount), 2)::text AS total
           FROM months
           JOIN commerce.subscription_periods p ON p.starts_at <= months.at AND p.ends_at > months.at
           JOIN commerce.subscriptions s ON s.id = p.subscription_id
          WHERE ($2::uuid IS NULL OR s.product_id = $2) AND ($3::uuid IS NULL OR s.customer_id = $3)
          GROUP BY 1, 2 ORDER BY 1, 2",
    )
    .bind(filter.to)
    .bind(filter.product_id)
    .bind(filter.customer_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(Metrics {
        from: filter.from,
        to: filter.to,
        currencies,
        trend,
    }))
}
