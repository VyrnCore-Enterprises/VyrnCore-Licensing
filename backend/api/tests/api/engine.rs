//! Phase 3 acceptance tests: payments, subscriptions, licences, entitlements, contracts.
use super::commerce::{Shop, shop};
use super::*;
use commerce_api::modules::payments::{
    Applied, apply_event,
    provider::{EventOutcome, ProviderEvent},
};

impl TestApp {
    async fn keyed(&self, path: &str, key: &str, body: Value) -> (StatusCode, Value) {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(self.token(ROOT))
            .header("idempotency-key", key)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn ok(&self, method: Method, path: &str, body: Value) -> Value {
        let (status, answer) = self.send(ROOT, method, path, body).await;
        assert!(status.is_success(), "{path}: {status} {answer}");
        answer
    }

    async fn read(&self, path: &str) -> Value {
        let (status, body) = self.get(ROOT, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }

    /// A licensed software calling the licensing API: no staff token.
    async fn device(&self, action: &str, key: &str, device: &str) -> (StatusCode, Value) {
        self.call(
            Method::POST,
            &format!("/licensing/v1/{action}"),
            None,
            Some(json!({ "key": key, "device_id": device })),
        )
        .await
    }

    async fn pay(&self, order: &str, amount: &str, key: &str, status: &str) -> (StatusCode, Value) {
        self.keyed(
            "/admin/v1/payments",
            key,
            json!({ "order_id": order, "amount": amount, "method": "bank_transfer", "status": status }),
        )
        .await
    }

    /// Moves a subscription's period end into the past, as if time had gone by.
    async fn elapse(&self, subscription: &str) {
        sqlx::query(
            "UPDATE commerce.subscriptions SET anchor = now() - interval '1 minute',
                 current_period_end = now() - interval '1 minute' WHERE id = $1::uuid",
        )
        .bind(subscription)
        .execute(&self.owner)
        .await
        .unwrap();
    }
}

impl Shop {
    async fn new_order(&self, plan: &str, key: &str) -> (String, String) {
        let mut cart = self.cart(1);
        cart["items"][0]["plan_id"] = json!(plan);
        let (status, body) = self.app.order(ROOT, key, &cart).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let id = body["id"].as_str().unwrap().to_owned();
        let order = self.app.read(&format!("/admin/v1/orders/{id}")).await;
        (id, order["total"].as_str().unwrap().to_owned())
    }

    async fn recurring_plan(&self, name: &str, billing: &str, trial: i32, price: &str) -> String {
        let plan = self
            .app
            .created(
                "/admin/v1/plans",
                json!({
                    "product_id": self.product, "name": name, "billing": billing,
                    "interval_count": 1, "trial_days": trial, "customer_id": null,
                }),
            )
            .await;
        self.app
            .ok(
                Method::POST,
                &format!("/admin/v1/plans/{plan}/prices"),
                json!({ "currency": "EUR", "amount": price }),
            )
            .await;
        plan
    }

    async fn granted(&self, feature: &str) -> Value {
        self.app
            .read(&format!(
                "/admin/v1/entitlements/check?customer_id={}&product_id={}&feature={feature}",
                self.customer, self.product
            ))
            .await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_activated_until_the_order_is_fully_paid() {
    let shop = shop().await;
    let app = &shop.app;
    app.created(
        "/admin/v1/features",
        json!({ "product_id": shop.product, "key": "max_users", "name": "Utenti", "limit_value": 5 }),
    )
    .await;
    let (order, total) = shop.new_order(&shop.plan, "order-paid-0001").await;
    assert_eq!(total, "24.3900");

    // Confirming by hand is not a payment.
    app.ok(
        Method::PUT,
        &format!("/admin/v1/orders/{order}/status"),
        json!({ "status": "confirmed" }),
    )
    .await;
    let (status, _) = app.pay(&order, "10", "payment-0001", "succeeded").await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, pending) = app.pay(&order, "14.39", "payment-0002", "pending").await;
    assert_eq!(status, StatusCode::CREATED, "{pending}");
    let (_, body) = app.pay(&order, "0.01", "payment-0003", "succeeded").await;
    assert_eq!(body["code"], "overpayment");
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 0);
    assert_eq!(shop.granted("access").await["granted"], false);

    let resolve = format!(
        "/admin/v1/payments/{}/status",
        pending["id"].as_str().unwrap()
    );
    app.ok(
        Method::PUT,
        &resolve,
        json!({ "status": "succeeded", "reference": "TRN-1" }),
    )
    .await;
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 1);
    assert_eq!(shop.granted("access").await["granted"], true);
    assert_eq!(shop.granted("max_users").await["limit"], 5);

    // Retries change nothing.
    let (status, _) = app.pay(&order, "10", "payment-0001", "succeeded").await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = app
        .send(ROOT, Method::PUT, &resolve, json!({ "status": "failed" }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(app.count("SELECT count(*) FROM commerce.payments").await, 2);
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 1);
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn licences_respect_the_device_limit_and_a_revocation() {
    let shop = shop().await;
    let app = &shop.app;
    let license = app
        .created(
            "/admin/v1/licenses",
            json!({ "customer_id": shop.customer, "product_id": shop.product, "max_activations": 2 }),
        )
        .await;
    let path = format!("/admin/v1/licenses/{license}");
    let generated = app
        .ok(Method::POST, &format!("{path}/key"), json!({}))
        .await;
    let key = generated["key"].as_str().unwrap();
    let stored: String = sqlx::query_scalar("SELECT key_hash || key_hint FROM commerce.licenses")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(!stored.contains(key), "only a hash is stored");

    let devices: Vec<String> = (0..8).map(|i| format!("device-{i:04}")).collect();
    let results = {
        let mut set = Vec::new();
        for device in &devices {
            set.push(app.device("activate", key, device));
        }
        let [a, b, c, d, e, f, g, h]: [_; 8] = set.try_into().ok().unwrap();
        <[_; 8]>::from(tokio::join!(a, b, c, d, e, f, g, h))
    };
    let accepted: Vec<usize> = (0..8).filter(|&i| results[i].0 == StatusCode::OK).collect();
    assert_eq!(accepted.len(), 2, "{results:?}");
    assert!(
        results
            .iter()
            .filter(|r| r.0 != StatusCode::OK)
            .all(|r| r.1["code"] == "activation_limit_reached")
    );
    let device = devices[accepted[0]].as_str();
    assert_eq!(app.device("activate", key, device).await.0, StatusCode::OK);
    assert_eq!(
        app.device("verify", &key.to_lowercase(), device).await.0,
        StatusCode::OK
    );
    let (_, body) = app.device("verify", key, "device-unknown").await;
    assert_eq!(body["code"], "not_activated");
    let (status, body) = app.device("verify", "VC-WRONG", device).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::NOT_FOUND, &json!("invalid_license"))
    );

    let status_path = format!("{path}/status");
    app.ok(Method::PUT, &status_path, json!({ "status": "suspended" }))
        .await;
    assert_eq!(
        app.device("verify", key, device).await.1["code"],
        "license_suspended"
    );
    app.ok(Method::PUT, &status_path, json!({ "status": "active" }))
        .await;
    app.ok(
        Method::PUT,
        &status_path,
        json!({ "status": "revoked", "reason": "abuso" }),
    )
    .await;
    for action in ["verify", "activate"] {
        let (status, body) = app.device(action, key, device).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::FORBIDDEN, &json!("license_revoked"))
        );
    }
    let (status, _) = app
        .send(
            ROOT,
            Method::PUT,
            &status_path,
            json!({ "status": "active" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "revocation is permanent");
    let (status, _) = app
        .send(ROOT, Method::POST, &format!("{path}/key"), json!({}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trial_becomes_paid_only_when_the_renewal_is_paid() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 7, "10").await;
    let trial = json!({
        "customer_id": shop.customer, "plan_id": monthly, "currency": "EUR",
        "quantity": 1, "auto_renew": true,
    });
    let subscription = app.created("/admin/v1/subscriptions", trial.clone()).await;
    let (_, again) = app
        .send(ROOT, Method::POST, "/admin/v1/subscriptions", trial)
        .await;
    assert_eq!(again["code"], "trial_used");
    assert_eq!(shop.granted("access").await["granted"], true);

    let run = app
        .ok(
            Method::POST,
            "/admin/v1/subscriptions/run-billing",
            json!({}),
        )
        .await;
    assert_eq!(run["renewal_orders"], 1);
    let run = app
        .ok(
            Method::POST,
            "/admin/v1/subscriptions/run-billing",
            json!({}),
        )
        .await;
    assert_eq!(run["renewal_orders"], 0, "one open renewal at a time");

    app.elapse(&subscription).await;
    assert_eq!(
        shop.granted("access").await["granted"],
        false,
        "even before the run"
    );
    let run = app
        .ok(
            Method::POST,
            "/admin/v1/subscriptions/run-billing",
            json!({}),
        )
        .await;
    assert_eq!(run["past_due"], 1);

    let path = format!("/admin/v1/subscriptions/{subscription}");

    // A renewal withdrawn while past due is issued again.
    for enabled in [false, true] {
        app.ok(
            Method::PUT,
            &format!("{path}/auto-renew"),
            json!({ "enabled": enabled }),
        )
        .await;
    }
    let run = app
        .ok(
            Method::POST,
            "/admin/v1/subscriptions/run-billing",
            json!({}),
        )
        .await;
    assert_eq!(run["renewal_orders"], 1);

    // Refunding a part payment does not end a subscription nothing was activated for.
    let open = app.read(&path).await["orders"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, part) = app.pay(&open, "2", "renewal-part-01", "succeeded").await;
    let refunds = format!(
        "/admin/v1/payments/{}/refunds",
        part["id"].as_str().unwrap()
    );
    app.keyed(
        &refunds,
        "renewal-refund-1",
        json!({ "amount": "2", "reason": "errore" }),
    )
    .await;
    assert_eq!(app.read(&path).await["status"], "past_due");

    let detail = app.read(&path).await;
    let order = detail["orders"][1]["id"].as_str().unwrap().to_owned();
    assert_eq!(order, open);
    assert_eq!(detail["orders"][1]["total"], "12.2000");
    app.pay(&order, "12.20", "renewal-0001", "succeeded").await;
    let detail = app.read(&path).await;
    assert_eq!(detail["status"], "active");
    assert_eq!(shop.granted("access").await["granted"], true);
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paid_subscription_can_change_plan_be_suspended_and_end() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 0, "10").await;
    let yearly = shop.recurring_plan("Annuale", "year", 0, "100").await;
    let (order, total) = shop.new_order(&monthly, "order-sub-00001").await;
    assert_eq!(
        app.count("SELECT count(*) FROM commerce.subscriptions")
            .await,
        0
    );
    app.pay(&order, &total, "payment-sub-001", "succeeded")
        .await;

    let list = app.read("/admin/v1/subscriptions").await;
    assert_eq!(list[0]["status"], "active");
    let path = format!(
        "/admin/v1/subscriptions/{}",
        list[0]["id"].as_str().unwrap()
    );
    let license = app.read("/admin/v1/licenses").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let generated = app
        .ok(
            Method::POST,
            &format!("/admin/v1/licenses/{license}/key"),
            json!({}),
        )
        .await;
    let key = generated["key"].as_str().unwrap();
    assert_eq!(
        app.device("activate", key, "laptop-0001").await.0,
        StatusCode::OK
    );

    app.ok(Method::POST, &format!("{path}/suspend"), json!({}))
        .await;
    assert_eq!(
        app.device("verify", key, "laptop-0001").await.1["code"],
        "license_suspended"
    );
    assert_eq!(shop.granted("access").await["granted"], false);
    app.ok(Method::POST, &format!("{path}/resume"), json!({}))
        .await;

    // The upgrade applies from the next renewal, at the yearly price.
    app.ok(
        Method::PUT,
        &format!("{path}/plan"),
        json!({ "plan_id": yearly }),
    )
    .await;
    app.elapse(list[0]["id"].as_str().unwrap()).await;
    app.ok(
        Method::POST,
        "/admin/v1/subscriptions/run-billing",
        json!({}),
    )
    .await;
    let detail = app.read(&path).await;
    let renewal = &detail["orders"][1];
    assert_eq!(renewal["total"], "122.0000");
    app.pay(
        renewal["id"].as_str().unwrap(),
        "122",
        "payment-sub-002",
        "succeeded",
    )
    .await;
    let detail = app.read(&path).await;
    assert_eq!(
        (&detail["plan_name"], &detail["status"]),
        (&json!("Annuale"), &json!("active"))
    );
    assert_eq!(
        app.device("verify", key, "laptop-0001").await.0,
        StatusCode::OK
    );

    app.ok(
        Method::POST,
        &format!("{path}/cancel"),
        json!({ "at_period_end": false }),
    )
    .await;
    assert_eq!(
        app.device("verify", key, "laptop-0001").await.1["code"],
        "license_expired"
    );
    assert_eq!(shop.granted("access").await["granted"], false);
    let (status, _) = app
        .send(ROOT, Method::POST, &format!("{path}/resume"), json!({}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_refund_takes_back_what_the_order_gave() {
    let shop = shop().await;
    let app = &shop.app;
    let (order, total) = shop.new_order(&shop.plan, "order-refund-01").await;
    let (_, payment) = app.pay(&order, &total, "payment-r-0001", "succeeded").await;
    let status_path = format!("/admin/v1/orders/{order}/status");
    let (_, body) = app
        .send(
            ROOT,
            Method::PUT,
            &status_path,
            json!({ "status": "cancelled" }),
        )
        .await;
    assert_eq!(body["code"], "has_payments");

    let refunds = format!(
        "/admin/v1/payments/{}/refunds",
        payment["id"].as_str().unwrap()
    );
    let refund = |amount: &str| json!({ "amount": amount, "reason": "reso" });
    let (status, _) = app.keyed(&refunds, "refund-00001", refund("4.39")).await;
    assert_eq!(status, StatusCode::CREATED);
    app.keyed(&refunds, "refund-00001", refund("4.39")).await;
    assert_eq!(app.count("SELECT count(*) FROM commerce.refunds").await, 1);
    assert_eq!(shop.granted("access").await["granted"], true);
    let (_, body) = app.keyed(&refunds, "refund-00002", refund("20.01")).await;
    assert_eq!(body["code"], "refund_not_allowed");

    app.keyed(&refunds, "refund-00003", refund("20")).await;
    assert_eq!(shop.granted("access").await["granted"], false);
    assert_eq!(app.read("/admin/v1/licenses").await[0]["status"], "revoked");
    assert_eq!(
        app.read(&format!("/admin/v1/orders/{order}")).await["status"],
        "cancelled"
    );
    let (_, body) = app.pay(&order, "1", "payment-r-0002", "succeeded").await;
    assert_eq!(body["code"], "order_closed");

    let dashboard = app.read("/admin/v1/dashboard").await;
    assert_eq!(dashboard["collected"][0]["all_time"], "0");
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_notification_counts_once_and_only_if_it_matches() {
    let shop = shop().await;
    let app = &shop.app;
    let (order, _) = shop.new_order(&shop.plan, "order-hook-0001").await;
    app.keyed(
        "/admin/v1/payments",
        "payment-h-0001",
        json!({ "order_id": order, "amount": "24.39", "method": "card",
                "status": "pending", "reference": "ch_1" }),
    )
    .await;
    let mut event = ProviderEvent {
        event_id: "evt_1".into(),
        reference: "ch_1".into(),
        outcome: EventOutcome::Paid,
        amount: "1".parse().unwrap(),
        currency: "EUR".into(),
    };
    let apply = |event: ProviderEvent| async move {
        apply_event(&app.pool, "manual", &event).await.unwrap()
    };
    assert_eq!(apply(event.clone()).await, Applied::Rejected);
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 0);
    event.amount = "24.39".parse().unwrap();
    let (a, b) = tokio::join!(apply(event.clone()), apply(event.clone()));
    assert!(matches!(
        (a, b),
        (Applied::Done, Applied::Duplicate) | (Applied::Duplicate, Applied::Done)
    ));
    assert_eq!(apply(event.clone()).await, Applied::Duplicate);
    assert_eq!(app.count("SELECT count(*) FROM commerce.licenses").await, 1);
    shop.app.close().await;
}

#[tokio::test]
async fn contracts_keep_revisions_and_permissions_are_enforced() {
    let shop = shop().await;
    let app = &shop.app;
    let mut contract = json!({
        "customer_id": shop.customer, "title": "Assistenza", "starts_on": "2030-01-01",
        "ends_on": "2030-12-31", "value": "1200", "currency": "EUR", "status": "active",
        "auto_renew": false, "renewal_months": 12,
    });
    let id = app.created("/admin/v1/contracts", contract.clone()).await;
    let path = format!("/admin/v1/contracts/{id}");
    contract["terms"] = json!("Nuove condizioni");
    contract["version"] = json!(1);
    app.ok(Method::PUT, &path, contract.clone()).await;
    let (_, stale) = app.send(ROOT, Method::PUT, &path, contract).await;
    assert_eq!(stale["code"], "stale_version");
    app.ok(Method::POST, &format!("{path}/renew"), json!({}))
        .await;
    app.created(
        &format!("{path}/assets"),
        json!({ "file_name": "firmato.pdf", "content_type": "application/pdf",
                "data_base64": "JVBERi0xLjc=" }),
    )
    .await;
    let detail = app.read(&path).await;
    assert_eq!(detail["ends_on"], "2031-12-31");
    assert_eq!(detail["revisions"].as_array().unwrap().len(), 3);
    let file = app
        .read(&format!(
            "/admin/v1/contract-assets/{}",
            detail["attachments"][0]["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(file["data_base64"], "JVBERi0xLjc=");

    app.user("reader", &["read_only"]).await;
    app.user("sales", &["sales_manager"]).await;
    for (who, path, body) in [
        ("reader", "/admin/v1/subscriptions/run-billing", json!({})),
        (
            "reader",
            "/admin/v1/licenses",
            json!({ "customer_id": shop.customer,
            "product_id": shop.product, "max_activations": 1 }),
        ),
        (
            "sales",
            "/admin/v1/entitlements",
            json!({ "customer_id": shop.customer,
            "product_id": shop.product, "feature_key": "access" }),
        ),
    ] {
        let (status, _) = app.send(who, Method::POST, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{who} {path}");
    }
    assert_eq!(
        app.get("sales", "/admin/v1/payments").await.0,
        StatusCode::FORBIDDEN
    );

    // The database refuses what the application never needs to do.
    for sql in [
        "UPDATE commerce.payments SET amount = 0",
        "DELETE FROM commerce.payments",
        "DELETE FROM commerce.licenses",
        "UPDATE commerce.refunds SET amount = 0",
        "DELETE FROM commerce.contract_revisions",
    ] {
        assert!(sqlx::query(sql).execute(&app.pool).await.is_err(), "{sql}");
    }
    shop.app.close().await;
}

#[tokio::test]
async fn a_customer_with_a_live_subscription_cannot_be_erased() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 7, "10").await;
    app.created(
        "/admin/v1/subscriptions",
        json!({ "customer_id": shop.customer, "plan_id": monthly, "currency": "EUR",
                "quantity": 1, "auto_renew": false }),
    )
    .await;
    let (_, body) = app
        .send(
            ROOT,
            Method::POST,
            &format!("/admin/v1/customers/{}/anonymise", shop.customer),
            json!({}),
        )
        .await;
    assert_eq!(body["code"], "active_subscriptions");
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_paid_period_starts_where_the_trial_ends() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 30, "10").await;
    let subscription = app
        .created(
            "/admin/v1/subscriptions",
            json!({
                "customer_id": shop.customer, "plan_id": monthly, "currency": "EUR",
                "quantity": 1, "auto_renew": true,
            }),
        )
        .await;
    // The trial ends within the renewal lead time only if the days have gone by.
    sqlx::query(
        "UPDATE commerce.subscriptions SET anchor = anchor - interval '29 days',
             current_period_start = current_period_start - interval '29 days',
             current_period_end = current_period_end - interval '29 days' WHERE id = $1::uuid",
    )
    .bind(&subscription)
    .execute(&app.owner)
    .await
    .unwrap();
    app.ok(
        Method::POST,
        "/admin/v1/subscriptions/run-billing",
        json!({}),
    )
    .await;
    let path = format!("/admin/v1/subscriptions/{subscription}");
    let renewal = app.read(&path).await["orders"][0].clone();
    let total = renewal["total"].as_str().unwrap().to_owned();
    let (status, body) = app
        .pay(
            renewal["id"].as_str().unwrap(),
            &total,
            "trial-first-01",
            "succeeded",
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let full: bool = sqlx::query_scalar(
        "SELECT current_period_end = current_period_start + interval '1 month'
           FROM commerce.subscriptions WHERE id = $1::uuid",
    )
    .bind(&subscription)
    .fetch_one(&app.owner)
    .await
    .unwrap();
    assert!(full, "the trial must not be taken out of the paid month");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ended_subscription_takes_no_more_money() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 0, "10").await;
    let (order, total) = shop.new_order(&monthly, "ended-order-01").await;
    app.pay(&order, &total, "ended-first-01", "succeeded").await;
    let subscription = app.read("/admin/v1/subscriptions").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.elapse(&subscription).await;
    app.ok(
        Method::POST,
        "/admin/v1/subscriptions/run-billing",
        json!({}),
    )
    .await;
    let path = format!("/admin/v1/subscriptions/{subscription}");
    let renewal = app.read(&path).await["orders"][1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.pay(&renewal, "2", "ended-part-01", "succeeded").await;
    let (_, waiting) = app.pay(&renewal, "3", "ended-wait-01", "pending").await;
    app.ok(
        Method::POST,
        &format!("{path}/cancel"),
        json!({ "at_period_end": false }),
    )
    .await;

    let (status, body) = app.pay(&renewal, "1", "ended-late-01", "succeeded").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "subscription_ended");

    // Money already on its way is still recorded, without claiming a renewal.
    app.ok(
        Method::PUT,
        &format!(
            "/admin/v1/payments/{}/status",
            waiting["id"].as_str().unwrap()
        ),
        json!({ "status": "succeeded" }),
    )
    .await;
    let detail = app.read(&path).await;
    assert_eq!(detail["status"], "cancelled", "{detail}");
    assert!(
        !detail["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event"] == "renewed"),
        "{detail}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_refund_releases_the_coupon() {
    let shop = shop().await;
    shop.coupon("UNO", Some(1)).await;
    let mut cart = shop.cart(1);
    cart["coupon_code"] = json!("UNO");
    let (status, order) = shop.app.order(ROOT, "refund-cpn-a", &cart).await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let id = order["id"].as_str().unwrap();
    let total = shop.app.read(&format!("/admin/v1/orders/{id}")).await["total"].clone();
    let (status, payment) = shop
        .app
        .keyed(
            "/admin/v1/payments",
            "refund-cpn-pay",
            json!({ "order_id": id, "amount": total, "method": "bank_transfer",
                    "status": "succeeded" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{payment}");
    let (status, body) = shop
        .app
        .keyed(
            &format!(
                "/admin/v1/payments/{}/refunds",
                payment["id"].as_str().unwrap()
            ),
            "refund-cpn-ref",
            json!({ "amount": total, "reason": "errore" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = shop.app.order(ROOT, "refund-cpn-b", &cart).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contract_ending_at_month_end_stays_at_month_end() {
    let shop = shop().await;
    let app = &shop.app;
    for (ends_on, expected) in [
        ("2031-01-31", ["2031-02-28", "2031-03-31", "2031-04-30"]),
        ("2032-01-31", ["2032-02-29", "2032-03-31", "2032-04-30"]),
        ("2031-01-15", ["2031-02-15", "2031-03-15", "2031-04-15"]),
    ] {
        let id = app
            .created(
                "/admin/v1/contracts",
                json!({
                    "customer_id": shop.customer, "title": "Canone", "starts_on": "2030-01-01",
                    "ends_on": ends_on, "value": "10", "currency": "EUR", "status": "active",
                    "auto_renew": false, "renewal_months": 1,
                }),
            )
            .await;
        let path = format!("/admin/v1/contracts/{id}");
        for end in expected {
            app.ok(Method::POST, &format!("{path}/renew"), json!({}))
                .await;
            assert_eq!(app.read(&path).await["ends_on"], end, "from {ends_on}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_subscription_page_counts_refunds_in_what_was_collected() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 0, "10").await;
    let (order, total) = shop.new_order(&monthly, "netpaid-order-1").await;
    let (_, payment) = app.pay(&order, &total, "netpaid-pay-01", "succeeded").await;
    let (status, body) = app
        .keyed(
            &format!(
                "/admin/v1/payments/{}/refunds",
                payment["id"].as_str().unwrap()
            ),
            "netpaid-ref-01",
            json!({ "amount": "2.20", "reason": "sconto" }),
        )
        .await;
    assert!(status.is_success(), "{body}");
    let subscription = app.read("/admin/v1/subscriptions").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let detail = app
        .read(&format!("/admin/v1/subscriptions/{subscription}"))
        .await;
    assert_eq!(detail["orders"][0]["paid"], "10.0000", "{detail}");
    shop.app.close().await;
}

#[tokio::test]
async fn a_licence_from_an_order_starts_its_history() {
    let shop = shop().await;
    let app = &shop.app;
    let (order, total) = shop.new_order(&shop.plan, "history-order-1").await;
    app.pay(&order, &total, "history-pay-01", "succeeded").await;
    let license = app.read("/admin/v1/licenses").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let detail = app.read(&format!("/admin/v1/licenses/{license}")).await;
    assert_eq!(detail["events"][0]["event"], "issued", "{detail}");
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fully_refunded_order_is_not_a_sale_even_when_fulfilled() {
    let shop = shop().await;
    let app = &shop.app;
    let (order, total) = shop.new_order(&shop.plan, "sold-order-001").await;
    let (_, payment) = app.pay(&order, &total, "sold-pay-0001", "succeeded").await;
    app.ok(
        Method::PUT,
        &format!("/admin/v1/orders/{order}/status"),
        json!({ "status": "fulfilled" }),
    )
    .await;
    let refunds = format!(
        "/admin/v1/payments/{}/refunds",
        payment["id"].as_str().unwrap()
    );
    app.keyed(
        &refunds,
        "sold-ref-0001",
        json!({ "amount": "1", "reason": "reso" }),
    )
    .await;
    let sales = || async {
        (
            app.read("/admin/v1/dashboard").await["sales"].clone(),
            app.read("/admin/v1/reports/sales").await["rows"].clone(),
            app.read("/admin/v1/reports/accountant").await["rows"].clone(),
        )
    };
    let (dashboard, lines, accounting) = sales().await;
    assert_eq!(dashboard[0]["all_time"], json!(total), "partial refund");
    assert_eq!(lines.as_array().unwrap().len(), 1);
    assert_eq!(accounting.as_array().unwrap().len(), 1);

    let rest = total.parse::<rust_decimal::Decimal>().unwrap() - rust_decimal::Decimal::ONE;
    app.keyed(
        &refunds,
        "sold-ref-0002",
        json!({ "amount": rest, "reason": "reso" }),
    )
    .await;
    let (dashboard, lines, accounting) = sales().await;
    assert_eq!(dashboard, json!([]), "{dashboard}");
    assert_eq!(lines, json!([]));
    assert_eq!(accounting, json!([]));
    shop.app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn resuming_an_ended_period_that_does_not_renew_expires_it() {
    let shop = shop().await;
    let app = &shop.app;
    let monthly = shop.recurring_plan("Mensile", "month", 0, "10").await;
    let (order, total) = shop.new_order(&monthly, "lapsed-order-1").await;
    app.pay(&order, &total, "lapsed-pay-001", "succeeded").await;
    let id = app.read("/admin/v1/subscriptions").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/admin/v1/subscriptions/{id}");
    app.ok(
        Method::PUT,
        &format!("{path}/auto-renew"),
        json!({ "enabled": false }),
    )
    .await;
    app.ok(Method::POST, &format!("{path}/suspend"), json!({}))
        .await;
    app.elapse(&id).await;
    app.ok(Method::POST, &format!("{path}/resume"), json!({}))
        .await;
    assert_eq!(app.read(&path).await["status"], "expired");
    shop.app.close().await;
}
