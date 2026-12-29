//! API tests against a real PostgreSQL and a real (in-process) OIDC provider.
//! Each test gets its own database, and the server runs as the restricted app role.
#[path = "api/analytics.rs"]
mod analytics;
#[path = "api/commerce.rs"]
mod commerce;
#[path = "api/engine.rs"]
mod engine;
#[path = "api/surfaces.rs"]
mod surfaces;
#[path = "api/website.rs"]
mod website;

use axum::Router;
use commerce_api::{
    bootstrap,
    http::{AppState, router},
    modules::integrations::Integrations,
};
use commerce_dev_issuer::{DevIssuer, unix_now};
use commerce_platform::{
    auth::TokenVerifier, config::Config, db, rbac::Permission, secrets::FieldCipher,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use std::{net::SocketAddr, sync::Arc};

const ROOT: &str = "root-subject";

struct TestApp {
    base: String,
    idp: Arc<DevIssuer>,
    pool: PgPool,
    owner: PgPool,
    http: reqwest::Client,
    database: String,
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{address}")
}

fn required(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} is not set; see docs/TESTING.md"))
}

fn with_database(url: &str, database: &str) -> String {
    let (server, _) = url.rsplit_once('/').expect("database URL with a path");
    format!("{server}/{database}")
}

fn asset_dir(database: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(database)
}

async fn start(require_mfa: bool, rate_limit: u32) -> TestApp {
    start_with(require_mfa, rate_limit, &[]).await
}

/// Like `start`, with extra configuration variables.
async fn start_with(require_mfa: bool, rate_limit: u32, extra: &[(&str, String)]) -> TestApp {
    let owner_url = required("TEST_OWNER_DATABASE_URL");
    let app_url = required("TEST_APP_DATABASE_URL");
    let database = format!("commerce_test_{}", uuid::Uuid::new_v4().simple());

    let maintenance = db::connect(&owner_url).await.expect("connect as owner");
    sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {database}")))
        .execute(&maintenance)
        .await
        .expect("create test database");
    let owner = db::connect(&with_database(&owner_url, &database))
        .await
        .unwrap();
    db::MIGRATOR.run(&owner).await.expect("migrate");
    let pool = db::connect(&with_database(&app_url, &database))
        .await
        .unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer_url = format!("http://{}", listener.local_addr().unwrap());
    let idp = Arc::new(DevIssuer::new(
        issuer_url.clone(),
        "commerce-api".into(),
        vec![],
    ));
    let idp_router = commerce_dev_issuer::router(idp.clone());
    tokio::spawn(async move { axum::serve(listener, idp_router).await.unwrap() });

    let limit = rate_limit.to_string();
    let mfa = require_mfa.to_string();
    let config = Config::from_lookup(|key| {
        if let Some((_, value)) = extra.iter().find(|(name, _)| *name == key) {
            return Some(value.clone());
        }
        Some(match key {
            "APP_ENV" => "development".into(),
            "DATABASE_URL" => app_url.clone(),
            "OIDC_ISSUER" => issuer_url.clone(),
            "OIDC_AUDIENCE" => "commerce-api".into(),
            "REQUIRE_MFA" => mfa.clone(),
            "RATE_LIMIT_PER_MINUTE" => limit.clone(),
            "DATA_ENCRYPTION_KEY" => "11".repeat(32),
            _ => return None,
        })
    })
    .unwrap();
    let verifier =
        TokenVerifier::new(issuer_url.clone(), "commerce-api".into(), require_mfa).unwrap();
    let base = serve(router(
        AppState {
            pool: pool.clone(),
            verifier: Arc::new(verifier),
            cipher: Arc::new(FieldCipher::new(&config.data_encryption_key)),
            asset_dir: Arc::new(asset_dir(&database)),
            integrations: Arc::new(Integrations::from_config(&config).unwrap()),
        },
        &config,
    ))
    .await;

    std::fs::create_dir_all(asset_dir(&database)).unwrap();

    bootstrap::first_super_admin(&pool, &issuer_url, ROOT, "root@example.test", "Root")
        .await
        .expect("bootstrap");

    TestApp {
        base,
        idp,
        pool,
        owner,
        http: reqwest::Client::new(),
        database,
    }
}

impl TestApp {
    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = self.http.request(method, format!("{}{path}", self.base));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let body = response.json().await.unwrap_or(Value::Null);
        (status, body)
    }

    fn token(&self, subject: &str) -> String {
        self.idp.access_token(subject, true)
    }

    async fn get(&self, subject: &str, path: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, Some(&self.token(subject)), None)
            .await
    }

    /// Creates a user as the root administrator and returns its id.
    async fn user(&self, subject: &str, roles: &[&str]) -> String {
        let body = json!({
            "display_name": subject, "email": format!("{subject}@example.test"),
            "subject": subject, "roles": roles,
        });
        let (status, body) = self
            .call(
                Method::POST,
                "/admin/v1/users",
                Some(&self.token(ROOT)),
                Some(body),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["id"].as_str().unwrap().to_owned()
    }

    async fn close(self) {
        let _ = std::fs::remove_dir_all(asset_dir(&self.database));
        self.pool.close().await;
        self.owner.close().await;
        let maintenance = db::connect(&required("TEST_OWNER_DATABASE_URL"))
            .await
            .unwrap();
        // FORCE cannot end an autovacuum worker passing through; it leaves on its own.
        let drop = format!("DROP DATABASE {} WITH (FORCE)", self.database);
        for attempt in 1.. {
            match sqlx::query(AssertSqlSafe(drop.clone()))
                .execute(&maintenance)
                .await
            {
                Ok(_) => break,
                Err(error) if attempt == 10 => panic!("{drop}: {error}"),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
            }
        }
    }
}

#[tokio::test]
async fn rejects_missing_forged_and_wrong_tokens() {
    let app = start(false, 1000).await;
    let now = unix_now();
    let claims =
        |iss: &str, aud: &str, exp: u64| json!({ "iss": iss, "aud": aud, "sub": ROOT, "exp": exp });
    let issuer = app.idp.issuer.clone();
    let stranger = DevIssuer::new(issuer.clone(), "commerce-api".into(), vec![]);

    let bad = [
        None,
        Some("not-a-token".to_owned()),
        Some(stranger.access_token(ROOT, true)),
        Some(app.idp.sign(&claims(&issuer, "another-api", now + 600))),
        Some(
            app.idp
                .sign(&claims("https://evil.example", "commerce-api", now + 600)),
        ),
        Some(app.idp.sign(&claims(&issuer, "commerce-api", now - 600))),
    ];
    for token in bad {
        let (status, _) = app
            .call(Method::GET, "/admin/v1/me", token.as_deref(), None)
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{token:?}");
    }
    let (status, me) = app.get(ROOT, "/admin/v1/me").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["roles"], json!(["super_admin"]));
    app.close().await;
}

#[tokio::test]
async fn enforces_mfa_and_provisioning() {
    let app = start(true, 1000).await;
    let weak = app.idp.access_token(ROOT, false);
    let (status, body) = app
        .call(Method::GET, "/admin/v1/me", Some(&weak), None)
        .await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("mfa_required"))
    );

    let (status, body) = app.get("unknown-person", "/admin/v1/me").await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("identity_not_provisioned"))
    );
    app.close().await;
}

#[tokio::test]
async fn permissions_are_enforced_on_the_server() {
    let app = start(false, 1000).await;
    app.user("reader", &["read_only"]).await;
    app.user("admin", &["commerce_admin"]).await;

    let (status, settings) = app.get("reader", "/admin/v1/settings").await;
    assert_eq!(status, StatusCode::OK);
    let token = app.token("reader");
    let (status, _) = app
        .call(
            Method::PUT,
            "/admin/v1/settings",
            Some(&token),
            Some(settings),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for path in ["/admin/v1/users", "/admin/v1/audit-logs"] {
        assert_eq!(
            app.get("reader", path).await.0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }

    let new_user =
        json!({ "display_name": "X", "email": "x@example.test", "subject": "x", "roles": [] });
    let token = app.token("admin");
    let (status, _) = app
        .call(
            Method::POST,
            "/admin/v1/users",
            Some(&token),
            Some(new_user),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "only users.manage may create users"
    );
    app.close().await;
}

#[tokio::test]
async fn disabled_users_lose_access_and_nobody_edits_themselves() {
    let app = start(false, 1000).await;
    let reader = app.user("reader", &["read_only"]).await;
    let root_token = app.token(ROOT);
    let (_, me) = app.get(ROOT, "/admin/v1/me").await;
    let own = format!("/admin/v1/users/{}/roles", me["id"].as_str().unwrap());
    let (status, body) = app
        .call(
            Method::PUT,
            &own,
            Some(&root_token),
            Some(json!({ "roles": [] })),
        )
        .await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("self_modification"))
    );

    let path = format!("/admin/v1/users/{reader}/status");
    let (status, _) = app
        .call(
            Method::PUT,
            &path,
            Some(&root_token),
            Some(json!({ "status": "disabled" })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.get("reader", "/admin/v1/me").await.0,
        StatusCode::FORBIDDEN
    );
    app.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_demotions_never_remove_the_last_super_admin() {
    let app = start(false, 1000).await;
    let second = app.user("second", &["super_admin"]).await;
    let (_, me) = app.get(ROOT, "/admin/v1/me").await;
    let first = me["id"].as_str().unwrap().to_owned();

    let demote = |actor: &str, target: &str| {
        let token = app.token(actor);
        let path = format!("/admin/v1/users/{target}/roles");
        let app = &app;
        async move {
            app.call(
                Method::PUT,
                &path,
                Some(&token),
                Some(json!({ "roles": ["read_only"] })),
            )
            .await
            .0
        }
    };
    let (a, b) = tokio::join!(demote(ROOT, &second), demote("second", &first));
    assert_eq!(
        [a, b]
            .iter()
            .filter(|s| **s == StatusCode::NO_CONTENT)
            .count(),
        1,
        "{a} {b}"
    );
    let admins: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM commerce.user_roles WHERE role_key = 'super_admin'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(admins, 1);
    app.close().await;
}

#[tokio::test]
async fn settings_are_validated_versioned_and_audited() {
    let app = start(false, 1000).await;
    let token = app.token(ROOT);
    let (_, mut settings) = app.get(ROOT, "/admin/v1/settings").await;
    settings["legal_name"] = json!("Esempio S.r.l.");
    settings["default_vat_rate"] = json!("10.5");

    let mut invalid = settings.clone();
    invalid["default_vat_rate"] = json!("101");
    let (status, _) = app
        .call(
            Method::PUT,
            "/admin/v1/settings",
            Some(&token),
            Some(invalid),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, saved) = app
        .call(
            Method::PUT,
            "/admin/v1/settings",
            Some(&token),
            Some(settings.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["default_vat_rate"], json!("10.5000"));

    let (status, body) = app
        .call(
            Method::PUT,
            "/admin/v1/settings",
            Some(&token),
            Some(settings),
        )
        .await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::CONFLICT, &json!("stale_version"))
    );

    let (_, log) = app.get(ROOT, "/admin/v1/audit-logs").await;
    assert_eq!(log[0]["action"], json!("settings.update"));
    assert_eq!(log[0]["actor_name"], json!("Root"));
    app.close().await;
}

#[tokio::test]
async fn the_data_key_can_be_rotated_all_or_nothing() {
    use commerce_api::rotate;
    let app = start(false, 1000).await;
    let id = uuid::Uuid::new_v4();
    let old = FieldCipher::new(&[0x11; 32]);
    let new = FieldCipher::new(&[0x22; 32]);
    let sealed = old.encrypt("RSSMRA80A01H501U", id.as_bytes()).unwrap();
    sqlx::query(
        "INSERT INTO commerce.customers (id, kind, name, tax_code_enc) VALUES ($1, 'person', 'R', $2)",
    )
    .bind(id)
    .bind(&sealed)
    .execute(&app.owner)
    .await
    .unwrap();
    let stored = || async {
        sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT tax_code_enc FROM commerce.customers WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&app.owner)
        .await
        .unwrap()
    };

    // A wrong current key changes nothing.
    assert!(rotate::data_key(&app.owner, &new, &old).await.is_err());
    assert_eq!(stored().await, sealed);

    let done = rotate::data_key(&app.owner, &old, &new).await.unwrap();
    assert_eq!(done.customers, 1);
    assert_eq!(
        new.decrypt(stored().await.as_slice(), id.as_bytes())
            .unwrap(),
        "RSSMRA80A01H501U"
    );
    app.close().await;
}

#[tokio::test]
async fn audit_log_cannot_be_rewritten_even_by_the_owner() {
    let app = start(false, 1000).await;
    for statement in [
        "UPDATE commerce.audit_logs SET action = 'x'",
        "DELETE FROM commerce.audit_logs",
        "TRUNCATE commerce.audit_logs",
    ] {
        assert!(
            sqlx::query(statement).execute(&app.pool).await.is_err(),
            "app: {statement}"
        );
        assert!(
            sqlx::query(statement).execute(&app.owner).await.is_err(),
            "owner: {statement}"
        );
    }
    app.close().await;
}

#[tokio::test]
async fn rust_permissions_match_the_database() {
    let app = start(false, 1000).await;
    let mut stored: Vec<String> = sqlx::query_scalar("SELECT key FROM commerce.permissions")
        .fetch_all(&app.pool)
        .await
        .unwrap();
    let mut known: Vec<&str> = Permission::ALL.iter().map(|p| p.key()).collect();
    stored.sort();
    known.sort();
    assert_eq!(stored, known);
    app.close().await;
}

#[tokio::test]
async fn sql_in_input_is_stored_as_plain_text_and_limits_apply() {
    let app = start(false, 1000).await;
    let token = app.token(ROOT);
    let hostile = "'); DROP TABLE commerce.users; --";
    let body =
        json!({ "display_name": hostile, "email": "h@example.test", "subject": "h", "roles": [] });
    let (status, _) = app
        .call(Method::POST, "/admin/v1/users", Some(&token), Some(body))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, users) = app.get(ROOT, "/admin/v1/users").await;
    assert!(
        users
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["display_name"] == hostile)
    );

    let huge = json!({ "display_name": "a".repeat(100_000), "email": "b@example.test", "subject": "b", "roles": [] });
    let (status, _) = app
        .call(Method::POST, "/admin/v1/users", Some(&token), Some(huge))
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    app.close().await;
}

#[tokio::test]
async fn requests_are_rate_limited() {
    let app = start(false, 3).await;
    let mut last = StatusCode::OK;
    for _ in 0..5 {
        last = app.call(Method::GET, "/health/live", None, None).await.0;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    app.close().await;
}

#[tokio::test]
async fn openapi_document_requires_a_user_and_lists_the_routes() {
    let app = start(false, 1000).await;
    let (status, _) = app
        .call(Method::GET, "/admin/v1/openapi.json", None, None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, document) = app.get(ROOT, "/admin/v1/openapi.json").await;
    assert_eq!(status, StatusCode::OK);
    for path in [
        "/admin/v1/me",
        "/admin/v1/users",
        "/admin/v1/settings",
        "/admin/v1/audit-logs",
    ] {
        assert!(document["paths"][path].is_object(), "{path}");
    }
    app.close().await;
}
