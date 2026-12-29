//! OIDC access-token verification. Commerce never handles passwords (ADR 0003).
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const ALLOWED_ALGORITHMS: [Algorithm; 3] = [Algorithm::RS256, Algorithm::ES256, Algorithm::EdDSA];
/// Minimum gap between key downloads, so unknown key ids cannot flood the provider.
const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize)]
pub struct Claims {
    pub sub: String,
    #[serde(default)]
    pub amr: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid token")]
    InvalidToken,
    #[error("multi-factor authentication required")]
    MfaRequired,
    #[error("identity provider unavailable: {0}")]
    Provider(String),
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    jwks_uri: String,
}

#[derive(Default)]
struct KeyCache {
    keys: Option<JwkSet>,
    attempted_at: Option<Instant>,
}

pub struct TokenVerifier {
    issuer: String,
    audience: String,
    require_mfa: bool,
    http: reqwest::Client,
    cache: Mutex<KeyCache>,
}

impl TokenVerifier {
    pub fn new(issuer: String, audience: String, require_mfa: bool) -> Result<Self, AuthError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| AuthError::Provider(e.to_string()))?;
        Ok(Self {
            issuer,
            audience,
            require_mfa,
            http,
            cache: Mutex::default(),
        })
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub async fn verify(&self, token: &str) -> Result<Claims, AuthError> {
        let header = decode_header(token).map_err(|_| AuthError::InvalidToken)?;
        if !ALLOWED_ALGORITHMS.contains(&header.alg) {
            return Err(AuthError::InvalidToken);
        }
        let kid = header.kid.ok_or(AuthError::InvalidToken)?;
        let key = self.key(&kid).await?;

        let mut validation = Validation::new(header.alg);
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[&self.audience]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.validate_nbf = true;
        validation.leeway = 30;

        let claims = decode::<Claims>(token, &key, &validation)
            .map_err(|_| AuthError::InvalidToken)?
            .claims;
        if claims.sub.is_empty() {
            return Err(AuthError::InvalidToken);
        }
        if self.require_mfa && !claims.amr.iter().any(|m| m == "mfa") {
            return Err(AuthError::MfaRequired);
        }
        Ok(claims)
    }

    async fn key(&self, kid: &str) -> Result<DecodingKey, AuthError> {
        let mut cache = self.cache.lock().await;
        let known = cache.keys.as_ref().is_some_and(|k| k.find(kid).is_some());
        let may_refresh = cache
            .attempted_at
            .is_none_or(|t| t.elapsed() >= REFRESH_COOLDOWN);
        if !known && may_refresh {
            cache.attempted_at = Some(Instant::now());
            cache.keys = Some(self.download_keys().await?);
        }
        let keys = cache
            .keys
            .as_ref()
            .ok_or_else(|| AuthError::Provider("no signing keys".into()))?;
        let jwk = keys.find(kid).ok_or(AuthError::InvalidToken)?;
        DecodingKey::from_jwk(jwk).map_err(|_| AuthError::InvalidToken)
    }

    async fn download_keys(&self) -> Result<JwkSet, AuthError> {
        let provider = |e: reqwest::Error| AuthError::Provider(e.to_string());
        let url = format!(
            "{}/.well-known/openid-configuration",
            self.issuer.trim_end_matches('/')
        );
        let discovery: Discovery = self
            .http
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(provider)?
            .json()
            .await
            .map_err(provider)?;
        if discovery.issuer != self.issuer {
            return Err(AuthError::Provider("issuer mismatch in discovery".into()));
        }
        if self.issuer.starts_with("https://") && !discovery.jwks_uri.starts_with("https://") {
            return Err(AuthError::Provider("jwks_uri must use https".into()));
        }
        self.http
            .get(discovery.jwks_uri)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(provider)?
            .json()
            .await
            .map_err(provider)
    }
}
