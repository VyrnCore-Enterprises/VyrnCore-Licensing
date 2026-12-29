//! Router, request context and protective middleware.
use crate::{
    error::{ApiError, ApiResult},
    modules::{
        audit_log, contracts, customers, dashboard, entitlements,
        integrations::{self, Integrations},
        licenses, licensing, me, orders, payments, pricing, products,
        public::{catalog, checkout, records},
        reports, settings, subscriptions, users,
    },
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use commerce_platform::{
    audit,
    auth::{AuthError, TokenVerifier},
    config::Config,
    rbac::{self, Permission, Principal},
    secrets::FieldCipher,
};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    limit::RequestBodyLimitLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    set_header::SetResponseHeaderLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};
use utoipa::OpenApi;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub verifier: Arc<TokenVerifier>,
    pub cipher: Arc<FieldCipher>,
    pub asset_dir: Arc<std::path::PathBuf>,
    pub integrations: Arc<Integrations>,
}

const UPLOAD_BODY_LIMIT: usize = 7 * 1024 * 1024;

pub fn idempotency_key(headers: &HeaderMap) -> ApiResult<String> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|k| (8..=100).contains(&k.len()))
        .map(String::from)
        .ok_or_else(|| {
            ApiError::invalid("an Idempotency-Key header of 8-100 characters is required")
        })
}

/// Extractor for an authenticated, provisioned, active user.
pub struct Auth {
    pub principal: Principal,
    pub subject: String,
    pub request_id: Option<String>,
}

impl Auth {
    pub fn require(&self, permission: Permission) -> ApiResult<()> {
        if self.principal.can(permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden(
                "permission_denied",
                format!("permission {} is required", permission.key()),
            ))
        }
    }
}

impl Auth {
    /// Records a change by this user, inside the change's own transaction.
    pub async fn audit(
        &self,
        conn: &mut sqlx::PgConnection,
        action: &str,
        entity_type: &str,
        entity_id: impl ToString,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    ) -> Result<(), sqlx::Error> {
        audit::record(
            conn,
            audit::Entry {
                actor: Some(self.principal.user_id),
                action,
                entity_type,
                entity_id: entity_id.to_string(),
                request_id: self.request_id.as_deref(),
                before,
                after,
            },
        )
        .await
    }
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(AuthError::InvalidToken)?;
        let claims = state.verifier.verify(token).await?;

        let mut conn = state.pool.acquire().await?;
        let principal = rbac::load_principal(&mut conn, state.verifier.issuer(), &claims.sub)
            .await?
            .ok_or_else(|| {
                // The subject lets an administrator provision this identity.
                ApiError::forbidden(
                    "identity_not_provisioned",
                    format!("no active Commerce user for subject {}", claims.sub),
                )
            })?;
        let request_id = parts
            .headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        Ok(Self {
            principal,
            subject: claims.sub,
            request_id,
        })
    }
}

/// Fixed one-minute window per client address. Behind a reverse proxy, also limit there.
#[derive(Clone)]
struct RateLimiter {
    limit: u32,
    trust_proxy: bool,
    windows: Arc<Mutex<HashMap<IpAddr, (Instant, u32)>>>,
}

impl RateLimiter {
    fn allow(&self, ip: IpAddr, now: Instant) -> bool {
        const WINDOW: Duration = Duration::from_secs(60);
        let mut windows = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if windows.len() > 10_000 {
            windows.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
        }
        let entry = windows.entry(ip).or_insert((now, 0));
        if now.duration_since(entry.0) >= WINDOW {
            *entry = (now, 0);
        }
        entry.1 = entry.1.saturating_add(1);
        entry.1 <= self.limit
    }
}

/// Behind our proxy the peer is the proxy itself. It appends the address it saw, so only
/// the last entry is trustworthy: earlier ones are whatever the client sent.
fn client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trust_proxy: bool) -> Option<IpAddr> {
    let forwarded = trust_proxy
        .then(|| headers.get_all("x-forwarded-for").iter().next_back())
        .flatten()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .and_then(|v| v.trim().parse().ok());
    forwarded.or(peer)
}

async fn rate_limit(State(limiter): State<RateLimiter>, request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let ip = client_ip(request.headers(), peer, limiter.trust_proxy);
    match ip {
        Some(ip) if !limiter.allow(ip, Instant::now()) => ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many requests",
        )
        .into_response(),
        _ => next.run(request).await,
    }
}

async fn ready(State(state): State<AppState>) -> StatusCode {
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[derive(OpenApi)]
#[openapi(
    info(title = "VyrnCore Commerce Admin API", version = "1.0.0"),
    paths(
        me::get_me,
        users::list_roles,
        users::list_users,
        users::create_user,
        users::set_roles,
        users::set_status,
        settings::get_settings,
        settings::update_settings,
        audit_log::list,
        dashboard::get_dashboard,
        reports::list_reports,
        reports::run_report,
        reports::metrics::get_metrics,
        products::list_categories,
        products::create_category,
        products::list_products,
        products::create_product,
        products::get_product,
        products::update_product,
        products::set_bundle_items,
        products::upload_asset,
        products::download_asset,
        products::archive_asset,
        pricing::list_plans,
        pricing::create_plan,
        pricing::set_plan_active,
        pricing::set_price,
        pricing::price_history,
        pricing::list_discounts,
        pricing::create_discount,
        pricing::set_discount_active,
        pricing::list_coupons,
        pricing::create_coupon,
        pricing::set_coupon_active,
        customers::list_customers,
        customers::create_customer,
        customers::get_customer,
        customers::update_customer,
        customers::anonymise_customer,
        orders::list_orders,
        orders::quote_order,
        orders::create_order,
        orders::get_order,
        orders::set_order_status,
        payments::list_payments,
        payments::record_payment,
        payments::resolve_payment,
        payments::refund_payment,
        subscriptions::list_subscriptions,
        subscriptions::get_subscription,
        subscriptions::start_trial,
        subscriptions::cancel,
        subscriptions::set_auto_renew,
        subscriptions::suspend,
        subscriptions::resume,
        subscriptions::change_plan,
        subscriptions::run_billing_now,
        licenses::list_licenses,
        licenses::get_license,
        licenses::create_license,
        licenses::generate_key,
        licenses::set_license_status,
        licenses::release_activation,
        licensing::activate,
        licensing::verify,
        licensing::deactivate,
        entitlements::list_features,
        entitlements::create_feature,
        entitlements::set_feature_active,
        entitlements::list_assignments,
        entitlements::check_entitlement,
        entitlements::grant_entitlement,
        entitlements::revoke_entitlement,
        contracts::list_contracts,
        contracts::get_contract,
        contracts::create_contract,
        contracts::update_contract,
        contracts::renew_contract,
        contracts::upload_attachment,
        contracts::download_attachment,
        integrations::status,
        integrations::list_endpoints,
        integrations::create_endpoint,
        integrations::set_endpoint_active,
        integrations::list_deliveries,
        integrations::retry_delivery,
        integrations::get_identity,
        integrations::link_identity,
        integrations::stripe_webhook,
        catalog::list_products,
        catalog::get_profile,
        catalog::register,
        checkout::checkout,
        checkout::pay,
        records::list_orders,
        records::list_subscriptions,
        records::cancel_subscription,
        records::list_licenses,
        records::license_key,
        records::list_entitlements,
    )
)]
pub struct ApiDoc;

async fn openapi(_auth: Auth) -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

/// Which routes a listener serves.
#[derive(Clone, Copy, PartialEq)]
pub enum Surface {
    All,
    /// The staff's Admin API.
    Admin,
    /// The website, licensed software and the payment provider.
    Public,
}

/// Everything on one listener: development and tests.
pub fn router(state: AppState, config: &Config) -> Router {
    router_for(state, config, Surface::All)
}

pub fn router_for(state: AppState, config: &Config, surface: Surface) -> Router {
    let admin = Router::new()
        .route("/me", get(me::get_me))
        .route("/roles", get(users::list_roles))
        .route("/users", get(users::list_users).post(users::create_user))
        .route("/users/{id}/roles", put(users::set_roles))
        .route("/users/{id}/status", put(users::set_status))
        .route(
            "/settings",
            get(settings::get_settings).put(settings::update_settings),
        )
        .route("/audit-logs", get(audit_log::list))
        .route("/openapi.json", get(openapi))
        .route("/dashboard", get(dashboard::get_dashboard))
        .route("/reports", get(reports::list_reports))
        .route("/reports/metrics", get(reports::metrics::get_metrics))
        .route("/reports/{id}", get(reports::run_report))
        .route(
            "/categories",
            get(products::list_categories).post(products::create_category),
        )
        .route(
            "/products",
            get(products::list_products).post(products::create_product),
        )
        .route(
            "/products/{id}",
            get(products::get_product).put(products::update_product),
        )
        .route(
            "/products/{id}/bundle-items",
            put(products::set_bundle_items),
        )
        .route("/assets/{id}", get(products::download_asset))
        .route("/assets/{id}/archive", put(products::archive_asset))
        .route(
            "/plans",
            get(pricing::list_plans).post(pricing::create_plan),
        )
        .route("/plans/{id}/active", put(pricing::set_plan_active))
        .route(
            "/plans/{id}/prices",
            get(pricing::price_history).post(pricing::set_price),
        )
        .route(
            "/discounts",
            get(pricing::list_discounts).post(pricing::create_discount),
        )
        .route("/discounts/{id}/active", put(pricing::set_discount_active))
        .route(
            "/coupons",
            get(pricing::list_coupons).post(pricing::create_coupon),
        )
        .route("/coupons/{id}/active", put(pricing::set_coupon_active))
        .route(
            "/customers",
            get(customers::list_customers).post(customers::create_customer),
        )
        .route(
            "/customers/{id}",
            get(customers::get_customer).put(customers::update_customer),
        )
        .route(
            "/customers/{id}/anonymise",
            post(customers::anonymise_customer),
        )
        .route(
            "/orders",
            get(orders::list_orders).post(orders::create_order),
        )
        .route("/orders/quote", post(orders::quote_order))
        .route("/orders/{id}", get(orders::get_order))
        .route("/orders/{id}/status", put(orders::set_order_status))
        .route(
            "/payments",
            get(payments::list_payments).post(payments::record_payment),
        )
        .route("/payments/{id}/status", put(payments::resolve_payment))
        .route("/payments/{id}/refunds", post(payments::refund_payment))
        .route(
            "/subscriptions",
            get(subscriptions::list_subscriptions).post(subscriptions::start_trial),
        )
        .route(
            "/subscriptions/run-billing",
            post(subscriptions::run_billing_now),
        )
        .route("/subscriptions/{id}", get(subscriptions::get_subscription))
        .route("/subscriptions/{id}/cancel", post(subscriptions::cancel))
        .route(
            "/subscriptions/{id}/auto-renew",
            put(subscriptions::set_auto_renew),
        )
        .route("/subscriptions/{id}/suspend", post(subscriptions::suspend))
        .route("/subscriptions/{id}/resume", post(subscriptions::resume))
        .route("/subscriptions/{id}/plan", put(subscriptions::change_plan))
        .route(
            "/licenses",
            get(licenses::list_licenses).post(licenses::create_license),
        )
        .route("/licenses/{id}", get(licenses::get_license))
        .route("/licenses/{id}/key", post(licenses::generate_key))
        .route("/licenses/{id}/status", put(licenses::set_license_status))
        .route(
            "/activations/{id}/release",
            put(licenses::release_activation),
        )
        .route(
            "/features",
            get(entitlements::list_features).post(entitlements::create_feature),
        )
        .route(
            "/features/{id}/active",
            put(entitlements::set_feature_active),
        )
        .route(
            "/entitlements",
            get(entitlements::list_assignments).post(entitlements::grant_entitlement),
        )
        .route("/entitlements/check", get(entitlements::check_entitlement))
        .route(
            "/entitlements/{id}/revoke",
            put(entitlements::revoke_entitlement),
        )
        .route(
            "/contracts",
            get(contracts::list_contracts).post(contracts::create_contract),
        )
        .route(
            "/contracts/{id}",
            get(contracts::get_contract).put(contracts::update_contract),
        )
        .route("/contracts/{id}/renew", post(contracts::renew_contract))
        .route("/contract-assets/{id}", get(contracts::download_attachment))
        .route("/integrations", get(integrations::status))
        .route(
            "/webhook-endpoints",
            get(integrations::list_endpoints).post(integrations::create_endpoint),
        )
        .route(
            "/webhook-endpoints/{id}/active",
            put(integrations::set_endpoint_active),
        )
        .route("/webhook-deliveries", get(integrations::list_deliveries))
        .route(
            "/webhook-deliveries/{id}/retry",
            post(integrations::retry_delivery),
        )
        .route(
            "/customers/{id}/identity",
            get(integrations::get_identity).put(integrations::link_identity),
        )
        .layer(RequestBodyLimitLayer::new(64 * 1024));

    // Only the upload route accepts large bodies (a 5 MiB file, base64 encoded).
    let uploads = Router::new()
        .route("/products/{id}/assets", post(products::upload_asset))
        .route("/contracts/{id}/assets", post(contracts::upload_attachment))
        .layer(DefaultBodyLimit::max(UPLOAD_BODY_LIMIT))
        .layer(RequestBodyLimitLayer::new(UPLOAD_BODY_LIMIT));

    // Used by licensed software: the licence key is the credential. Small bodies only.
    let licensing = Router::new()
        .route("/activate", post(licensing::activate))
        .route("/verify", post(licensing::verify))
        .route("/deactivate", post(licensing::deactivate))
        .layer(RequestBodyLimitLayer::new(4 * 1024));

    let public = Router::new()
        .route("/products", get(catalog::list_products))
        .route("/me", get(catalog::get_profile).post(catalog::register))
        .route("/checkout", post(checkout::checkout))
        .route("/orders", get(records::list_orders))
        .route("/orders/{id}/pay", post(checkout::pay))
        .route("/subscriptions", get(records::list_subscriptions))
        .route(
            "/subscriptions/{id}/cancel",
            post(records::cancel_subscription),
        )
        .route("/licenses", get(records::list_licenses))
        .route("/licenses/{id}/key", post(records::license_key))
        .route("/entitlements", get(records::list_entitlements))
        .layer(RequestBodyLimitLayer::new(16 * 1024));

    // Called by the payment provider; the signature covers the raw body.
    let webhooks = Router::new()
        .route("/stripe", post(integrations::stripe_webhook))
        .layer(RequestBodyLimitLayer::new(256 * 1024));

    // The website's origins reach the public API; the admin origins the rest. Neither
    // uses cookies, so an origin alone grants nothing.
    let origins: Vec<HeaderValue> = config
        .cors_origins
        .iter()
        .filter(|_| surface != Surface::Public)
        .chain(
            config
                .public_cors_origins
                .iter()
                .filter(|_| surface != Surface::Admin),
        )
        .filter_map(|o| o.parse().ok())
        .collect();
    let limiter = RateLimiter {
        limit: config.rate_limit_per_minute,
        trust_proxy: config.trust_proxy,
        windows: Arc::default(),
    };
    let request_id = HeaderName::from_static("x-request-id");
    let fixed = |name: HeaderName, value: &'static str| {
        SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
    };

    // Layers run bottom-up: request id first, then tracing, then the limits.
    let mut app = Router::new()
        .route("/health/live", get(|| async { StatusCode::OK }))
        .route("/health/ready", get(ready));
    if surface != Surface::Public {
        app = app.nest("/admin/v1", admin.merge(uploads));
    }
    if surface != Surface::Admin {
        app = app
            .nest("/licensing/v1", licensing)
            .nest("/public/v1", public)
            .nest("/webhooks/v1", webhooks);
    }
    app.with_state(state)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(15),
        ))
        .layer(middleware::from_fn_with_state(limiter, rate_limit))
        .layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(origins))
                .allow_methods([Method::GET, Method::POST, Method::PUT])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    HeaderName::from_static("idempotency-key"),
                ]),
        )
        .layer(fixed(header::CACHE_CONTROL, "no-store"))
        .layer(fixed(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(PropagateRequestIdLayer::new(request_id.clone()))
        .layer(TraceLayer::new_for_http())
        .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_addresses_count_only_behind_our_proxy() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("6.6.6.6, 203.0.113.9"),
        );
        let peer: IpAddr = "10.0.0.2".parse().unwrap();
        assert_eq!(client_ip(&headers, Some(peer), false), Some(peer));
        assert_eq!(
            client_ip(&headers, Some(peer), true),
            Some("203.0.113.9".parse().unwrap())
        );
    }

    #[test]
    fn rate_limiter_resets_after_the_window() {
        let limiter = RateLimiter {
            limit: 2,
            trust_proxy: false,
            windows: Arc::default(),
        };
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let start = Instant::now();
        assert!(limiter.allow(ip, start));
        assert!(limiter.allow(ip, start));
        assert!(!limiter.allow(ip, start));
        assert!(limiter.allow(ip, start + Duration::from_secs(60)));
    }
}
