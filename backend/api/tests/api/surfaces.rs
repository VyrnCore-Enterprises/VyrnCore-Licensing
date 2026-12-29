//! Phase 6: what is reachable from outside does not include the Admin API.
use super::*;
use commerce_api::http::{Surface, router_for};

#[tokio::test]
async fn the_public_listener_has_no_admin_routes_and_vice_versa() {
    let app = start(false, 10_000).await;
    let config = Config::from_lookup(|key| {
        Some(
            match key {
                "APP_ENV" => "development",
                "DATABASE_URL" | "OIDC_ISSUER" => "http://127.0.0.1:1",
                "OIDC_AUDIENCE" => "commerce-api",
                "DATA_ENCRYPTION_KEY" => {
                    "1111111111111111111111111111111111111111111111111111111111111111"
                }
                _ => return None,
            }
            .into(),
        )
    })
    .unwrap();
    let state = AppState {
        pool: app.pool.clone(),
        verifier: Arc::new(
            TokenVerifier::new(app.idp.issuer.clone(), "commerce-api".into(), false).unwrap(),
        ),
        cipher: Arc::new(FieldCipher::new(&[0x11; 32])),
        asset_dir: Arc::new(asset_dir(&app.database)),
        integrations: Arc::new(Integrations::from_config(&config).unwrap()),
    };
    let token = app.token(ROOT);
    for (surface, admin, products) in [(Surface::Public, 404, 200), (Surface::Admin, 200, 404)] {
        let base = serve(router_for(state.clone(), &config, surface)).await;
        let status = |path: &str| {
            app.http
                .get(format!("{base}{path}"))
                .bearer_auth(&token)
                .send()
        };
        assert_eq!(
            status("/admin/v1/me").await.unwrap().status().as_u16(),
            admin
        );
        assert_eq!(
            status("/public/v1/products")
                .await
                .unwrap()
                .status()
                .as_u16(),
            products
        );
        assert_eq!(
            status("/health/ready").await.unwrap().status().as_u16(),
            200
        );
    }
    app.close().await;
}
