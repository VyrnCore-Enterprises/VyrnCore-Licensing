//! What a paid order gives the customer, and what a full refund takes back.
//! The only place where subscriptions, licences and entitlements are activated.
use super::{licenses, order_store};
use sqlx::PgConnection;
use uuid::Uuid;

pub async fn log_subscription(
    conn: &mut PgConnection,
    subscription: Uuid,
    event: &str,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO commerce.subscription_events (subscription_id, event, actor)
         VALUES ($1, $2, $3)",
    )
    .bind(subscription)
    .bind(event)
    .bind(actor)
    .execute(conn)
    .await?;
    Ok(())
}

/// Whether the order renews a subscription that is over: nothing is left to pay for.
pub async fn renews_ended_subscription(
    conn: &mut PgConnection,
    order: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM commerce.orders o
           JOIN commerce.subscriptions s ON s.id = o.subscription_id
          WHERE o.id = $1 AND o.provisioned_at IS NULL AND s.status IN ('cancelled', 'expired'))",
    )
    .bind(order)
    .fetch_one(conn)
    .await
}

/// Activates an order once, when what was collected covers its total (a free order
/// covers it by definition). Safe to call repeatedly: the order row is locked.
pub async fn settle(
    conn: &mut PgConnection,
    order: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let due: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT o.status, o.subscription_id FROM commerce.orders o
          WHERE o.id = $1 AND o.provisioned_at IS NULL AND o.status <> 'cancelled'
            AND o.total <= (SELECT COALESCE(sum(p.amount - COALESCE(
                    (SELECT sum(r.amount) FROM commerce.refunds r WHERE r.payment_id = p.id), 0)), 0)
                  FROM commerce.payments p WHERE p.order_id = o.id AND p.status = 'succeeded')
          FOR UPDATE OF o",
    )
    .bind(order)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((status, subscription)) = due else {
        return Ok(());
    };
    if status == "pending" {
        sqlx::query("UPDATE commerce.orders SET status = 'confirmed' WHERE id = $1")
            .bind(order)
            .execute(&mut *conn)
            .await?;
        order_store::add_history(conn, order, "confirmed", "pagamento completo", actor).await?;
    }
    match subscription {
        Some(subscription) => renew(conn, order, subscription, actor).await?,
        None => provision(conn, order, actor).await?,
    }
    sqlx::query("UPDATE commerce.orders SET provisioned_at = now() WHERE id = $1")
        .bind(order)
        .execute(conn)
        .await?;
    Ok(())
}

/// A paid renewal moves the subscription one period forward. A different plan on
/// the order means a plan change: the new interval starts from the old period end.
async fn renew(
    conn: &mut PgConnection,
    order: Uuid,
    subscription: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let renewed = sqlx::query(
        "WITH line AS (
             SELECT i.plan_id, i.unit_price,
                    p.interval_count * CASE p.billing WHEN 'year' THEN 12 ELSE 1 END AS months
               FROM commerce.order_items i JOIN commerce.pricing_plans p ON p.id = i.plan_id
              WHERE i.order_id = $1 AND i.line_no = 1),
         next AS (
             SELECT line.*,
                    CASE WHEN s.plan_id = line.plan_id THEN s.anchor ELSE s.current_period_end END AS anchor,
                    CASE WHEN s.plan_id = line.plan_id THEN s.periods_paid ELSE 0 END + 1 AS periods
               FROM commerce.subscriptions s, line WHERE s.id = $2)
         UPDATE commerce.subscriptions s SET
                plan_id = next.plan_id, unit_price = next.unit_price,
                pending_plan_id = NULLIF(s.pending_plan_id, next.plan_id),
                anchor = next.anchor, periods_paid = next.periods,
                current_period_start = s.current_period_end,
                current_period_end = next.anchor + make_interval(months => next.months * next.periods),
                status = CASE WHEN s.status = 'suspended' THEN 'suspended' ELSE 'active' END
           FROM next
          WHERE s.id = $2 AND s.status NOT IN ('cancelled', 'expired')",
    )
    .bind(order)
    .bind(subscription)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if renewed == 0 {
        // Money already on its way when the subscription ended: kept so it can be refunded.
        return log_subscription(conn, subscription, "paid_after_end", actor).await;
    }
    record_period(conn, subscription).await?;
    log_subscription(conn, subscription, "renewed", actor).await
}

/// Keeps the period just paid: the history behind MRR and churn.
async fn record_period(conn: &mut PgConnection, subscription: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO commerce.subscription_periods
             (subscription_id, starts_at, ends_at, currency, monthly_amount)
         SELECT s.id, s.current_period_start, s.current_period_end, s.currency,
                s.unit_price * s.quantity
                    / (p.interval_count * CASE p.billing WHEN 'year' THEN 12 ELSE 1 END)
           FROM commerce.subscriptions s JOIN commerce.pricing_plans p ON p.id = s.plan_id
          WHERE s.id = $1",
    )
    .bind(subscription)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Line {
    product_id: Uuid,
    plan_id: Uuid,
    quantity: i32,
    unit_price: rust_decimal::Decimal,
    recurring: bool,
    months: i32,
}

/// Creates what each line of a new order buys.
async fn provision(
    conn: &mut PgConnection,
    order: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let (customer, currency, method): (Uuid, String, String) = sqlx::query_as(
        "SELECT customer_id, currency::text, payment_method FROM commerce.orders WHERE id = $1",
    )
    .bind(order)
    .fetch_one(&mut *conn)
    .await?;
    let lines: Vec<Line> = sqlx::query_as(
        "SELECT i.product_id, i.plan_id, i.quantity, i.unit_price, p.billing <> 'one_time' AS recurring,
                p.interval_count * CASE p.billing WHEN 'year' THEN 12 ELSE 1 END AS months
           FROM commerce.order_items i JOIN commerce.pricing_plans p ON p.id = i.plan_id
          WHERE i.order_id = $1 ORDER BY i.line_no",
    )
    .bind(order)
    .fetch_all(&mut *conn)
    .await?;
    for line in lines {
        let subscription = if line.recurring {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO commerce.subscriptions (customer_id, product_id, plan_id, currency,
                     quantity, unit_price, payment_method, status, anchor, periods_paid,
                     current_period_start, current_period_end, origin_order_id)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'active', now(), 1, now(),
                         now() + make_interval(months => $8), $9)
                 RETURNING id",
            )
            .bind(customer)
            .bind(line.product_id)
            .bind(line.plan_id)
            .bind(&currency)
            .bind(line.quantity)
            .bind(line.unit_price)
            .bind(&method)
            .bind(line.months)
            .bind(order)
            .fetch_one(&mut *conn)
            .await?;
            record_period(conn, id).await?;
            log_subscription(conn, id, "activated", actor).await?;
            Some(id)
        } else {
            None
        };
        grant(
            conn,
            customer,
            line.product_id,
            line.quantity,
            Some(order),
            subscription,
        )
        .await?;
    }
    Ok(())
}

/// Licences and entitlements for a product; a bundle grants those of its parts.
pub async fn grant(
    conn: &mut PgConnection,
    customer: Uuid,
    product: Uuid,
    quantity: i32,
    order: Option<Uuid>,
    subscription: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let parts: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT p.id, p.product_type, b.quantity::bigint * $2 FROM commerce.product_bundle_items b
           JOIN commerce.products p ON p.id = b.product_id WHERE b.bundle_id = $1
         UNION ALL
         SELECT id, product_type, $2::bigint FROM commerce.products
          WHERE id = $1 AND product_type <> 'bundle'",
    )
    .bind(product)
    .bind(quantity)
    .fetch_all(&mut *conn)
    .await?;
    let source = if subscription.is_some() {
        "subscription"
    } else {
        "order"
    };
    for (part, kind, units) in parts {
        if matches!(kind.as_str(), "software" | "digital_license") {
            let license: Uuid = sqlx::query_scalar(
                "INSERT INTO commerce.licenses
                     (customer_id, product_id, order_id, subscription_id, max_activations)
                 VALUES ($1, $2, $3, $4, LEAST($5, 100000)) RETURNING id",
            )
            .bind(customer)
            .bind(part)
            .bind(order)
            .bind(subscription)
            .bind(units)
            .fetch_one(&mut *conn)
            .await?;
            licenses::log_event(conn, license, "issued").await?;
        }
        sqlx::query(
            "INSERT INTO commerce.entitlement_assignments
                 (customer_id, product_id, feature_key, limit_value, source, order_id, subscription_id)
             SELECT $1, $2, 'access', NULL::bigint, $3, $4::uuid, $5::uuid
             UNION ALL
             SELECT $1, $2, key, limit_value::bigint * $6, $3, $4, $5
               FROM commerce.entitlements WHERE product_id = $2 AND active",
        )
        .bind(customer)
        .bind(part)
        .bind(source)
        .bind(order)
        .bind(subscription)
        .bind(units)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Cancels unpaid renewal orders of a subscription and fails their pending payments.
pub async fn cancel_open_renewals(
    conn: &mut PgConnection,
    subscription: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let orders: Vec<Uuid> = sqlx::query_scalar(
        "SELECT o.id FROM commerce.orders o
          WHERE o.subscription_id = $1 AND o.provisioned_at IS NULL AND o.status <> 'cancelled'
            AND NOT EXISTS (SELECT 1 FROM commerce.payments p
                             WHERE p.order_id = o.id AND p.status = 'succeeded')
          FOR UPDATE OF o",
    )
    .bind(subscription)
    .fetch_all(&mut *conn)
    .await?;
    for order in orders {
        sqlx::query("UPDATE commerce.orders SET status = 'cancelled' WHERE id = $1")
            .bind(order)
            .execute(&mut *conn)
            .await?;
        fail_pending_payments(conn, order).await?;
        order_store::add_history(conn, order, "cancelled", "rinnovo annullato", actor).await?;
    }
    Ok(())
}

pub async fn fail_pending_payments(
    conn: &mut PgConnection,
    order: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE commerce.payments SET status = 'failed', settled_at = now()
          WHERE order_id = $1 AND status = 'pending'",
    )
    .bind(order)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn end_subscription(
    conn: &mut PgConnection,
    subscription: Uuid,
    status: &str,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE commerce.subscriptions SET status = $2, auto_renew = false, pending_plan_id = NULL
          WHERE id = $1",
    )
    .bind(subscription)
    .bind(status)
    .execute(&mut *conn)
    .await?;
    // Recurring revenue stops now, whatever the period had still to run.
    sqlx::query(
        "UPDATE commerce.subscription_periods
            SET ends_at = GREATEST(starts_at, LEAST(ends_at, now()))
          WHERE subscription_id = $1 AND ends_at > now()",
    )
    .bind(subscription)
    .execute(&mut *conn)
    .await?;
    cancel_open_renewals(conn, subscription, actor).await?;
    log_subscription(conn, subscription, status, actor).await
}

/// Takes back everything an order gave: licences, rights and subscriptions.
pub async fn revoke(
    conn: &mut PgConnection,
    order: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let subscriptions: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM commerce.subscriptions
          WHERE (origin_order_id = $1
                 OR id = (SELECT subscription_id FROM commerce.orders WHERE id = $1))
            AND status NOT IN ('cancelled', 'expired')",
    )
    .bind(order)
    .fetch_all(&mut *conn)
    .await?;
    for subscription in subscriptions {
        end_subscription(conn, subscription, "cancelled", actor).await?;
    }
    sqlx::query(
        "UPDATE commerce.licenses SET status = 'revoked', revoked_reason = 'ordine rimborsato o annullato'
          WHERE order_id = $1 AND status <> 'revoked'",
    )
    .bind(order)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE commerce.entitlement_assignments SET revoked_at = now()
          WHERE order_id = $1 AND revoked_at IS NULL",
    )
    .bind(order)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE commerce.orders SET deprovisioned_at = now() WHERE id = $1")
        .bind(order)
        .execute(conn)
        .await?;
    Ok(())
}
