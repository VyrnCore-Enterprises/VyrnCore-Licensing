//! Phase 4 acceptance tests: MRR, ARR and churn, filtered reports, CSV and PDF.
use super::commerce::shop;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

impl TestApp {
    async fn fetch(&self, path: &str) -> Value {
        let (status, body) = self.get(ROOT, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }

    async fn file(&self, path: &str) -> (String, Vec<u8>) {
        let body = self.fetch(path).await;
        let data = STANDARD
            .decode(body["data_base64"].as_str().unwrap())
            .unwrap();
        (body["file_name"].as_str().unwrap().to_owned(), data)
    }

    /// A monthly subscription whose single paid period is placed in the past.
    #[allow(clippy::too_many_arguments)]
    async fn history(
        &self,
        customer: &str,
        product: &str,
        plan: &str,
        status: &str,
        monthly: &str,
        from: &str,
        to: &str,
    ) {
        sqlx::query(
            "WITH s AS (
                 INSERT INTO commerce.subscriptions
                     (customer_id, product_id, plan_id, currency, quantity, unit_price, payment_method,
                      status,
                      anchor, periods_paid, current_period_start, current_period_end)
                 VALUES ($1::uuid, $2::uuid, $3::uuid, 'EUR', 1, $5::numeric, 'bank_transfer', $4, $6::timestamptz, 1,
                         $6::timestamptz, $7::timestamptz)
                 RETURNING id)
             INSERT INTO commerce.subscription_periods
                 (subscription_id, starts_at, ends_at, currency, monthly_amount)
             SELECT id, $6::timestamptz, $7::timestamptz, 'EUR', $5::numeric FROM s",
        )
        .bind(customer)
        .bind(product)
        .bind(plan)
        .bind(status)
        .bind(monthly)
        .bind(from)
        .bind(to)
        .execute(&self.owner)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn mrr_arr_and_churn_follow_the_paid_periods() {
    let shop = shop().await;
    let app = &shop.app;
    let product: String = sqlx::query_scalar(
        "SELECT product_id::text FROM commerce.pricing_plans WHERE id = $1::uuid",
    )
    .bind(&shop.plan)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let mut customers = vec![shop.customer.clone()];
    for name in ["Due", "Tre", "Quattro", "Cinque"] {
        customers.push(
            app.created(
                "/admin/v1/customers",
                json!({ "kind": "company", "name": name, "status": "active" }),
            )
            .await,
        );
    }
    // Measured over 2025: kept, churned, new, past due, upgraded.
    let plan = &shop.plan;
    app.history(
        &customers[0],
        &product,
        plan,
        "active",
        "10",
        "2024-12-01",
        "2026-02-01",
    )
    .await;
    app.history(
        &customers[1],
        &product,
        plan,
        "cancelled",
        "20",
        "2024-12-01",
        "2025-06-01",
    )
    .await;
    app.history(
        &customers[2],
        &product,
        plan,
        "active",
        "30",
        "2025-03-01",
        "2026-02-01",
    )
    .await;
    app.history(
        &customers[3],
        &product,
        plan,
        "past_due",
        "5",
        "2024-12-01",
        "2025-12-01",
    )
    .await;
    app.history(
        &customers[4],
        &product,
        plan,
        "active",
        "8",
        "2024-12-01",
        "2025-07-01",
    )
    .await;
    sqlx::query(
        "INSERT INTO commerce.subscription_periods (subscription_id, starts_at, ends_at, currency, monthly_amount)
         SELECT id, '2025-07-01', '2026-02-01', 'EUR', 12 FROM commerce.subscriptions WHERE customer_id = $1::uuid",
    )
    .bind(&customers[4])
    .execute(&app.owner)
    .await
    .unwrap();

    let metrics = app
        .fetch("/admin/v1/reports/metrics?from=2025-01-01&to=2025-12-31")
        .await;
    let eur = &metrics["currencies"][0];
    for (field, expected) in [
        ("start_mrr", "43.00"),
        ("new_mrr", "30.00"),
        ("expansion_mrr", "4.00"),
        ("contraction_mrr", "0.00"),
        ("churned_mrr", "20.00"),
        ("at_risk_mrr", "5.00"),
        ("mrr", "52.00"),
        ("arr", "624.00"),
        ("churn_rate", "25.00"),
    ] {
        assert_eq!(eur[field], expected, "{field}: {eur}");
    }
    assert_eq!(
        (eur["active_start"].as_i64(), eur["churned"].as_i64()),
        (Some(4), Some(1))
    );
    assert_eq!(
        metrics["trend"][0],
        json!({ "month": "2025-01", "currency": "EUR", "total": "43.00" })
    );

    let filtered = app
        .fetch(&format!(
            "/admin/v1/reports/metrics?from=2025-01-01&to=2025-12-31&customer_id={}",
            customers[2]
        ))
        .await;
    assert_eq!(filtered["currencies"][0]["mrr"], "30.00");
    assert_eq!(filtered["currencies"][0]["churn_rate"], Value::Null);
}

#[tokio::test]
async fn reports_filter_export_and_check_permissions() {
    let shop = shop().await;
    let app = &shop.app;
    sqlx::query("UPDATE commerce.customers SET name = '=cmd|calc' WHERE id = $1::uuid")
        .bind(&shop.customer)
        .execute(&app.owner)
        .await
        .unwrap();
    let (status, order) = app.order(ROOT, "report-order-01", &shop.cart(2)).await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let order = order["id"].as_str().unwrap();
    {
        let (status, body) = app
            .send(
                ROOT,
                Method::PUT,
                &format!("/admin/v1/orders/{order}/status"),
                json!({ "status": "confirmed" }),
            )
            .await;
        assert!(status.is_success(), "{body}");
    }
    let total = app.fetch(&format!("/admin/v1/orders/{order}")).await["total"].clone();

    let sales = app.fetch("/admin/v1/reports/sales").await;
    assert_eq!(sales["rows"].as_array().unwrap().len(), 1);
    assert!(
        sales["totals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["label"] == "Totale" && t["value"] == total)
    );
    assert_eq!(
        app.fetch("/admin/v1/reports/sales?sale_type=renewal").await["rows"],
        json!([])
    );
    assert_eq!(
        app.fetch("/admin/v1/reports/sales?from=2001-01-01&to=2001-12-31")
            .await["rows"],
        json!([])
    );
    assert_eq!(
        app.fetch("/admin/v1/reports/products?sale_type=one_time")
            .await["rows"][0][2],
        "2"
    );

    let available = app.fetch("/admin/v1/reports").await;
    for report in available.as_array().unwrap() {
        let id = report["id"].as_str().unwrap();
        app.fetch(&format!("/admin/v1/reports/{id}")).await;
        assert!(
            app.file(&format!("/admin/v1/reports/{id}?format=pdf"))
                .await
                .1
                .starts_with(b"%PDF-")
        );
        let (name, csv) = app
            .file(&format!("/admin/v1/reports/{id}?format=csv"))
            .await;
        assert!(name.starts_with(id) && name.ends_with(".csv") && csv.starts_with(b"\xef\xbb\xbf"));
    }
    let csv = String::from_utf8(app.file("/admin/v1/reports/sales?format=csv").await.1).unwrap();
    assert!(csv.contains(";'=cmd|calc;"), "{csv}");

    for path in [
        "/admin/v1/reports/revenue?sale_type=renewal",
        "/admin/v1/reports/sales?from=2026-02-01&to=2026-01-01",
        "/admin/v1/reports/sales?format=xls",
    ] {
        assert_eq!(
            app.get(ROOT, path).await.0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{path}"
        );
    }
    assert_eq!(
        app.get(ROOT, "/admin/v1/reports/none").await.0,
        StatusCode::NOT_FOUND
    );
    let audited = app
        .count("SELECT count(*) FROM commerce.audit_logs WHERE action = 'report.export'")
        .await;
    assert_eq!(audited, 2 * available.as_array().unwrap().len() as i64 + 1);

    // Reports with payment data need payments.read, whatever reports.read says.
    app.user("seller", &["sales_manager"]).await;
    for (path, expected) in [
        ("/admin/v1/reports/sales", StatusCode::OK),
        ("/admin/v1/reports/revenue", StatusCode::FORBIDDEN),
        (
            "/admin/v1/reports/accountant?format=csv",
            StatusCode::FORBIDDEN,
        ),
    ] {
        assert_eq!(app.get("seller", path).await.0, expected, "{path}");
    }
}
