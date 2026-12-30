//! Website integration: what is configured, signed webhooks in and out, identity links.
pub mod outbound;
pub mod signature;
pub mod stripe;

use super::payments::{self, Applied, provider::PaymentProvider};
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
    validate,
};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use commerce_platform::{
    auth::{AuthError, TokenVerifier},
    config::{Config, Environment},
    rbac::Permission,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use utoipa::ToSchema;
use uuid::Uuid;

/// What the optional settings switch on.
pub struct Integrations {
    /// Verifies the tokens of website customers.
    pub public_verifier: Option<TokenVerifier>,
    pub stripe: Option<Arc<stripe::Stripe>>,
    pub site_url: String,
    pub development: bool,
}

impl Integrations {
    pub fn from_config(config: &Config) -> Result<Self, Box<dyn std::error::Error>> {
        let public_verifier = match &config.public_oidc_audience {
            Some(audience) => Some(TokenVerifier::new(
                config.oidc_issuer.clone(),
                audience.clone(),
                false,
            )?),
            None => None,
        };
        let stripe = match &config.stripe {
            Some(stripe) => Some(Arc::new(stripe::Stripe::new(stripe.clone())?)),
            None => None,
        };
        Ok(Self {
            public_verifier,
            stripe,
            site_url: config.public_site_url.clone().unwrap_or_default(),
            development: config.environment == Environment::Development,
        })
    }

    pub fn verifier(&self) -> Result<&TokenVerifier, ApiError> {
        self.public_verifier.as_ref().ok_or_else(|| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "public_api_disabled",
                "the customer API is not configured",
            )
        })
    }
}

impl From<InvalidToken> for ApiError {
    fn from(_: InvalidToken) -> Self {
        AuthError::InvalidToken.into()
    }
}
pub struct InvalidToken;

/// Notifications from the payment provider. The signature is the only credential.
#[utoipa::path(post, path = "/webhooks/v1/stripe",
    responses((status = 200), (status = 400, description = "Bad signature"), (status = 404),
        (status = 422, description = "Unknown payment or different amount")))]
pub async fn stripe_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let stripe = state
        .integrations
        .stripe
        .as_ref()
        .ok_or_else(ApiError::not_found)?;
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let event = stripe.verify(signature, &body).map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_signature",
            "invalid notification",
        )
    })?;
    let Some(event) = event else {
        return Ok(StatusCode::OK);
    };
    match payments::apply_event(&state.pool, stripe.name(), &event).await? {
        Applied::Done | Applied::Duplicate => Ok(StatusCode::OK),
        Applied::Rejected => {
            // An error makes the provider retry and shows it in its dashboard.
            tracing::warn!(reference = %event.reference, "payment notification does not match");
            Err(ApiError::invalid("no matching payment"))
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct Status {
    payment_provider: Option<&'static str>,
    test_mode: bool,
    public_api: bool,
}

#[utoipa::path(get, path = "/admin/v1/integrations", responses((status = 200, body = Status)))]
pub async fn status(auth: Auth, State(state): State<AppState>) -> ApiResult<Json<Status>> {
    auth.require(Permission::SettingsRead)?;
    let stripe = state.integrations.stripe.as_ref();
    Ok(Json(Status {
        payment_provider: stripe.map(|s| s.name()),
        test_mode: stripe.is_some_and(|s| s.test_mode()),
        public_api: state.integrations.public_verifier.is_some(),
    }))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Endpoint {
    id: Uuid,
    url: String,
    active: bool,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EndpointInput {
    url: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Active {
    active: bool,
}

#[utoipa::path(get, path = "/admin/v1/webhook-endpoints",
    responses((status = 200, body = [Endpoint])))]
pub async fn list_endpoints(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Endpoint>>> {
    auth.require(Permission::SettingsRead)?;
    let rows = sqlx::query_as(
        "SELECT id, url, active, created_at FROM commerce.webhook_endpoints ORDER BY created_at",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// Returns the signing secret once; it is stored encrypted.
#[utoipa::path(post, path = "/admin/v1/webhook-endpoints", request_body = EndpointInput,
    responses((status = 201), (status = 422)))]
pub async fn create_endpoint(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<EndpointInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::SettingsWrite)?;
    validate::max("url", &body.url, 500)?;
    if !outbound::acceptable_url(&body.url, state.integrations.development) {
        return Err(ApiError::invalid("a public https URL is required"));
    }
    let id = Uuid::new_v4();
    let mut random = [0u8; 32];
    getrandom::fill(&mut random)
        .map_err(|e| ApiError::storage(std::io::Error::other(e.to_string())))?;
    let hex: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let secret = format!("whsec_{hex}");
    let sealed = state
        .cipher
        .encrypt(&secret, id.as_bytes())
        .map_err(|e| ApiError::storage(std::io::Error::other(e)))?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("INSERT INTO commerce.webhook_endpoints (id, url, secret_enc) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(&body.url)
        .bind(sealed)
        .execute(&mut *tx)
        .await?;
    auth.audit(
        &mut tx,
        "webhook.create",
        "webhook_endpoint",
        id,
        None,
        Some(json!({ "url": body.url })),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "secret": secret })),
    ))
}

#[utoipa::path(put, path = "/admin/v1/webhook-endpoints/{id}/active", params(("id" = Uuid, Path)),
    request_body = Active, responses((status = 204), (status = 404)))]
pub async fn set_endpoint_active(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Active>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SettingsWrite)?;
    let mut tx = state.pool.begin().await?;
    let changed = sqlx::query("UPDATE commerce.webhook_endpoints SET active = $2 WHERE id = $1")
        .bind(id)
        .bind(body.active)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed == 0 {
        return Err(ApiError::not_found());
    }
    auth.audit(
        &mut tx,
        "webhook.active",
        "webhook_endpoint",
        id,
        None,
        Some(json!({ "active": body.active })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Delivery {
    id: Uuid,
    url: String,
    event_type: String,
    created_at: DateTime<Utc>,
    attempts: i32,
    next_attempt_at: Option<DateTime<Utc>>,
    delivered_at: Option<DateTime<Utc>>,
    last_error: String,
}

#[utoipa::path(get, path = "/admin/v1/webhook-deliveries",
    responses((status = 200, body = [Delivery])))]
pub async fn list_deliveries(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Delivery>>> {
    auth.require(Permission::SettingsRead)?;
    let rows = sqlx::query_as(
        "SELECT d.id, e.url, d.event_type, d.created_at, d.attempts, d.next_attempt_at,
                d.delivered_at, d.last_error
           FROM commerce.webhook_deliveries d
           JOIN commerce.webhook_endpoints e ON e.id = d.endpoint_id
          ORDER BY d.created_at DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/admin/v1/webhook-deliveries/{id}/retry", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404)))]
pub async fn retry_delivery(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::SettingsWrite)?;
    let mut tx = state.pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE commerce.webhook_deliveries SET next_attempt_at = now(), attempts = 0
          WHERE id = $1 AND delivered_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError::not_found());
    }
    auth.audit(&mut tx, "webhook.retry", "webhook_delivery", id, None, None)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IdentityLink {
    /// The `sub` of the customer's website account; null removes the link.
    subject: Option<String>,
}

#[utoipa::path(get, path = "/admin/v1/customers/{id}/identity", params(("id" = Uuid, Path)),
    responses((status = 200), (status = 404)))]
pub async fn get_identity(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    auth.require(Permission::CustomersRead)?;
    let subject: Option<String> =
        sqlx::query_scalar("SELECT identity_subject FROM commerce.customers WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(ApiError::not_found)?;
    Ok(Json(json!({ "subject": subject })))
}

/// Linking gives that account the customer's orders and licences: two permissions, audited.
#[utoipa::path(put, path = "/admin/v1/customers/{id}/identity", params(("id" = Uuid, Path)),
    request_body = IdentityLink, responses((status = 204), (status = 404), (status = 409)))]
pub async fn link_identity(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<IdentityLink>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CustomersWrite)?;
    auth.require(Permission::SettingsWrite)?;
    let subject = body
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(subject) = subject {
        validate::max("subject", subject, 255)?;
    }
    let issuer = subject.map(|_| state.verifier.issuer());
    let mut tx = state.pool.begin().await?;
    let changed = sqlx::query(
        "UPDATE commerce.customers SET identity_issuer = $2, identity_subject = $3
          WHERE id = $1 AND status <> 'anonymised'",
    )
    .bind(id)
    .bind(issuer)
    .bind(subject)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(ApiError::not_found());
    }
    auth.audit(
        &mut tx,
        "customer.identity",
        "customer",
        id,
        None,
        Some(json!({ "linked": subject.is_some() })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
