//! Tabular reports with filters. One table shape feeds the screen, CSV and PDF.
//! Read-only over the other modules' tables; every export is audited.
mod export;
pub mod metrics;

use crate::{
    error::{ApiError, ApiResult},
    files,
    http::{AppState, Auth},
    validate,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{Datelike, NaiveDate};
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{AssertSqlSafe, PgPool, Row, postgres::PgRow};
use std::collections::BTreeMap;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// A report larger than this is refused, never silently cut.
const MAX_ROWS: usize = 5000;

#[derive(Deserialize, IntoParams)]
pub struct Params {
    /// First day, Europe/Rome. Defaults to 1 January.
    from: Option<NaiveDate>,
    /// Last day, included. Defaults to today.
    to: Option<NaiveDate>,
    product_id: Option<Uuid>,
    customer_id: Option<Uuid>,
    /// one_time, new_subscription or renewal.
    sale_type: Option<String>,
    /// json (default), csv or pdf.
    format: Option<String>,
}

pub struct Filter {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub product_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    pub sale_type: Option<String>,
}

impl Params {
    /// A filter a report cannot honour is an error, not ignored.
    fn check(&self, auth: &Auth, supported: &[&str], today: NaiveDate) -> ApiResult<Filter> {
        let sale_type = self.sale_type.clone().filter(|s| !s.is_empty());
        for (given, name) in [
            (self.from.is_some() || self.to.is_some(), "period"),
            (self.product_id.is_some(), "product"),
            (self.customer_id.is_some(), "customer"),
            (sale_type.is_some(), "sale_type"),
        ] {
            if given && !supported.contains(&name) {
                return Err(ApiError::invalid(format!(
                    "this report cannot be filtered by {name}"
                )));
            }
        }
        if self.customer_id.is_some() {
            auth.require(Permission::CustomersRead)?;
        }
        if let Some(sale_type) = &sale_type {
            validate::one_of(
                "sale_type",
                sale_type,
                &["one_time", "new_subscription", "renewal"],
            )?;
        }
        let to = self.to.unwrap_or(today);
        let from = self
            .from
            .unwrap_or_else(|| NaiveDate::from_ymd_opt(to.year(), 1, 1).unwrap_or(to));
        if from > to || !(2000..=2200).contains(&from.year()) || !(2000..=2200).contains(&to.year())
        {
            return Err(ApiError::invalid("invalid period"));
        }
        Ok(Filter {
            from,
            to,
            product_id: self.product_id,
            customer_id: self.customer_id,
            sale_type,
        })
    }
}

/// The database knows Italy's daylight saving time.
async fn today_in_rome(pool: &PgPool) -> Result<NaiveDate, sqlx::Error> {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Europe/Rome')::date")
        .fetch_one(pool)
        .await
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Date,
    Number,
    Money,
}

#[derive(Serialize, ToSchema)]
pub struct Column {
    label: &'static str,
    kind: Kind,
}

#[derive(Serialize, ToSchema)]
pub struct Total {
    label: &'static str,
    currency: String,
    #[schema(value_type = String)]
    value: Decimal,
}

/// Cells are raw values: decimal strings and ISO dates.
#[derive(Serialize, ToSchema)]
pub struct Table {
    title: &'static str,
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    totals: Vec<Total>,
}

struct Definition {
    id: &'static str,
    title: &'static str,
    /// Needed on top of reports.read.
    needs: &'static [Permission],
    filters: &'static [&'static str],
    columns: &'static [(&'static str, Kind)],
    /// Selects one text value per column, reading its filters from `f`.
    sql: &'static str,
}

use Kind::{Date, Money, Number, Text};
use Permission::{CustomersRead, PaymentsRead, SubscriptionsRead};

const SALE_TYPE: &str = "CASE WHEN pl.billing = 'one_time' THEN 'one_time'
    WHEN o.subscription_id IS NULL THEN 'new_subscription' ELSE 'renewal' END";

/// Orders (aliased `o`) that count as sales: confirmed or fulfilled, and not refunded in full.
pub const SOLD: &str = "o.status IN ('confirmed', 'fulfilled') AND NOT EXISTS (
    SELECT 1 FROM commerce.payments p
      LEFT JOIN commerce.refunds r ON r.payment_id = p.id
     WHERE p.order_id = o.id AND p.status = 'succeeded'
    HAVING count(r.id) > 0
       AND sum(r.amount) >= (SELECT sum(x.amount) FROM commerce.payments x
                              WHERE x.order_id = o.id AND x.status = 'succeeded'))";

/// Order lines of sales that pass every filter.
const LINES: &str = "FROM commerce.order_items i
    JOIN commerce.orders o ON o.id = i.order_id
    JOIN commerce.products pr ON pr.id = i.product_id
    JOIN commerce.pricing_plans pl ON pl.id = i.plan_id
    JOIN commerce.customers c ON c.id = o.customer_id
   CROSS JOIN f
   WHERE {SOLD}
     AND (o.created_at AT TIME ZONE 'Europe/Rome')::date BETWEEN f.from_day AND f.to_day
     AND (f.product IS NULL OR i.product_id = f.product)
     AND (f.customer IS NULL OR o.customer_id = f.customer)
     AND (f.sale_type IS NULL OR f.sale_type = {SALE_TYPE})";

const REPORTS: &[Definition] = &[
    Definition {
        id: "sales",
        title: "Vendite",
        needs: &[CustomersRead],
        filters: &["period", "product", "customer", "sale_type"],
        columns: &[
            ("Data", Date),
            ("Ordine", Text),
            ("Cliente", Text),
            ("Descrizione", Text),
            ("Tipo", Text),
            ("Quantità", Number),
            ("Imponibile", Money),
            ("IVA", Money),
            ("Totale", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT (o.created_at AT TIME ZONE 'Europe/Rome')::date::text, o.number,
                     o.billing_name, i.description,
                     CASE {SALE_TYPE} WHEN 'one_time' THEN 'Una tantum'
                          WHEN 'renewal' THEN 'Rinnovo' ELSE 'Nuovo abbonamento' END,
                     i.quantity::text, (i.total - i.tax)::text, i.tax::text, i.total::text,
                     o.currency::text
                {LINES}
               ORDER BY o.created_at, o.number, i.line_no",
    },
    Definition {
        id: "revenue",
        title: "Incassi e rimborsi",
        needs: &[CustomersRead, PaymentsRead],
        filters: &["period", "customer"],
        columns: &[
            ("Data", Date),
            ("Ordine", Text),
            ("Cliente", Text),
            ("Movimento", Text),
            ("Metodo", Text),
            ("Riferimento", Text),
            ("Importo", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT (m.at AT TIME ZONE 'Europe/Rome')::date::text, o.number, o.billing_name,
                     m.movement,
                     CASE m.method WHEN 'bank_transfer' THEN 'Bonifico' WHEN 'card' THEN 'Carta'
                          WHEN 'cash' THEN 'Contanti' ELSE 'Altro' END,
                     m.reference, m.amount::text, o.currency::text
                FROM (SELECT order_id, settled_at AS at, 'Incasso' AS movement, method,
                             provider_reference AS reference, amount
                        FROM commerce.payments WHERE status = 'succeeded'
                      UNION ALL
                      SELECT p.order_id, r.created_at, 'Rimborso', p.method, p.provider_reference,
                             -r.amount
                        FROM commerce.refunds r JOIN commerce.payments p ON p.id = r.payment_id) m
                JOIN commerce.orders o ON o.id = m.order_id
               CROSS JOIN f
               WHERE (m.at AT TIME ZONE 'Europe/Rome')::date BETWEEN f.from_day AND f.to_day
                 AND (f.customer IS NULL OR o.customer_id = f.customer)
               ORDER BY m.at, o.number",
    },
    Definition {
        id: "subscriptions",
        title: "Abbonamenti",
        needs: &[CustomersRead, SubscriptionsRead],
        filters: &["product", "customer"],
        columns: &[
            ("Cliente", Text),
            ("Prodotto", Text),
            ("Piano", Text),
            ("Stato", Text),
            ("Dal", Date),
            ("Fine periodo", Date),
            ("Rinnovo automatico", Text),
            ("MRR", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT c.name, pr.name, pl.name,
                     CASE s.status WHEN 'trialing' THEN 'In prova' WHEN 'active' THEN 'Attivo'
                          WHEN 'past_due' THEN 'Da pagare' WHEN 'suspended' THEN 'Sospeso'
                          WHEN 'cancelled' THEN 'Cancellato' ELSE 'Scaduto' END,
                     (s.created_at AT TIME ZONE 'Europe/Rome')::date::text,
                     (s.current_period_end AT TIME ZONE 'Europe/Rome')::date::text,
                     CASE WHEN s.auto_renew THEN 'Sì' ELSE 'No' END,
                     COALESCE((SELECT sum(p.monthly_amount) FROM commerce.subscription_periods p
                                WHERE p.subscription_id = s.id AND p.starts_at <= now()
                                  AND p.ends_at > now()), 0)::text,
                     s.currency::text
                FROM commerce.subscriptions s
                JOIN commerce.customers c ON c.id = s.customer_id
                JOIN commerce.products pr ON pr.id = s.product_id
                JOIN commerce.pricing_plans pl ON pl.id = s.plan_id
               CROSS JOIN f
               WHERE (f.product IS NULL OR s.product_id = f.product)
                 AND (f.customer IS NULL OR s.customer_id = f.customer)
               ORDER BY c.name, pr.name",
    },
    Definition {
        id: "renewals",
        title: "Rinnovi",
        needs: &[CustomersRead, SubscriptionsRead],
        filters: &["period", "product", "customer"],
        columns: &[
            ("Data", Date),
            ("Ordine", Text),
            ("Cliente", Text),
            ("Prodotto", Text),
            ("Esito", Text),
            ("Totale", Money),
            ("Incassato", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT (o.created_at AT TIME ZONE 'Europe/Rome')::date::text, o.number,
                     o.billing_name, pr.name,
                     CASE WHEN o.status = 'cancelled' THEN 'Annullato'
                          WHEN o.provisioned_at IS NOT NULL THEN 'Pagato' ELSE 'In attesa' END,
                     o.total::text,
                     COALESCE((SELECT sum(p.amount - COALESCE((SELECT sum(r.amount)
                                   FROM commerce.refunds r WHERE r.payment_id = p.id), 0))
                                 FROM commerce.payments p
                                WHERE p.order_id = o.id AND p.status = 'succeeded'), 0)::text,
                     o.currency::text
                FROM commerce.orders o
                JOIN commerce.subscriptions s ON s.id = o.subscription_id
                JOIN commerce.products pr ON pr.id = s.product_id
               CROSS JOIN f
               WHERE (o.created_at AT TIME ZONE 'Europe/Rome')::date BETWEEN f.from_day AND f.to_day
                 AND (f.product IS NULL OR s.product_id = f.product)
                 AND (f.customer IS NULL OR o.customer_id = f.customer)
               ORDER BY o.created_at, o.number",
    },
    Definition {
        id: "customers",
        title: "Clienti",
        needs: &[CustomersRead],
        filters: &["period", "product", "customer"],
        columns: &[
            ("Cliente", Text),
            ("Nuovo nel periodo", Text),
            ("Ordini", Number),
            ("Imponibile", Money),
            ("Totale", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT c.name,
                     CASE WHEN (c.created_at AT TIME ZONE 'Europe/Rome')::date
                               BETWEEN min(f.from_day) AND min(f.to_day) THEN 'Sì' ELSE 'No' END,
                     count(DISTINCT o.id)::text, sum(i.total - i.tax)::text, sum(i.total)::text,
                     o.currency::text
                {LINES}
               GROUP BY c.id, o.currency
               ORDER BY sum(i.total) DESC, c.name",
    },
    Definition {
        id: "products",
        title: "Prodotti",
        needs: &[],
        filters: &["period", "product", "customer", "sale_type"],
        columns: &[
            ("SKU", Text),
            ("Prodotto", Text),
            ("Quantità", Number),
            ("Imponibile", Money),
            ("Totale", Money),
            ("Valuta", Text),
        ],
        sql: "SELECT pr.sku, pr.name, sum(i.quantity)::text, sum(i.total - i.tax)::text,
                     sum(i.total)::text, o.currency::text
                {LINES}
               GROUP BY pr.id, o.currency
               ORDER BY sum(i.total) DESC, pr.name",
    },
    Definition {
        id: "accountant",
        title: "Riepilogo per il commercialista",
        needs: &[CustomersRead, PaymentsRead],
        filters: &["period", "customer"],
        columns: &[
            ("Data", Date),
            ("Ordine", Text),
            ("Cliente", Text),
            ("Partita IVA", Text),
            ("Codice fiscale", Text),
            ("Aliquota IVA %", Number),
            ("Imponibile", Money),
            ("IVA", Money),
            ("Totale", Money),
            ("Valuta", Text),
        ],
        // The fifth value is the customer id, replaced by the decrypted tax code.
        sql: "SELECT (o.created_at AT TIME ZONE 'Europe/Rome')::date::text, o.number,
                     o.billing_name, o.billing_vat, o.customer_id::text,
                     trim_scale(i.vat_rate)::text, sum(i.total - i.tax)::text, sum(i.tax)::text,
                     sum(i.total)::text, o.currency::text
                FROM commerce.order_items i JOIN commerce.orders o ON o.id = i.order_id
               CROSS JOIN f
               WHERE {SOLD}
                 AND (o.created_at AT TIME ZONE 'Europe/Rome')::date BETWEEN f.from_day AND f.to_day
                 AND (f.customer IS NULL OR o.customer_id = f.customer)
               GROUP BY o.id, i.vat_rate
               ORDER BY o.created_at, o.number, i.vat_rate",
    },
];

/// Money columns added up per currency (the last column).
fn totals(columns: &[(&'static str, Kind)], rows: &[Vec<String>]) -> Vec<Total> {
    let mut sums: BTreeMap<(String, usize), Decimal> = BTreeMap::new();
    for row in rows {
        for (i, (_, kind)) in columns.iter().enumerate() {
            if *kind == Money {
                let currency = row.last().cloned().unwrap_or_default();
                *sums.entry((currency, i)).or_default() += row[i].parse().unwrap_or(Decimal::ZERO);
            }
        }
    }
    sums.into_iter()
        .map(|((currency, i), value)| Total {
            label: columns[i].0,
            currency,
            value,
        })
        .collect()
}

#[derive(Serialize, ToSchema)]
pub struct Available {
    id: &'static str,
    title: &'static str,
    filters: &'static [&'static str],
}

fn allowed(auth: &Auth, report: &Definition) -> bool {
    report.needs.iter().all(|p| auth.principal.can(*p))
}

/// The reports this user may run.
#[utoipa::path(get, path = "/admin/v1/reports", responses((status = 200, body = [Available])))]
pub async fn list_reports(auth: Auth) -> ApiResult<Json<Vec<Available>>> {
    auth.require(Permission::ReportsRead)?;
    Ok(Json(
        REPORTS
            .iter()
            .filter(|r| allowed(&auth, r))
            .map(|r| Available {
                id: r.id,
                title: r.title,
                filters: r.filters,
            })
            .collect(),
    ))
}

/// Fills the tax code where there is no VAT number to identify the customer.
async fn add_tax_codes(state: &AppState, rows: &mut [Vec<String>]) -> ApiResult<()> {
    let ids: Vec<Uuid> = rows.iter().filter_map(|r| r[4].parse().ok()).collect();
    let sealed: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT id, tax_code_enc FROM commerce.customers
          WHERE id = ANY($1) AND tax_code_enc IS NOT NULL",
    )
    .bind(&ids)
    .fetch_all(&state.pool)
    .await?;
    let mut codes = BTreeMap::new();
    for (id, value) in sealed {
        let code = state
            .cipher
            .decrypt(&value, id.as_bytes())
            .map_err(|e| ApiError::storage(std::io::Error::other(e)))?;
        codes.insert(id.to_string(), code);
    }
    for row in rows {
        row[4] = match codes.get(&row[4]) {
            Some(code) if row[3].is_empty() => code.clone(),
            _ => String::new(),
        };
    }
    Ok(())
}

#[utoipa::path(get, path = "/admin/v1/reports/{id}", params(("id" = String, Path), Params),
    responses((status = 200, body = Table, description = "Or a file for csv and pdf"),
        (status = 403), (status = 404), (status = 422)))]
pub async fn run_report(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<Params>,
) -> ApiResult<Response> {
    auth.require(Permission::ReportsRead)?;
    let report = REPORTS
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(ApiError::not_found)?;
    for permission in report.needs {
        auth.require(*permission)?;
    }
    let format = params.format.as_deref().unwrap_or("json");
    validate::one_of("format", format, &["json", "csv", "pdf"])?;
    let today = today_in_rome(&state.pool).await?;
    let filter = params.check(&auth, report.filters, today)?;

    // Only constants of this module are spliced in; every value is bound.
    let query = report
        .sql
        .replace("{LINES}", LINES)
        .replace("{SOLD}", SOLD)
        .replace("{SALE_TYPE}", SALE_TYPE);
    let query = format!(
        "WITH f AS (SELECT $1::date AS from_day, $2::date AS to_day, $3::uuid AS product,
                           $4::uuid AS customer, $5::text AS sale_type)
         {query} LIMIT {}",
        MAX_ROWS + 1
    );
    let found: Vec<PgRow> = sqlx::query(AssertSqlSafe(query))
        .bind(filter.from)
        .bind(filter.to)
        .bind(filter.product_id)
        .bind(filter.customer_id)
        .bind(&filter.sale_type)
        .fetch_all(&state.pool)
        .await?;
    if found.len() > MAX_ROWS {
        return Err(ApiError::invalid(format!(
            "more than {MAX_ROWS} rows: narrow the filters"
        )));
    }
    let mut rows = found
        .iter()
        .map(|row| {
            (0..report.columns.len())
                .map(|i| {
                    row.try_get::<Option<String>, _>(i)
                        .map(Option::unwrap_or_default)
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    if report.id == "accountant" {
        add_tax_codes(&state, &mut rows).await?;
    }
    let table = Table {
        title: report.title,
        columns: report
            .columns
            .iter()
            .map(|&(label, kind)| Column { label, kind })
            .collect(),
        totals: totals(report.columns, &rows),
        rows,
    };
    if format == "json" {
        return Ok(Json(table).into_response());
    }

    let period = report
        .filters
        .contains(&"period")
        .then_some((filter.from, filter.to));
    let (data, content_type) = if format == "csv" {
        (export::csv(&table), "text/csv")
    } else {
        (export::pdf(&table, period), "application/pdf")
    };
    let mut conn = state.pool.acquire().await?;
    auth.audit(
        &mut conn,
        "report.export",
        "report",
        report.id,
        None,
        Some(json!({
            "format": format, "rows": table.rows.len(), "from": filter.from, "to": filter.to,
            "product_id": filter.product_id, "customer_id": filter.customer_id,
        })),
    )
    .await?;
    let day = match period {
        Some((from, to)) => format!("{from}_{to}"),
        None => filter.to.to_string(),
    };
    Ok(Json(files::Content {
        file_name: format!("{}_{day}.{format}", report.id),
        content_type: content_type.into(),
        data_base64: STANDARD.encode(data),
    })
    .into_response())
}
