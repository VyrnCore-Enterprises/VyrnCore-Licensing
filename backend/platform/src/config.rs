//! Environment-based configuration. Unsafe combinations are rejected at startup.
use crate::secrets::parse_key;
use std::{fmt, net::SocketAddr, path::PathBuf};
use url::{Host, Url};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Development,
    Staging,
    Production,
}

#[derive(Clone)]
pub struct Config {
    pub environment: Environment,
    pub database_url: String,
    pub bind: SocketAddr,
    /// When set, everything reachable from outside listens here and `bind` serves only
    /// the Admin API.
    pub public_bind: Option<SocketAddr>,
    /// Take the client address from X-Forwarded-For: only behind our own reverse proxy.
    pub trust_proxy: bool,
    pub oidc_issuer: String,
    pub oidc_audience: String,
    pub require_mfa: bool,
    pub cors_origins: Vec<String>,
    pub rate_limit_per_minute: u32,
    pub data_encryption_key: [u8; 32],
    pub asset_dir: PathBuf,
    /// Audience of website customers' tokens; None turns the customer API off.
    pub public_oidc_audience: Option<String>,
    pub public_cors_origins: Vec<String>,
    pub public_site_url: Option<String>,
    pub stripe: Option<StripeConfig>,
}

#[derive(Clone)]
pub struct StripeConfig {
    pub secret_key: String,
    pub webhook_secret: String,
    pub api_base: String,
}

impl StripeConfig {
    pub fn test_mode(&self) -> bool {
        self.secret_key.starts_with("sk_test_") || self.secret_key.starts_with("rk_test_")
    }
}

/// The database URL carries a password, so it is never printed.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("environment", &self.environment)
            .field("bind", &self.bind)
            .field("oidc_issuer", &self.oidc_issuer)
            .field("require_mfa", &self.require_mfa)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("missing environment variable {0}")]
    Missing(&'static str),
    #[error("invalid {0}: {1}")]
    Invalid(&'static str, &'static str),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        use ConfigError::{Invalid, Missing};
        let required = |key: &'static str| {
            get(key)
                .filter(|v| !v.trim().is_empty())
                .ok_or(Missing(key))
        };

        // No default: a forgotten APP_ENV must not silently relax the checks.
        let environment = match required("APP_ENV")?.as_str() {
            "development" => Environment::Development,
            "staging" => Environment::Staging,
            "production" => Environment::Production,
            _ => return Err(Invalid("APP_ENV", "use development, staging or production")),
        };
        let database_url = required("DATABASE_URL")?;
        let oidc_issuer = required("OIDC_ISSUER")?;
        let oidc_audience = required("OIDC_AUDIENCE")?;
        let bind = get("ADMIN_BIND")
            .unwrap_or_else(|| "127.0.0.1:8080".into())
            .parse()
            .map_err(|_| Invalid("ADMIN_BIND", "expected ip:port"))?;
        let public_bind = get("PUBLIC_BIND")
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.parse::<SocketAddr>())
            .transpose()
            .map_err(|_| Invalid("PUBLIC_BIND", "expected ip:port"))?;
        if public_bind == Some(bind) {
            return Err(Invalid("PUBLIC_BIND", "must differ from ADMIN_BIND"));
        }
        let trust_proxy = match get("TRUST_PROXY_HEADERS").as_deref() {
            None | Some("") | Some("false") => false,
            Some("true") => true,
            Some(_) => return Err(Invalid("TRUST_PROXY_HEADERS", "expected true or false")),
        };
        let require_mfa = match get("REQUIRE_MFA").as_deref() {
            None => environment != Environment::Development,
            Some("true") => true,
            Some("false") => false,
            Some(_) => return Err(Invalid("REQUIRE_MFA", "expected true or false")),
        };
        let origins = |key: &'static str| {
            let list: Vec<String> = get(key)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect();
            if list.iter().any(|o| o == "*") {
                return Err(Invalid(key, "wildcard is not allowed"));
            }
            Ok(list)
        };
        let cors_origins = origins("CORS_ALLOWED_ORIGINS")?;
        let public_cors_origins = origins("PUBLIC_CORS_ORIGINS")?;
        let optional = |key: &str| get(key).filter(|v| !v.trim().is_empty());

        let public_oidc_audience = optional("PUBLIC_OIDC_AUDIENCE");
        if public_oidc_audience.as_ref() == Some(&oidc_audience) {
            // Otherwise a customer's token would be accepted by the Admin API.
            return Err(Invalid(
                "PUBLIC_OIDC_AUDIENCE",
                "must differ from OIDC_AUDIENCE",
            ));
        }
        let public_site_url = optional("PUBLIC_SITE_URL");
        let stripe = match (
            optional("STRIPE_SECRET_KEY"),
            optional("STRIPE_WEBHOOK_SECRET"),
        ) {
            (None, None) => None,
            (Some(secret_key), Some(webhook_secret)) => {
                let api_base = optional("STRIPE_API_BASE");
                if api_base.is_some() && environment != Environment::Development {
                    return Err(Invalid("STRIPE_API_BASE", "only allowed in development"));
                }
                let stripe = StripeConfig {
                    secret_key,
                    webhook_secret,
                    api_base: api_base.unwrap_or_else(|| "https://api.stripe.com".into()),
                };
                // Test keys never move money; live keys belong to production only.
                let live = stripe.secret_key.starts_with("sk_live_")
                    || stripe.secret_key.starts_with("rk_live_");
                match environment {
                    Environment::Production if !live => {
                        return Err(Invalid("STRIPE_SECRET_KEY", "production needs a live key"));
                    }
                    Environment::Development | Environment::Staging if !stripe.test_mode() => {
                        return Err(Invalid("STRIPE_SECRET_KEY", "use a test key here"));
                    }
                    _ => {}
                }
                Some(stripe)
            }
            _ => {
                return Err(Invalid(
                    "STRIPE_WEBHOOK_SECRET",
                    "set both Stripe variables or neither",
                ));
            }
        };
        if stripe.is_some() {
            let site = public_site_url.as_deref().and_then(|u| Url::parse(u).ok());
            let safe = site
                .is_some_and(|u| environment == Environment::Development || u.scheme() == "https");
            if !safe {
                return Err(Invalid(
                    "PUBLIC_SITE_URL",
                    "an https URL is required for checkout",
                ));
            }
        }
        let rate_limit_per_minute = match get("RATE_LIMIT_PER_MINUTE") {
            None => 600,
            Some(v) => v.parse().ok().filter(|n| *n > 0).ok_or(Invalid(
                "RATE_LIMIT_PER_MINUTE",
                "expected a positive integer",
            ))?,
        };

        let data_encryption_key = parse_key(&required("DATA_ENCRYPTION_KEY")?).ok_or(Invalid(
            "DATA_ENCRYPTION_KEY",
            "expected 64 hexadecimal characters",
        ))?;
        let asset_dir = match get("ASSET_DIR").filter(|v| !v.trim().is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None if environment == Environment::Development => PathBuf::from("data/assets"),
            None => return Err(Missing("ASSET_DIR")),
        };

        let issuer = Url::parse(&oidc_issuer).map_err(|_| Invalid("OIDC_ISSUER", "not a URL"))?;
        if environment != Environment::Development {
            if issuer.scheme() != "https" || is_loopback(&issuer) {
                return Err(Invalid("OIDC_ISSUER", "must be a non-local https URL"));
            }
            let db = Url::parse(&database_url).map_err(|_| Invalid("DATABASE_URL", "not a URL"))?;
            let verified = db
                .query_pairs()
                .any(|(k, v)| k == "sslmode" && v == "verify-full");
            if !verified {
                return Err(Invalid("DATABASE_URL", "sslmode=verify-full is required"));
            }
            if !require_mfa {
                return Err(Invalid(
                    "REQUIRE_MFA",
                    "cannot be disabled outside development",
                ));
            }
        }

        Ok(Self {
            environment,
            database_url,
            bind,
            public_bind,
            trust_proxy,
            oidc_issuer,
            oidc_audience,
            require_mfa,
            cors_origins,
            rate_limit_per_minute,
            data_encryption_key,
            asset_dir,
            public_oidc_audience,
            public_cors_origins,
            public_site_url,
            stripe,
        })
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(overrides: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let mut vars = std::collections::HashMap::from([
            ("APP_ENV", "production"),
            (
                "DATABASE_URL",
                "postgres://u:p@db.example.com/c?sslmode=verify-full",
            ),
            ("OIDC_ISSUER", "https://id.example.com"),
            ("OIDC_AUDIENCE", "commerce-api"),
            (
                "DATA_ENCRYPTION_KEY",
                "0000000000000000000000000000000000000000000000000000000000000000",
            ),
            ("ASSET_DIR", "/var/lib/commerce/assets"),
        ]);
        vars.extend(overrides.iter().copied());
        Config::from_lookup(|k| vars.get(k).map(|v| v.to_string()))
    }

    #[test]
    fn secure_production_config_is_accepted() {
        let config = load(&[]).unwrap();
        assert!(config.require_mfa);
    }

    #[test]
    fn production_rejects_unsafe_settings() {
        for bad in [
            ("OIDC_ISSUER", "http://id.example.com"),
            ("OIDC_ISSUER", "https://127.0.0.1:8090"),
            ("OIDC_ISSUER", "https://localhost"),
            ("DATABASE_URL", "postgres://u:p@db.example.com/c"),
            (
                "DATABASE_URL",
                "postgres://u:p@db.example.com/c?sslmode=require",
            ),
            ("REQUIRE_MFA", "false"),
            ("CORS_ALLOWED_ORIGINS", "*"),
            ("DATA_ENCRYPTION_KEY", "short"),
            ("ASSET_DIR", ""),
        ] {
            assert!(load(&[bad]).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn stripe_keys_match_the_environment() {
        let with = |key: &'static str| {
            load(&[
                ("STRIPE_SECRET_KEY", key),
                ("STRIPE_WEBHOOK_SECRET", "whsec_x"),
                ("PUBLIC_SITE_URL", "https://www.example.com"),
            ])
        };
        assert!(with("sk_live_x").is_ok());
        assert!(with("sk_test_x").is_err(), "test key in production");
        assert!(load(&[("STRIPE_SECRET_KEY", "sk_live_x")]).is_err());
        assert!(load(&[("PUBLIC_OIDC_AUDIENCE", "commerce-api")]).is_err());
    }

    #[test]
    fn app_env_is_mandatory() {
        assert_eq!(
            load(&[("APP_ENV", "")]).unwrap_err(),
            ConfigError::Missing("APP_ENV")
        );
    }

    #[test]
    fn debug_output_hides_the_database_url() {
        let printed = format!("{:?}", load(&[]).unwrap());
        assert!(!printed.contains("postgres://"));
    }
}
