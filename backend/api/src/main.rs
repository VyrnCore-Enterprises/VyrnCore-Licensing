use commerce_api::{
    bootstrap,
    http::{AppState, Surface, router_for},
    modules::{
        contracts,
        integrations::{Integrations, outbound},
        subscriptions,
    },
    rotate,
};
use commerce_platform::{
    auth::TokenVerifier,
    config::Config,
    db,
    secrets::{FieldCipher, parse_key},
};
use std::{net::SocketAddr, sync::Arc};

const USAGE: &str = "usage: commerce-api [serve | migrate | healthcheck | rotate-data-key | bootstrap-admin <subject> <email> <name>]";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["serve"] => serve().await,
        ["migrate"] => {
            // Migrations use the schema owner; the server never holds these credentials.
            let url = std::env::var("MIGRATION_DATABASE_URL")?;
            db::MIGRATOR.run(&db::connect(&url).await?).await?;
            println!("migrations applied");
            Ok(())
        }
        // For the container: the image carries no HTTP client.
        ["healthcheck"] => {
            let bind: SocketAddr = std::env::var("ADMIN_BIND")
                .unwrap_or_else(|_| "127.0.0.1:8080".into())
                .parse()?;
            reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(3))
                .build()?
                .get(format!("http://127.0.0.1:{}/health/ready", bind.port()))
                .send()
                .await?
                .error_for_status()?;
            Ok(())
        }
        // With the server stopped. Keys come from the environment, never from arguments.
        ["rotate-data-key"] => {
            let cipher = |name: &str| -> Result<FieldCipher, String> {
                let value = std::env::var(name).map_err(|_| format!("{name} is missing"))?;
                let key = parse_key(&value).ok_or(format!("{name}: expected 64 hex characters"))?;
                Ok(FieldCipher::new(&key))
            };
            let old = cipher("DATA_ENCRYPTION_KEY")?;
            let new = cipher("NEW_DATA_ENCRYPTION_KEY")?;
            let owner = db::connect(&std::env::var("MIGRATION_DATABASE_URL")?).await?;
            let done = rotate::data_key(&owner, &old, &new).await?;
            println!(
                "re-encrypted: {} customers, {} webhook endpoints. Now set DATA_ENCRYPTION_KEY to the new key.",
                done.customers, done.webhook_endpoints
            );
            Ok(())
        }
        ["bootstrap-admin", subject, email, name] => {
            let config = Config::from_env()?;
            let pool = db::connect(&config.database_url).await?;
            bootstrap::first_super_admin(&pool, &config.oidc_issuer, subject, email, name)
                .await
                .map_err(|e| format!("bootstrap failed: {e:?}"))?;
            println!("super administrator created");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;
    let verifier = TokenVerifier::new(
        config.oidc_issuer.clone(),
        config.oidc_audience.clone(),
        config.require_mfa,
    )?;
    std::fs::create_dir_all(&config.asset_dir)?;
    let state = AppState {
        pool,
        verifier: Arc::new(verifier),
        cipher: Arc::new(FieldCipher::new(&config.data_encryption_key)),
        asset_dir: Arc::new(config.asset_dir.clone()),
        integrations: Arc::new(Integrations::from_config(&config)?),
    };
    let (events_pool, events_cipher) = (state.pool.clone(), state.cipher.clone());
    let development = state.integrations.development;
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(15));
        loop {
            every.tick().await;
            if let Err(error) =
                outbound::deliver_due(&events_pool, &events_cipher, development).await
            {
                tracing::error!(%error, "webhook delivery failed");
            }
        }
    });
    let billing_pool = state.pool.clone();
    tokio::spawn(async move {
        // Renewals and expiries. The first tick is immediate.
        let mut every = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            every.tick().await;
            match subscriptions::run_billing(&billing_pool).await {
                Ok(run) => tracing::info!(?run, "billing run"),
                Err(error) => tracing::error!(%error, "billing run failed"),
            }
            if let Err(error) = contracts::renew_due(&billing_pool).await {
                tracing::error!(%error, "contract renewal failed");
            }
        }
    });
    tracing::info!(?config, "starting");
    let surface = match config.public_bind {
        Some(_) => Surface::Admin,
        None => Surface::All,
    };
    let admin = listen(
        config.bind,
        router_for(state.clone(), &config, surface),
        "admin",
    );
    match config.public_bind {
        Some(bind) => {
            let public = listen(bind, router_for(state, &config, Surface::Public), "public");
            tokio::try_join!(admin, public)?;
        }
        None => admin.await?,
    }
    Ok(())
}

async fn listen(bind: SocketAddr, app: axum::Router, name: &str) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind, "{name} listener ready");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stop_requested())
    .await
}

/// Ctrl-C, or the SIGTERM that container runtimes send.
async fn stop_requested() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = terminate.recv() => {}
                }
                return;
            }
            Err(error) => tracing::warn!(%error, "cannot listen for SIGTERM"),
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
