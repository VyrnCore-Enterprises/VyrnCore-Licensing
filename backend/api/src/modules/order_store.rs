//! Writing orders. Shared by the order API and by subscription renewals.
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Item {
    pub product_id: Uuid,
    pub plan_id: Uuid,
    pub description: String,
    pub quantity: i32,
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    #[schema(value_type = String)]
    pub discount: Decimal,
    #[schema(value_type = String)]
    pub vat_rate: Decimal,
    #[schema(value_type = String)]
    pub tax: Decimal,
    #[schema(value_type = String)]
    pub total: Decimal,
}

#[derive(Serialize, ToSchema)]
pub struct Quote {
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    #[schema(value_type = String)]
    pub discount_total: Decimal,
    #[schema(value_type = String)]
    pub tax_total: Decimal,
    #[schema(value_type = String)]
    pub total: Decimal,
    pub items: Vec<Item>,
}

impl Quote {
    pub fn from_items(items: Vec<Item>) -> Self {
        Self {
            subtotal: items.iter().map(|i| i.total - i.tax + i.discount).sum(),
            discount_total: items.iter().map(|i| i.discount).sum(),
            tax_total: items.iter().map(|i| i.tax).sum(),
            total: items.iter().map(|i| i.total).sum(),
            items,
        }
    }
}

pub struct NewOrder<'a> {
    pub customer_id: Uuid,
    /// Name and VAT number as they are now: the accounting record.
    pub billing: (String, String),
    pub currency: &'a str,
    pub payment_method: &'a str,
    pub coupon_id: Option<Uuid>,
    pub discount_id: Option<Uuid>,
    pub notes: &'a str,
    /// None for orders the system creates.
    pub created_by: Option<Uuid>,
    pub subscription_id: Option<Uuid>,
}

pub async fn insert(
    conn: &mut PgConnection,
    order: NewOrder<'_>,
    quote: &Quote,
) -> Result<(Uuid, String), sqlx::Error> {
    let (id, number): (Uuid, String) = sqlx::query_as(
        "INSERT INTO commerce.orders (number, customer_id, billing_name, billing_vat, currency,
             payment_method, coupon_id, discount_id, subtotal, discount_total, tax_total, total,
             notes, created_by, subscription_id)
         VALUES ('ORD-' || to_char(now() AT TIME ZONE 'Europe/Rome', 'YYYY') || '-' ||
                 lpad(nextval('commerce.order_number_seq')::text, 6, '0'),
                 $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
         RETURNING id, number",
    )
    .bind(order.customer_id)
    .bind(&order.billing.0)
    .bind(&order.billing.1)
    .bind(order.currency)
    .bind(order.payment_method)
    .bind(order.coupon_id)
    .bind(order.discount_id)
    .bind(quote.subtotal)
    .bind(quote.discount_total)
    .bind(quote.tax_total)
    .bind(quote.total)
    .bind(order.notes)
    .bind(order.created_by)
    .bind(order.subscription_id)
    .fetch_one(&mut *conn)
    .await?;
    for (line_no, item) in (1i32..).zip(&quote.items) {
        sqlx::query(
            "INSERT INTO commerce.order_items (order_id, line_no, product_id, plan_id, description,
                 quantity, unit_price, discount, vat_rate, tax, total)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(id)
        .bind(line_no)
        .bind(item.product_id)
        .bind(item.plan_id)
        .bind(&item.description)
        .bind(item.quantity)
        .bind(item.unit_price)
        .bind(item.discount)
        .bind(item.vat_rate)
        .bind(item.tax)
        .bind(item.total)
        .execute(&mut *conn)
        .await?;
    }
    add_history(conn, id, "pending", "", order.created_by).await?;
    Ok((id, number))
}

pub async fn add_history(
    conn: &mut PgConnection,
    order: Uuid,
    status: &str,
    note: &str,
    user: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO commerce.order_status_history (order_id, status, note, changed_by)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(order)
    .bind(status)
    .bind(note)
    .bind(user)
    .execute(conn)
    .await?;
    Ok(())
}
