//! Stripe hosted Checkout. Card data is typed on Stripe's page and never reaches us.
use super::signature;
use crate::modules::payments::provider::{
    EventOutcome, InvalidNotification, PaymentProvider, ProviderEvent,
};
use chrono::{DateTime, Utc};
use commerce_platform::config::StripeConfig;
use rust_decimal::Decimal;
use serde_json::Value;
use std::time::Duration;

pub struct Stripe {
    config: StripeConfig,
    http: reqwest::Client,
    /// Each call in flight holds a database transaction: most of the pool stays free.
    pub calls: tokio::sync::Semaphore,
}

pub struct Session {
    pub id: String,
    pub url: String,
    pub expires_at: DateTime<Utc>,
}

pub struct SessionRequest<'a> {
    pub order_id: &'a str,
    pub order_number: &'a str,
    pub amount: Decimal,
    pub currency: &'a str,
    pub site_url: &'a str,
    pub idempotency_key: &'a str,
}

/// All supported currencies have two decimals.
fn minor_units(amount: Decimal) -> Option<i64> {
    i64::try_from(amount.checked_mul(Decimal::ONE_HUNDRED)?.normalize()).ok()
}

impl Stripe {
    pub fn new(config: StripeConfig) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            config,
            http,
            calls: tokio::sync::Semaphore::new(4),
        })
    }

    pub fn test_mode(&self) -> bool {
        self.config.test_mode()
    }

    pub async fn create_session(&self, request: SessionRequest<'_>) -> Result<Session, String> {
        let amount = minor_units(request.amount).ok_or("amount out of range")?;
        let back = format!(
            "{}/checkout/result?order={}",
            request.site_url.trim_end_matches('/'),
            request.order_id
        );
        let form = [
            ("mode", "payment".to_owned()),
            ("client_reference_id", request.order_id.to_owned()),
            ("success_url", format!("{back}&outcome=success")),
            ("cancel_url", format!("{back}&outcome=cancelled")),
            ("line_items[0][quantity]", "1".to_owned()),
            (
                "line_items[0][price_data][currency]",
                request.currency.to_ascii_lowercase(),
            ),
            ("line_items[0][price_data][unit_amount]", amount.to_string()),
            (
                "line_items[0][price_data][product_data][name]",
                format!("Ordine {}", request.order_number),
            ),
        ];
        let response = self
            .http
            .post(format!("{}/v1/checkout/sessions", self.config.api_base))
            .bearer_auth(&self.config.secret_key)
            .header("Idempotency-Key", request.idempotency_key)
            .form(&form)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            // Stripe's error code only: messages can echo request data.
            return Err(format!("{status} {}", body["error"]["code"]));
        }
        match (
            body["id"].as_str(),
            body["url"].as_str(),
            body["expires_at"]
                .as_i64()
                .and_then(|t| DateTime::from_timestamp(t, 0)),
        ) {
            (Some(id), Some(url), Some(expires_at)) if url.starts_with("https://") => Ok(Session {
                id: id.into(),
                url: url.into(),
                expires_at,
            }),
            _ => Err("unexpected response".into()),
        }
    }
}

/// What a verified notification means for us; `None` for events we do not use.
pub fn parse(event: &Value) -> Option<ProviderEvent> {
    let object = &event["data"]["object"];
    let outcome = match event["type"].as_str()? {
        "checkout.session.completed" if object["payment_status"] == "paid" => EventOutcome::Paid,
        // With delayed methods the session completes before the money arrives.
        "checkout.session.completed" if object["payment_status"] == "unpaid" => {
            EventOutcome::Processing
        }
        "checkout.session.async_payment_succeeded" => EventOutcome::Paid,
        "checkout.session.async_payment_failed" | "checkout.session.expired" => {
            EventOutcome::Failed
        }
        _ => return None,
    };
    Some(ProviderEvent {
        event_id: event["id"].as_str()?.into(),
        reference: object["id"].as_str()?.into(),
        outcome,
        amount: Decimal::new(object["amount_total"].as_i64()?, 2),
        currency: object["currency"].as_str()?.to_ascii_uppercase(),
    })
}

impl PaymentProvider for Stripe {
    fn name(&self) -> &'static str {
        "stripe"
    }

    fn verify(
        &self,
        signature: &str,
        body: &[u8],
    ) -> Result<Option<ProviderEvent>, InvalidNotification> {
        if !signature::verify(
            &self.config.webhook_secret,
            signature,
            body,
            Utc::now().timestamp(),
        ) {
            return Err(InvalidNotification);
        }
        let event: Value = serde_json::from_slice(body).map_err(|_| InvalidNotification)?;
        Ok(parse(&event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn money_is_converted_exactly_and_unpaid_sessions_are_not_success() {
        assert_eq!(minor_units("24.3900".parse().unwrap()), Some(2439));
        let mut event = json!({ "id": "evt_1", "type": "checkout.session.completed", "data": {
            "object": { "id": "cs_1", "payment_status": "unpaid", "amount_total": 2439,
                        "currency": "eur" } } });
        assert_eq!(parse(&event).unwrap().outcome, EventOutcome::Processing);
        event["data"]["object"]["payment_status"] = json!("paid");
        let parsed = parse(&event).unwrap();
        assert_eq!(parsed.amount, "24.39".parse().unwrap());
        assert_eq!(
            (parsed.outcome, parsed.currency.as_str()),
            (EventOutcome::Paid, "EUR")
        );
    }
}
