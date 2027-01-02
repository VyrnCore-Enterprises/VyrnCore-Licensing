//! Phase 2 acceptance tests: catalogue, prices, customers, orders, dashboard.
use super::*;

pub(super) struct Shop {
    pub(super) app: TestApp,
    pub(super) customer: String,
    pub(super) product: String,
    pub(super) plan: String,
}

impl TestApp {
    pub(super) async fn send(
        &self,
        who: &str,
        method: Method,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        self.call(method, path, Some(&self.token(who)), Some(body))
            .await
    }

    pub(super) async fn created(&self, path: &str, body: Value) -> String {
        let (status, body) = self.send(ROOT, Method::POST, path, body).await;
        assert_eq!(status, StatusCode::CREATED, "{path}: {body}");
        body["id"].as_str().unwrap().to_owned()
    }

    pub(super) async fn order(&self, who: &str, key: &str, body: &Value) -> (StatusCode, Value) {
        let response = self
            .http
            .post(format!("{}/admin/v1/orders", self.base))
            .bearer_auth(self.token(who))
            .header("idempotency-key", key)
            .json(body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    pub(super) async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}

fn product(sku: &str, kind: &str) -> Value {
    json!({
        "sku": sku, "name": format!("Prodotto {sku}"), "product_type": kind, "status": "active",
        "available": true, "website_visible": false, "category_id": null, "vat_rate": null,
    })
}

/// One active product with a one-time plan at 19.99 EUR, and one customer.
pub(super) async fn shop() -> Shop {
    shop_on(start(false, 10_000).await).await
}

pub(super) async fn shop_on(app: TestApp) -> Shop {
    let customer = app
        .created(
            "/admin/v1/customers",
            json!({
                "kind": "company", "name": "Cliente S.r.l.", "status": "active",
                "vat_number": "IT00000000000", "tax_code": "rssmra80a01h501u",
            }),
        )
        .await;
    let product = app
        .created("/admin/v1/products", product("APP-1", "software"))
        .await;
    let plan = app
        .created(
            "/admin/v1/plans",
            json!({
                "product_id": product, "name": "Standard", "billing": "one_time",
                "interval_count": 1, "trial_days": 0, "customer_id": null,
            }),
        )
        .await;
    let (status, _) = app
        .send(
            ROOT,
            Method::POST,
            &format!("/admin/v1/plans/{plan}/prices"),
            json!({ "currency": "EUR", "amount": "19.99" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    Shop {
        app,
        customer,
        product,
        plan,
    }
}

impl Shop {
    pub(super) fn cart(&self, quantity: i32) -> Value {
        json!({
            "customer_id": self.customer, "currency": "EUR", "payment_method": "bank_transfer",
            "items": [{ "plan_id": self.plan, "quantity": quantity }],
        })
    }

    pub(super) async fn coupon(&self, code: &str, max: Option<i32>) {
        let discount = self
            .app
            .created(
                "/admin/v1/discounts",
                json!({ "name": code, "kind": "percent", "value": "10" }),
            )
            .await;
        self.app
            .created(
                "/admin/v1/coupons",
                json!({ "code": code, "discount_id": discount, "max_redemptions": max }),
            )
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_idempotency_key_creates_one_order_even_concurrently() {
    let shop = shop().await;
    let cart = shop.cart(2);
    let send = || shop.app.order(ROOT, "checkout-0001", &cart);
    let (a, b, c, d) = tokio::join!(send(), send(), send(), send());
    for (status, body) in [&a, &b, &c, &d] {
        assert_eq!(*status, StatusCode::CREATED, "{body}");
        assert_eq!(body["id"], a.1["id"]);
    }
    assert_eq!(
        shop.app.count("SELECT count(*) FROM commerce.orders").await,
        1
    );
    assert_eq!(
        shop.app
            .count("SELECT count(*) FROM commerce.order_items")
            .await,
        1
    );

    let (status, body) = shop.app.order(ROOT, "checkout-0001", &shop.cart(3)).await;
    assert_eq!(
        (status, &body["code"]),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!("idempotency_key_reused")
        )
    );

    // A rejected order does not consume its key.
    let (status, _) = shop.app.order(ROOT, "checkout-0002", &shop.cart(0)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = shop.app.order(ROOT, "checkout-0002", &shop.cart(1)).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = shop
        .app
        .send(ROOT, Method::POST, "/admin/v1/orders", shop.cart(1))
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "the key is mandatory"
    );
    shop.app.close().await;
}

#[tokio::test]
async fn totals_are_exact_and_later_price_changes_do_not_rewrite_orders() {
    let shop = shop().await;
    shop.coupon("DIECI", None).await;
    let mut cart = shop.cart(3);
    cart["coupon_code"] = json!("dieci");

    let (status, quote) = shop
        .app
        .send(ROOT, Method::POST, "/admin/v1/orders/quote", cart.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{quote}");
    let (_, created) = shop.app.order(ROOT, "totals-0001", &cart).await;
    let path = format!("/admin/v1/orders/{}", created["id"].as_str().unwrap());

    let (status, _) = shop
        .app
        .send(
            ROOT,
            Method::POST,
            &format!("/admin/v1/plans/{}/prices", shop.plan),
            json!({ "currency": "EUR", "amount": "25" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, order) = shop.app.get(ROOT, &path).await;
    // 3 x 19.99 = 59.97; -10% = 6.00; VAT 22% of 53.97 = 11.87; total 65.84.
    for (field, expected) in [
        ("subtotal", "59.9700"),
        ("discount_total", "6.0000"),
        ("tax_total", "11.8700"),
        ("total", "65.8400"),
    ] {
        assert_eq!(order[field], json!(expected), "{field}");
    }
    assert_eq!(order["billing_name"], json!("Cliente S.r.l."));

    let (_, history) = shop
        .app
        .get(ROOT, &format!("/admin/v1/plans/{}/prices", shop.plan))
        .await;
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert!(
        history[1]["valid_to"].is_string(),
        "old price is closed, not overwritten"
    );
    shop.app.close().await;
}

#[tokio::test]
async fn prices_and_amounts_need_pricing_permission() {
    let shop = shop().await;
    shop.app.user("seller", &["sales_manager"]).await;

    let path = format!("/admin/v1/plans/{}/prices", shop.plan);
    let price = json!({ "currency": "EUR", "amount": "0.01" });
    let (status, _) = shop.app.send("seller", Method::POST, &path, price).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let mut cart = shop.cart(1);
    cart["items"][0]["unit_price"] = json!("0.01");
    let (status, _) = shop.app.order("seller", "override-001", &cart).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = shop.app.order(ROOT, "override-002", &cart).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = shop
        .app
        .order("seller", "list-price-1", &shop.cart(1))
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "selling at list price is allowed"
    );

    // Even the application's database role cannot rewrite recorded amounts.
    for sql in [
        "UPDATE commerce.orders SET total = 0",
        "UPDATE commerce.order_items SET unit_price = 0",
        "UPDATE commerce.product_prices SET amount = 0",
        "DELETE FROM commerce.orders",
    ] {
        assert!(
            sqlx::query(sql).execute(&shop.app.pool).await.is_err(),
            "{sql}"
        );
    }
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn coupon_limit_holds_concurrently_and_cancelling_releases_it() {
    let shop = shop().await;
    shop.coupon("UNO", Some(1)).await;
    let mut cart = shop.cart(1);
    cart["coupon_code"] = json!("UNO");

    let (a, b) = tokio::join!(
        shop.app.order(ROOT, "coupon-000a", &cart),
        shop.app.order(ROOT, "coupon-000b", &cart)
    );
    let winners: Vec<_> = [a, b]
        .into_iter()
        .filter(|r| r.0 == StatusCode::CREATED)
        .collect();
    assert_eq!(winners.len(), 1);

    let path = format!(
        "/admin/v1/orders/{}/status",
        winners[0].1["id"].as_str().unwrap()
    );
    let (status, _) = shop
        .app
        .send(ROOT, Method::PUT, &path, json!({ "status": "cancelled" }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = shop
        .app
        .send(ROOT, Method::PUT, &path, json!({ "status": "confirmed" }))
        .await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("invalid_transition"))
    );
    let (status, _) = shop.app.order(ROOT, "coupon-000c", &cart).await;
    assert_eq!(status, StatusCode::CREATED);
    shop.app.close().await;
}

#[tokio::test]
async fn only_sellable_plans_can_be_ordered() {
    let shop = shop().await;
    let other = shop
        .app
        .created(
            "/admin/v1/customers",
            json!({ "kind": "person", "name": "Altro", "status": "active" }),
        )
        .await;
    let custom = shop
        .app
        .created(
            "/admin/v1/plans",
            json!({
                "product_id": shop.product, "name": "Su misura", "billing": "month",
                "interval_count": 3, "trial_days": 14, "customer_id": other,
            }),
        )
        .await;
    let path = format!("/admin/v1/plans/{custom}/prices");
    shop.app
        .send(
            ROOT,
            Method::POST,
            &path,
            json!({ "currency": "EUR", "amount": "5" }),
        )
        .await;

    let mut cart = shop.cart(1);
    cart["items"][0]["plan_id"] = json!(custom);
    let (status, _) = shop.app.order(ROOT, "custom-0001", &cart).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "another customer's plan"
    );

    let mut cart = shop.cart(1);
    cart["currency"] = json!("USD");
    let (status, _) = shop.app.order(ROOT, "custom-0002", &cart).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "no price in this currency"
    );

    let mut draft = product("APP-1", "software");
    draft["status"] = json!("draft");
    draft["version"] = json!(1);
    let path = format!("/admin/v1/products/{}", shop.product);
    let (status, _) = shop.app.send(ROOT, Method::PUT, &path, draft.clone()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = shop.app.order(ROOT, "custom-0003", &shop.cart(1)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "draft product");
    let (status, body) = shop.app.send(ROOT, Method::PUT, &path, draft).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("stale_version"))
    );
    shop.app.close().await;
}

#[tokio::test]
async fn personal_data_is_encrypted_kept_out_of_audit_and_erasable() {
    let shop = shop().await;
    let path = format!("/admin/v1/customers/{}", shop.customer);
    let (_, customer) = shop.app.get(ROOT, &path).await;
    assert_eq!(customer["tax_code"], json!("RSSMRA80A01H501U"));
    let stored: Vec<u8> = sqlx::query_scalar("SELECT tax_code_enc FROM commerce.customers")
        .fetch_one(&shop.app.pool)
        .await
        .unwrap();
    assert!(!stored.windows(6).any(|w| w == b"RSSMRA"));

    let (_, created) = shop.app.order(ROOT, "gdpr-000001", &shop.cart(1)).await;
    let (status, _) = shop
        .app
        .send(ROOT, Method::POST, &format!("{path}/anonymise"), json!({}))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, customer) = shop.app.get(ROOT, &path).await;
    assert_eq!(
        (&customer["tax_code"], &customer["status"]),
        (&json!(""), &json!("anonymised"))
    );
    // The accounting record survives.
    let (_, order) = shop
        .app
        .get(
            ROOT,
            &format!("/admin/v1/orders/{}", created["id"].as_str().unwrap()),
        )
        .await;
    assert_eq!(order["billing_name"], json!("Cliente S.r.l."));

    let leaked = shop
        .app
        .count(
            "SELECT count(*) FROM commerce.audit_logs WHERE entity_type = 'customer'
               AND concat(before_data::text, after_data::text) ~* 'rssmra|Cliente S'",
        )
        .await;
    assert_eq!(leaked, 0);
    shop.app.close().await;
}

#[tokio::test]
async fn attachments_are_checked_by_content_and_round_trip() {
    let shop = shop().await;
    let path = format!("/admin/v1/products/{}/assets", shop.product);
    let upload = |data: &str, kind: &str| json!({ "file_name": "../../x.pdf", "content_type": kind, "data_base64": data });

    // "<script>" declared as a PDF.
    let (status, _) = shop
        .app
        .send(
            ROOT,
            Method::POST,
            &path,
            upload("PHNjcmlwdD4=", "application/pdf"),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // "%PDF-1.7"
    let asset = shop
        .app
        .created(&path, upload("JVBERi0xLjc=", "application/pdf"))
        .await;
    let (status, content) = shop
        .app
        .get(ROOT, &format!("/admin/v1/assets/{asset}"))
        .await;
    assert_eq!(
        (status, &content["data_base64"]),
        (StatusCode::OK, &json!("JVBERi0xLjc="))
    );

    // Larger than the ordinary 64 KiB limit is fine on this route only.
    let big = format!("JVBERi0x{}", "A".repeat(200_000));
    let (status, body) = shop
        .app
        .send(ROOT, Method::POST, &path, upload(&big, "application/pdf"))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    shop.app.close().await;
}

#[tokio::test]
async fn dashboard_counts_confirmed_sales_only() {
    let shop = shop().await;
    let (_, first) = shop.app.order(ROOT, "dash-000001", &shop.cart(1)).await;
    shop.app.order(ROOT, "dash-000002", &shop.cart(5)).await;
    let path = format!("/admin/v1/orders/{}/status", first["id"].as_str().unwrap());
    shop.app
        .send(ROOT, Method::PUT, &path, json!({ "status": "confirmed" }))
        .await;

    let (status, dash) = shop.app.get(ROOT, "/admin/v1/dashboard").await;
    assert_eq!(status, StatusCode::OK, "{dash}");
    assert_eq!(dash["sales"][0]["all_time"], json!("24.3900"));
    assert_eq!(dash["sales"][0]["this_month"], json!("24.3900"));
    assert_eq!(dash["pending_orders"], json!(1));
    assert_eq!(dash["new_customers_this_month"], json!(1));
    assert_eq!(dash["top_products"][0]["quantity"], json!(1));
    assert_eq!(dash["recent_orders"].as_array().unwrap().len(), 2);

    let (status, orders) = shop
        .app
        .get(
            ROOT,
            &format!("/admin/v1/orders?customer_id={}", shop.customer),
        )
        .await;
    assert_eq!(
        (status, orders.as_array().unwrap().len()),
        (StatusCode::OK, 2)
    );
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_are_read_in_pages_and_searched() {
    let shop = shop().await;
    for key in ["page-000001", "page-000002", "page-000003"] {
        shop.app.order(ROOT, key, &shop.cart(1)).await;
    }
    let numbers = async |query: &str| {
        let (status, rows) = shop
            .app
            .get(ROOT, &format!("/admin/v1/orders?{query}"))
            .await;
        assert_eq!(status, StatusCode::OK, "{rows}");
        let rows = rows.as_array().unwrap();
        rows.iter()
            .map(|row| row["number"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    let all = numbers("").await;
    assert_eq!(all.len(), 3);
    let mut paged = numbers("limit=2").await;
    paged.extend(numbers("limit=2&offset=2").await);
    assert_eq!(paged, all);
    assert_eq!(
        numbers(&format!("q={}", all[1].to_lowercase())).await,
        [all[1].clone()]
    );
    assert_eq!(numbers("q=cliente").await, all);
    assert!(numbers("q=nessuno").await.is_empty());

    for list in [
        "customers",
        "products",
        "payments",
        "subscriptions",
        "licenses",
        "entitlements",
        "contracts",
    ] {
        let path = format!("/admin/v1/{list}?q=x&limit=1&offset=1");
        let (status, rows) = shop.app.get(ROOT, &path).await;
        assert_eq!(status, StatusCode::OK, "{list}: {rows}");
    }
    shop.app.close().await;
}

#[tokio::test]
async fn a_bundle_keeps_its_type_while_it_has_contents() {
    let shop = shop().await;
    let app = &shop.app;
    let bundle = app
        .created("/admin/v1/products", product("BUNDLE-1", "bundle"))
        .await;
    let items = format!("/admin/v1/products/{bundle}/bundle-items");
    let (status, body) = app
        .send(
            ROOT,
            Method::PUT,
            &items,
            json!([{ "product_id": shop.product, "quantity": 1 }]),
        )
        .await;
    assert!(status.is_success(), "{body}");
    // Left behind, the contents would still be granted by what is no longer a bundle.
    let mut change = product("BUNDLE-1", "software");
    change["version"] = json!(1);
    let path = format!("/admin/v1/products/{bundle}");
    let (status, body) = app.send(ROOT, Method::PUT, &path, change.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "bundle_contents");
    // Nor can a part become a bundle: bundles never contain bundles.
    let mut part = product("APP-1", "bundle");
    part["version"] = json!(1);
    let (status, body) = app
        .send(
            ROOT,
            Method::PUT,
            &format!("/admin/v1/products/{}", shop.product),
            part,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    app.send(ROOT, Method::PUT, &items, json!([])).await;
    let (status, body) = app.send(ROOT, Method::PUT, &path, change).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}
