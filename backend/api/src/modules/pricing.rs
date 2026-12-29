//! Plans, price history, discounts and coupons.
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
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CurrentPrice {
    #[serde(skip)]
    plan_id: Uuid,
    currency: String,
    #[schema(value_type = String)]
    amount: Decimal,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Plan {
    id: Uuid,
    product_id: Uuid,
    product_name: String,
    name: String,
    billing: String,
    interval_count: i32,
    trial_days: i32,
    customer_id: Option<Uuid>,
    active: bool,
    #[sqlx(skip)]
    prices: Vec<CurrentPrice>,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPlan {
    product_id: Uuid,
    name: String,
    /// one_time, month or year; `interval_count` gives custom periods.
    billing: String,
    interval_count: i32,
    trial_days: i32,
    customer_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPrice {
    currency: String,
    #[schema(value_type = String)]
    amount: Decimal,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct PriceRecord {
    currency: String,
    #[schema(value_type = String)]
    amount: Decimal,
    valid_from: DateTime<Utc>,
    valid_to: Option<DateTime<Utc>>,
    created_by_name: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Discount {
    id: Uuid,
    name: String,
    kind: String,
    #[schema(value_type = String)]
    value: Decimal,
    currency: Option<String>,
    starts_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
    active: bool,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewDiscount {
    name: String,
    kind: String,
    #[schema(value_type = String)]
    value: Decimal,
    currency: Option<String>,
    starts_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Coupon {
    id: Uuid,
    code: String,
    discount_id: Uuid,
    discount_name: String,
    max_redemptions: Option<i32>,
    redemptions: i32,
    active: bool,
}

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewCoupon {
    code: String,
    discount_id: Uuid,
    max_redemptions: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Active {
    active: bool,
}

#[derive(Deserialize, IntoParams)]
pub struct PlanFilter {
    product_id: Option<Uuid>,
}

#[utoipa::path(get, path = "/admin/v1/plans", params(PlanFilter),
    responses((status = 200, body = [Plan])))]
pub async fn list_plans(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<PlanFilter>,
) -> ApiResult<Json<Vec<Plan>>> {
    auth.require(Permission::PricingRead)?;
    let mut plans: Vec<Plan> = sqlx::query_as(
        "SELECT p.id, p.product_id, pr.name AS product_name, p.name, p.billing,
                p.interval_count, p.trial_days, p.customer_id, p.active
           FROM commerce.pricing_plans p
           JOIN commerce.products pr ON pr.id = p.product_id
          WHERE $1::uuid IS NULL OR p.product_id = $1
          ORDER BY lower(pr.name), p.created_at",
    )
    .bind(filter.product_id)
    .fetch_all(&state.pool)
    .await?;
    let ids: Vec<Uuid> = plans.iter().map(|p| p.id).collect();
    let prices: Vec<CurrentPrice> = sqlx::query_as(
        "SELECT plan_id, currency::text AS currency, amount FROM commerce.product_prices
          WHERE valid_to IS NULL AND plan_id = ANY($1) ORDER BY currency",
    )
    .bind(&ids)
    .fetch_all(&state.pool)
    .await?;
    for price in prices {
        if let Some(plan) = plans.iter_mut().find(|p| p.id == price.plan_id) {
            plan.prices.push(price);
        }
    }
    Ok(Json(plans))
}

#[utoipa::path(post, path = "/admin/v1/plans", request_body = NewPlan,
    responses((status = 201), (status = 403), (status = 422)))]
pub async fn create_plan(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<NewPlan>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::PricingWrite)?;
    let name = validate::required("name", &body.name, 100)?;
    validate::one_of("billing", &body.billing, &["one_time", "month", "year"])?;
    if !(1..=120).contains(&body.interval_count) || !(0..=365).contains(&body.trial_days) {
        return Err(ApiError::invalid(
            "interval_count or trial_days out of range",
        ));
    }
    if body.billing == "one_time" && (body.trial_days != 0 || body.interval_count != 1) {
        return Err(ApiError::invalid(
            "one-time plans have no trial or interval",
        ));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.pricing_plans
             (product_id, name, billing, interval_count, trial_days, customer_id)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(body.product_id)
    .bind(name)
    .bind(&body.billing)
    .bind(body.interval_count)
    .bind(body.trial_days)
    .bind(body.customer_id)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "plan.create",
        "plan",
        id,
        None,
        serde_json::to_value(&body).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Shared by the three activate/deactivate endpoints. `sql` returns the updated id.
async fn toggle(
    auth: &Auth,
    state: &AppState,
    entity: &str,
    sql: &'static str,
    id: Uuid,
    active: bool,
) -> ApiResult<StatusCode> {
    auth.require(Permission::PricingWrite)?;
    let mut tx = state.pool.begin().await?;
    sqlx::query(sql)
        .bind(id)
        .bind(active)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let action = format!("{entity}.active_changed");
    auth.audit(
        &mut tx,
        &action,
        entity,
        id,
        None,
        Some(json!({ "active": active })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/admin/v1/plans/{id}/active", params(("id" = Uuid, Path)),
    request_body = Active, responses((status = 204)))]
pub async fn set_plan_active(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Active>,
) -> ApiResult<StatusCode> {
    let sql = "UPDATE commerce.pricing_plans SET active = $2 WHERE id = $1 RETURNING id";
    toggle(&auth, &state, "plan", sql, id, body.active).await
}

#[utoipa::path(post, path = "/admin/v1/plans/{id}/prices", params(("id" = Uuid, Path)),
    request_body = NewPrice, responses((status = 201), (status = 403), (status = 422)))]
pub async fn set_price(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPrice>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::PricingWrite)?;
    validate::one_of("currency", &body.currency, &CURRENCIES)?;
    validate::amount("amount", body.amount)?;
    let mut tx = state.pool.begin().await?;
    // The plan row lock serialises concurrent price changes.
    sqlx::query("SELECT id FROM commerce.pricing_plans WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let previous: Option<Decimal> = sqlx::query_scalar(
        "UPDATE commerce.product_prices SET valid_to = now()
          WHERE plan_id = $1 AND currency = $2 AND valid_to IS NULL RETURNING amount",
    )
    .bind(id)
    .bind(&body.currency)
    .fetch_optional(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO commerce.product_prices (plan_id, currency, amount, created_by)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(&body.currency)
    .bind(body.amount)
    .bind(auth.principal.user_id)
    .execute(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "price.change",
        "plan",
        id,
        previous.map(|a| json!({ "currency": body.currency, "amount": a })),
        Some(json!({ "currency": body.currency, "amount": body.amount })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

#[utoipa::path(get, path = "/admin/v1/plans/{id}/prices", params(("id" = Uuid, Path)),
    responses((status = 200, body = [PriceRecord])))]
pub async fn price_history(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<PriceRecord>>> {
    auth.require(Permission::PricingRead)?;
    let rows = sqlx::query_as(
        "SELECT p.currency::text AS currency, p.amount, p.valid_from, p.valid_to,
                u.display_name AS created_by_name
           FROM commerce.product_prices p JOIN commerce.users u ON u.id = p.created_by
          WHERE p.plan_id = $1 ORDER BY p.valid_from DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/discounts", responses((status = 200, body = [Discount])))]
pub async fn list_discounts(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Discount>>> {
    auth.require(Permission::PricingRead)?;
    let rows = sqlx::query_as(
        "SELECT id, name, kind, value, currency::text AS currency, starts_at, ends_at, active
           FROM commerce.discounts ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/admin/v1/discounts", request_body = NewDiscount,
    responses((status = 201), (status = 403), (status = 422)))]
pub async fn create_discount(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<NewDiscount>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::PricingWrite)?;
    let name = validate::required("name", &body.name, 100)?;
    validate::amount("value", body.value)?;
    let valid = body.value > Decimal::ZERO
        && match body.kind.as_str() {
            "percent" => body.value <= Decimal::ONE_HUNDRED && body.currency.is_none(),
            "fixed" => body
                .currency
                .as_deref()
                .is_some_and(|c| CURRENCIES.contains(&c)),
            _ => false,
        };
    if !valid {
        return Err(ApiError::invalid(
            "percent needs 0-100 without currency; fixed needs a currency",
        ));
    }
    if body
        .starts_at
        .zip(body.ends_at)
        .is_some_and(|(s, e)| e <= s)
    {
        return Err(ApiError::invalid("ends_at must follow starts_at"));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.discounts (name, kind, value, currency, starts_at, ends_at)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(name)
    .bind(&body.kind)
    .bind(body.value)
    .bind(&body.currency)
    .bind(body.starts_at)
    .bind(body.ends_at)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "discount.create",
        "discount",
        id,
        None,
        serde_json::to_value(&body).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/discounts/{id}/active", params(("id" = Uuid, Path)),
    request_body = Active, responses((status = 204)))]
pub async fn set_discount_active(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Active>,
) -> ApiResult<StatusCode> {
    let sql = "UPDATE commerce.discounts SET active = $2 WHERE id = $1 RETURNING id";
    toggle(&auth, &state, "discount", sql, id, body.active).await
}

#[utoipa::path(get, path = "/admin/v1/coupons", responses((status = 200, body = [Coupon])))]
pub async fn list_coupons(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Coupon>>> {
    auth.require(Permission::PricingRead)?;
    let rows = sqlx::query_as(
        "SELECT c.id, c.code, c.discount_id, d.name AS discount_name, c.max_redemptions,
                c.redemptions, c.active
           FROM commerce.coupons c JOIN commerce.discounts d ON d.id = c.discount_id
          ORDER BY c.created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/admin/v1/coupons", request_body = NewCoupon,
    responses((status = 201), (status = 409), (status = 422)))]
pub async fn create_coupon(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<NewCoupon>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::PricingWrite)?;
    let code = body.code.trim().to_ascii_uppercase();
    let code_ok = (3..=40).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !code_ok || body.max_redemptions.is_some_and(|m| m <= 0) {
        return Err(ApiError::invalid("invalid coupon code or redemption limit"));
    }
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.coupons (code, discount_id, max_redemptions)
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&code)
    .bind(body.discount_id)
    .bind(body.max_redemptions)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "coupon.create",
        "coupon",
        id,
        None,
        serde_json::to_value(&body).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/coupons/{id}/active", params(("id" = Uuid, Path)),
    request_body = Active, responses((status = 204)))]
pub async fn set_coupon_active(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Active>,
) -> ApiResult<StatusCode> {
    let sql = "UPDATE commerce.coupons SET active = $2 WHERE id = $1 RETURNING id";
    toggle(&auth, &state, "coupon", sql, id, body.active).await
}

/// What an order line needs to know about a sellable plan.
#[derive(sqlx::FromRow)]
pub(crate) struct Sellable {
    pub product_id: Uuid,
    pub description: String,
    pub list_price: Decimal,
    pub vat_rate: Option<Decimal>,
}

/// `None` unless the plan and product are on sale to this customer in this currency.
pub(crate) async fn sellable(
    conn: &mut PgConnection,
    plan_id: Uuid,
    customer_id: Uuid,
    currency: &str,
) -> Result<Option<Sellable>, sqlx::Error> {
    sqlx::query_as(
        "SELECT pr.id AS product_id, pr.name || ' — ' || p.name AS description,
                pp.amount AS list_price, pr.vat_rate
           FROM commerce.pricing_plans p
           JOIN commerce.products pr ON pr.id = p.product_id
           JOIN commerce.product_prices pp
             ON pp.plan_id = p.id AND pp.valid_to IS NULL AND pp.currency = $3
          WHERE p.id = $1 AND p.active AND pr.status = 'active' AND pr.available
            AND (p.customer_id IS NULL OR p.customer_id = $2)",
    )
    .bind(plan_id)
    .bind(customer_id)
    .bind(currency)
    .fetch_optional(conn)
    .await
}

pub(crate) struct AppliedDiscount {
    pub coupon_id: Option<Uuid>,
    pub discount_id: Uuid,
    pub kind: String,
    pub value: Decimal,
}

/// Looks up a coupon or a named discount that is usable now. `lock` holds the
/// coupon row so that its redemption limit holds under concurrency.
pub(crate) async fn usable_discount(
    conn: &mut PgConnection,
    coupon_code: Option<&str>,
    discount_id: Option<Uuid>,
    currency: &str,
    lock: bool,
) -> ApiResult<Option<AppliedDiscount>> {
    let (coupon_id, discount_id) = match (coupon_code, discount_id) {
        (Some(_), Some(_)) => {
            return Err(ApiError::invalid(
                "use either a coupon or a discount, not both",
            ));
        }
        (None, None) => return Ok(None),
        (None, Some(id)) => (None, id),
        (Some(code), None) => {
            let sql = if lock {
                "SELECT id, discount_id FROM commerce.coupons
                  WHERE code = $1 AND active
                    AND (max_redemptions IS NULL OR redemptions < max_redemptions)
                  FOR UPDATE"
            } else {
                "SELECT id, discount_id FROM commerce.coupons
                  WHERE code = $1 AND active
                    AND (max_redemptions IS NULL OR redemptions < max_redemptions)"
            };
            let (coupon, discount): (Uuid, Uuid) = sqlx::query_as(sql)
                .bind(code.trim().to_ascii_uppercase())
                .fetch_optional(&mut *conn)
                .await?
                .ok_or_else(|| ApiError::invalid("coupon not valid or used up"))?;
            (Some(coupon), discount)
        }
    };
    let (kind, value): (String, Decimal) = sqlx::query_as(
        "SELECT kind, value FROM commerce.discounts
          WHERE id = $1 AND active
            AND (starts_at IS NULL OR starts_at <= now())
            AND (ends_at IS NULL OR ends_at > now())
            AND (currency IS NULL OR currency = $2)",
    )
    .bind(discount_id)
    .bind(currency)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| ApiError::invalid("discount not valid for this order"))?;
    Ok(Some(AppliedDiscount {
        coupon_id,
        discount_id,
        kind,
        value,
    }))
}

/// `delta` is +1 when an order takes the coupon and -1 when it is cancelled.
pub(crate) async fn count_redemption(
    conn: &mut PgConnection,
    coupon_id: Uuid,
    delta: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE commerce.coupons SET redemptions = redemptions + $2 WHERE id = $1")
        .bind(coupon_id)
        .bind(delta)
        .execute(conn)
        .await?;
    Ok(())
}
