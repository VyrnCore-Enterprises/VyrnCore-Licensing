//! Phase 5 acceptance tests: customers are isolated on the public API, and forged or
//! repeated webhooks are refused. The payment provider is a local stand-in.
use super::commerce::{Shop, shop_on};
use super::*;
use axum::{Form, Json, http::HeaderMap, routing::post};
use commerce_api::modules::integrations::{outbound, signature};
use std::{collections::HashMap, sync::Mutex};

const SECRET: &str = "whsec_test";

type Seen = Arc<Mutex<Vec<(HashMap<String, String>, HeaderMap)>>>;
type Hooks = Arc<Mutex<Vec<(String, String)>>>;

/// Answers as the provider would, and records what it was asked. The same
/// idempotency key returns the same session.
async fn provider() -> (String, Seen) {
    let seen: Seen = Seen::default();
    let record = seen.clone();
    let app = Router::new().route(
        "/v1/checkout/sessions",
        post(
            move |headers: HeaderMap, Form(form): Form<HashMap<String, String>>| async move {
                let mut seen = record.lock().unwrap();
                seen.push((form, headers));
                let n = seen.len();
                Json(json!({
                    "id": format!("cs_test_{n}"), "url": format!("https://pay.example/{n}"),
                    "expires_at": unix_now() + 3600,
                }))
            },
        ),
    );
    (serve(app).await, seen)
}

/// The website's receiving end.
async fn website() -> (String, Hooks) {
    let hooks: Hooks = Hooks::default();
    let record = hooks.clone();
    let app = Router::new().route(
        "/hooks",
        post(move |headers: HeaderMap, body: String| async move {
            let signature = headers["commerce-signature"].to_str().unwrap().to_owned();
            record.lock().unwrap().push((signature, body));
            StatusCode::NO_CONTENT
        }),
    );
    (format!("{}/hooks", serve(app).await), hooks)
}

struct Site {
    shop: Shop,
    seen: Seen,
}

async fn site() -> Site {
    let (api_base, seen) = provider().await;
    let app = start_with(
        false,
        10_000,
        &[
            ("PUBLIC_OIDC_AUDIENCE", "commerce-public".into()),
            ("STRIPE_SECRET_KEY", "sk_test_local".into()),
            ("STRIPE_WEBHOOK_SECRET", SECRET.into()),
            ("STRIPE_API_BASE", api_base),
            ("PUBLIC_SITE_URL", "https://www.example.test".into()),
        ],
    )
    .await;
    let shop = shop_on(app).await;
    sqlx::query("UPDATE commerce.products SET website_visible = true")
        .execute(&shop.app.owner)
        .await
        .unwrap();
    Site { shop, seen }
}

impl Site {
    fn customer_token(&self, subject: &str) -> String {
        let now = unix_now();
        self.shop.app.idp.sign(&json!({
            "iss": self.shop.app.idp.issuer, "aud": "commerce-public", "sub": subject,
            "iat": now, "exp": now + 600,
        }))
    }

    async fn public(
        &self,
        who: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        self.shop
            .app
            .call(
                method,
                &format!("/public/v1{path}"),
                Some(&self.customer_token(who)),
                body,
            )
            .await
    }

    async fn register(&self, who: &str) {
        let body = json!({ "kind": "person", "name": who, "email": format!("{who}@example.test") });
        let (status, body) = self.public(who, Method::POST, "/me", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }

    async fn checkout(&self, who: &str, key: &str, method: &str) -> (StatusCode, Value) {
        let app = &self.shop.app;
        let response = app
            .http
            .post(format!("{}/public/v1/checkout", app.base))
            .bearer_auth(self.customer_token(who))
            .header("idempotency-key", key)
            .json(&json!({ "currency": "EUR", "payment_method": method,
                           "items": [{ "plan_id": self.shop.plan, "quantity": 1 }] }))
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn notify(&self, secret: &str, at: i64, event: &Value) -> StatusCode {
        let body = event.to_string();
        self.shop
            .app
            .http
            .post(format!("{}/webhooks/v1/stripe", self.shop.app.base))
            .header(
                "stripe-signature",
                signature::sign(secret, at, body.as_bytes()),
            )
            .body(body)
            .send()
            .await
            .unwrap()
            .status()
    }
}

fn paid(event: &str, session: &str, cents: i64) -> Value {
    json!({ "id": event, "type": "checkout.session.completed", "data": { "object": {
        "id": session, "payment_status": "paid", "amount_total": cents, "currency": "eur" } } })
}

fn now() -> i64 {
    unix_now() as i64
}

#[tokio::test]
async fn forged_stale_altered_and_repeated_webhooks_do_nothing_twice() {
    let site = site().await;
    let app = &site.shop.app;
    site.register("anna").await;
    let (status, order) = site.checkout("anna", "cart-anna-01", "card").await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["payment_url"], "https://pay.example/1");

    // The provider was asked for exactly what is due, with our own reference.
    let (form, headers) = site.seen.lock().unwrap()[0].clone();
    assert_eq!(form["line_items[0][price_data][unit_amount]"], "2439");
    assert_eq!(form["client_reference_id"], order["id"].as_str().unwrap());
    assert_eq!(headers["authorization"], "Bearer sk_test_local");
    // Retrying neither duplicates the order nor opens a second payment.
    assert_eq!(site.checkout("anna", "cart-anna-01", "card").await.1, order);
    assert_eq!(site.seen.lock().unwrap().len(), 1);

    let licences = "SELECT count(*) FROM commerce.licenses";
    let genuine = paid("evt_1", "cs_test_1", 2439);
    assert_eq!(
        site.notify("whsec_wrong", now(), &genuine).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        site.notify(SECRET, now() - 3600, &genuine).await,
        StatusCode::BAD_REQUEST
    );
    let cheaper = paid("evt_1", "cs_test_1", 1);
    assert_eq!(
        site.notify(SECRET, now(), &cheaper).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let unknown = paid("evt_2", "cs_nobody", 2439);
    assert_eq!(
        site.notify(SECRET, now(), &unknown).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(app.count(licences).await, 0);

    for _ in 0..2 {
        assert_eq!(site.notify(SECRET, now(), &genuine).await, StatusCode::OK);
    }
    assert_eq!(app.count(licences).await, 1);
    assert_eq!(
        app.count("SELECT count(*) FROM commerce.webhook_events")
            .await,
        1
    );
    let (status, orders) = site.public("anna", Method::GET, "/orders", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&orders[0]["status"], &orders[0]["paid"]),
        (&json!("confirmed"), &json!(true))
    );
}

#[tokio::test]
async fn a_customer_cannot_see_or_touch_another_customers_data() {
    let site = site().await;
    let app = &site.shop.app;
    site.register("anna").await;
    site.register("bruno").await;
    let (_, order) = site.checkout("anna", "cart-anna-01", "card").await;
    assert_eq!(
        site.notify(SECRET, now(), &paid("evt_1", "cs_test_1", 2439))
            .await,
        StatusCode::OK
    );
    let order = order["id"].as_str().unwrap();
    let (_, licences) = site.public("anna", Method::GET, "/licenses", None).await;
    let licence = licences[0]["id"].as_str().unwrap().to_owned();
    let (status, key) = site
        .public(
            "anna",
            Method::POST,
            &format!("/licenses/{licence}/key"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{key}");

    for path in ["/orders", "/licenses", "/entitlements", "/subscriptions"] {
        let (status, rows) = site.public("bruno", Method::GET, path, None).await;
        assert_eq!((status, rows), (StatusCode::OK, json!([])), "{path}");
    }
    for path in [
        format!("/licenses/{licence}/key"),
        format!("/orders/{order}/pay"),
        format!("/subscriptions/{}/cancel", uuid::Uuid::new_v4()),
    ] {
        let status = site.public("bruno", Method::POST, &path, None).await.0;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }

    // Neither kind of token opens the other API, and an unknown account owns nothing.
    let staff = app.token(ROOT);
    let (status, _) = app
        .call(Method::GET, "/public/v1/orders", Some(&staff), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let customer = site.customer_token("anna");
    let (status, _) = app
        .call(Method::GET, "/admin/v1/me", Some(&customer), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.call(Method::GET, "/public/v1/orders", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (status, body) = site.public("carla", Method::GET, "/orders", None).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("customer_not_registered"))
    );
}

#[tokio::test]
async fn hidden_products_cannot_be_bought_and_late_money_is_recorded() {
    let site = site().await;
    let app = &site.shop.app;
    site.register("anna").await;
    let (status, products) = app
        .call(Method::GET, "/public/v1/products", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(products[0]["plans"][0]["prices"][0]["amount"], "19.9900");

    let (_, order) = site.checkout("anna", "cart-anna-01", "card").await;
    let order = order["id"].as_str().unwrap().to_owned();
    let (status, _) = app
        .send(
            ROOT,
            Method::PUT,
            &format!("/admin/v1/orders/{order}/status"),
            json!({ "status": "cancelled" }),
        )
        .await;
    assert!(status.is_success());
    // The customer paid on the open page anyway: keep the money on record, give nothing.
    assert_eq!(
        site.notify(SECRET, now(), &paid("evt_1", "cs_test_1", 2439))
            .await,
        StatusCode::OK
    );
    assert_eq!(
        app.count("SELECT count(*) FROM commerce.payments WHERE status = 'succeeded'")
            .await,
        1
    );
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 0);

    sqlx::query("UPDATE commerce.products SET website_visible = false")
        .execute(&app.owner)
        .await
        .unwrap();
    assert_eq!(
        app.call(Method::GET, "/public/v1/products", None, None)
            .await
            .1,
        json!([])
    );
    assert_eq!(
        site.checkout("anna", "cart-anna-02", "card").await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn events_reach_the_website_signed_and_only_with_identifiers() {
    let site = site().await;
    let app = &site.shop.app;
    let (url, hooks) = website().await;
    let (status, endpoint) = app
        .send(
            ROOT,
            Method::POST,
            "/admin/v1/webhook-endpoints",
            json!({ "url": url }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{endpoint}");
    let secret = endpoint["secret"].as_str().unwrap();

    site.register("anna").await;
    site.checkout("anna", "cart-anna-01", "card").await;
    site.notify(SECRET, now(), &paid("evt_1", "cs_test_1", 2439))
        .await;
    let cipher = FieldCipher::new(&[0x11; 32]);
    assert!(
        outbound::deliver_due(&app.pool, &cipher, true)
            .await
            .unwrap()
            > 0
    );
    assert_eq!(
        outbound::deliver_due(&app.pool, &cipher, true)
            .await
            .unwrap(),
        0
    );

    let hooks = hooks.lock().unwrap().clone();
    let types: Vec<String> = hooks
        .iter()
        .map(|(header, body)| {
            assert!(signature::verify(secret, header, body.as_bytes(), now()));
            assert!(!body.contains("anna"), "{body}");
            serde_json::from_str::<Value>(body).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    for expected in ["order.paid", "license.issued"] {
        assert!(types.iter().any(|t| t == expected), "{types:?}");
    }
}

#[tokio::test]
async fn a_delayed_payment_is_not_asked_twice() {
    let site = site().await;
    let app = &site.shop.app;
    site.register("anna").await;
    let (_, order) = site.checkout("anna", "cart-anna-01", "card").await;
    let id = order["id"].as_str().unwrap().to_owned();

    // A delayed method: the page is completed, the money arrives days later.
    let mut waiting = paid("evt_1", "cs_test_1", 2439);
    waiting["data"]["object"]["payment_status"] = json!("unpaid");
    assert_eq!(site.notify(SECRET, now(), &waiting).await, StatusCode::OK);
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 0);
    // Even once the page would have expired, no second payment is opened.
    sqlx::query(
        "UPDATE commerce.checkout_sessions SET expires_at = now() - interval '1 hour'
          WHERE expires_at <> 'infinity'",
    )
    .execute(&app.owner)
    .await
    .unwrap();
    let pay = format!("/orders/{id}/pay");
    let (status, body) = site.public("anna", Method::POST, &pay, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "payment_processing");
    let (status, again) = site.checkout("anna", "cart-anna-01", "card").await;
    assert!(status.is_success(), "{again}");
    assert_eq!(again["payment_url"], Value::Null);
    assert_eq!(site.seen.lock().unwrap().len(), 1);

    // The money does not arrive: the customer can try again.
    let mut failed = waiting.clone();
    failed["id"] = json!("evt_2");
    failed["type"] = json!("checkout.session.async_payment_failed");
    assert_eq!(site.notify(SECRET, now(), &failed).await, StatusCode::OK);
    let (status, body) = site.public("anna", Method::POST, &pay, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["payment_url"], "https://pay.example/2");

    let mut arrived = waiting.clone();
    arrived["id"] = json!("evt_3");
    arrived["type"] = json!("checkout.session.async_payment_succeeded");
    arrived["data"]["object"]["id"] = json!("cs_test_2");
    assert_eq!(site.notify(SECRET, now(), &arrived).await, StatusCode::OK);
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 1);
}
