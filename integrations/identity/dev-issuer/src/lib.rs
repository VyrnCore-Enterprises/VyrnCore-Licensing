//! A minimal Authorization Code + PKCE provider so the real login flow can be used
//! locally. It asks for no password: anyone who can reach it can pick any test user,
//! which is why it binds to loopback and refuses to run outside development.
use axum::{
    Json, Router,
    extract::{Form, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use p256::{ecdsa::SigningKey, pkcs8::EncodePrivateKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CODE_LIFETIME: Duration = Duration::from_secs(60);
const TOKEN_LIFETIME_SECONDS: u64 = 3600;
/// The only browser origin allowed to exchange codes (the Vite dev server).
const DEV_UI_ORIGIN: &str = "http://localhost:5173";

#[derive(Clone, Deserialize)]
pub struct DevUser {
    pub subject: String,
    pub name: String,
}

struct Grant {
    subject: String,
    mfa: bool,
    client_id: String,
    redirect_uri: String,
    challenge: String,
    issued: Instant,
}

pub struct DevIssuer {
    pub issuer: String,
    pub audience: String,
    users: Vec<DevUser>,
    key_id: String,
    key: EncodingKey,
    jwks: Value,
    codes: Mutex<HashMap<String, Grant>>,
}

impl DevIssuer {
    /// Signing keys are generated in memory at every start and never stored.
    pub fn new(issuer: String, audience: String, users: Vec<DevUser>) -> Self {
        let signing = SigningKey::random(&mut rand_core::OsRng);
        let point = signing.verifying_key().to_encoded_point(false);
        let der = signing.to_pkcs8_der().expect("encode generated key");
        let key_id = uuid::Uuid::new_v4().to_string();
        let jwks = json!({ "keys": [{
            "kty": "EC", "crv": "P-256", "use": "sig", "alg": "ES256", "kid": key_id,
            "x": B64.encode(point.x().expect("uncompressed point")),
            "y": B64.encode(point.y().expect("uncompressed point")),
        }]});
        Self {
            issuer,
            audience,
            users,
            key: EncodingKey::from_ec_der(der.as_bytes()),
            key_id,
            jwks,
            codes: Mutex::default(),
        }
    }

    pub fn sign(&self, claims: &impl Serialize) -> String {
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        jsonwebtoken::encode(&header, claims, &self.key).expect("sign token")
    }

    pub fn access_token(&self, subject: &str, mfa: bool) -> String {
        let now = unix_now();
        let amr: &[&str] = if mfa { &["pwd", "mfa"] } else { &["pwd"] };
        self.sign(&json!({
            "iss": self.issuer, "aud": self.audience, "sub": subject,
            "iat": now, "exp": now + TOKEN_LIFETIME_SECONDS, "amr": amr,
        }))
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn router(issuer: Arc<DevIssuer>) -> Router {
    Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .layer(middleware::from_fn_with_state(issuer.clone(), guard))
        .with_state(issuer)
}

/// Rejects foreign Host headers (DNS rebinding) and sets the narrow CORS header.
async fn guard(State(idp): State<Arc<DevIssuer>>, request: Request, next: Next) -> Response {
    let expected = idp.issuer.strip_prefix("http://").unwrap_or(&idp.issuer);
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    if host != Some(expected) {
        return StatusCode::MISDIRECTED_REQUEST.into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static(DEV_UI_ORIGIN),
    );
    response
}

async fn discovery(State(idp): State<Arc<DevIssuer>>) -> Json<Value> {
    let base = &idp.issuer;
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "jwks_uri": format!("{base}/jwks"),
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": ["S256"],
        "id_token_signing_alg_values_supported": ["ES256"],
    }))
}

async fn jwks(State(idp): State<Arc<DevIssuer>>) -> Json<Value> {
    Json(idp.jwks.clone())
}

#[derive(Deserialize, Serialize)]
struct AuthorizeQuery {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    state: String,
    code_challenge: String,
    code_challenge_method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    login_as: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mfa: Option<String>,
}

fn is_loopback_redirect(uri: &str) -> bool {
    url::Url::parse(uri).is_ok_and(|u| {
        u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost"))
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

async fn authorize(
    State(idp): State<Arc<DevIssuer>>,
    Query(mut query): Query<AuthorizeQuery>,
) -> Response {
    if query.response_type != "code"
        || query.code_challenge_method != "S256"
        || !is_loopback_redirect(&query.redirect_uri)
    {
        return (StatusCode::BAD_REQUEST, "unsupported authorization request").into_response();
    }

    let Some(subject) = query.login_as.take() else {
        let mut buttons = String::new();
        for user in &idp.users {
            buttons.push_str(&format!(
                "<button name=\"login_as\" value=\"{}\">{}</button>",
                escape(&user.subject),
                escape(&user.name)
            ));
        }
        let hidden: String = [
            ("response_type", &query.response_type),
            ("client_id", &query.client_id),
            ("redirect_uri", &query.redirect_uri),
            ("state", &query.state),
            ("code_challenge", &query.code_challenge),
            ("code_challenge_method", &query.code_challenge_method),
        ]
        .iter()
        .map(|(k, v)| {
            format!(
                "<input type=\"hidden\" name=\"{k}\" value=\"{}\">",
                escape(v)
            )
        })
        .collect();
        return Html(format!(
            "<!doctype html><meta charset=\"utf-8\"><title>Dev Identity</title>\
             <style>body{{font-family:system-ui;background:#0b0d12;color:#e6e9f0;display:grid;\
             place-items:center;min-height:100vh}}button{{display:block;width:18rem;margin:.5rem 0;\
             padding:.75rem;cursor:pointer}}</style><form method=\"get\" action=\"/authorize\">\
             <h1>Identità di sviluppo</h1><p>Solo per test locali.</p>{hidden}\
             <label><input type=\"checkbox\" name=\"mfa\" value=\"on\" checked> Simula MFA</label>\
             {buttons}</form>"
        ))
        .into_response();
    };
    if !idp.users.iter().any(|u| u.subject == subject) {
        return (StatusCode::BAD_REQUEST, "unknown test user").into_response();
    }

    let code = uuid::Uuid::new_v4().simple().to_string();
    let mut codes = idp.codes.lock().unwrap_or_else(|e| e.into_inner());
    codes.retain(|_, g| g.issued.elapsed() < CODE_LIFETIME);
    codes.insert(
        code.clone(),
        Grant {
            subject,
            mfa: query.mfa.is_some(),
            client_id: query.client_id,
            redirect_uri: query.redirect_uri.clone(),
            challenge: query.code_challenge,
            issued: Instant::now(),
        },
    );
    let mut target = url::Url::parse(&query.redirect_uri).expect("validated above");
    target
        .query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &query.state);
    Redirect::to(target.as_str()).into_response()
}

#[derive(Deserialize)]
struct TokenForm {
    grant_type: String,
    code: String,
    client_id: String,
    redirect_uri: String,
    code_verifier: String,
}

async fn token(State(idp): State<Arc<DevIssuer>>, Form(form): Form<TokenForm>) -> Response {
    // Removing first makes every code single-use, even when the check fails.
    let grant = idp
        .codes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&form.code);
    let valid = grant.filter(|g| {
        form.grant_type == "authorization_code"
            && g.issued.elapsed() < CODE_LIFETIME
            && g.client_id == form.client_id
            && g.redirect_uri == form.redirect_uri
            && g.challenge == B64.encode(Sha256::digest(form.code_verifier.as_bytes()))
    });
    let Some(grant) = valid else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant" })),
        )
            .into_response();
    };
    Json(json!({
        "access_token": idp.access_token(&grant.subject, grant.mfa),
        "token_type": "Bearer",
        "expires_in": TOKEN_LIFETIME_SECONDS,
    }))
    .into_response()
}

#[cfg(test)]
mod tests;
