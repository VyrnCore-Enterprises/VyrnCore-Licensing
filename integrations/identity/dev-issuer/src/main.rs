use commerce_dev_issuer::{DevIssuer, DevUser, router};
use std::sync::Arc;

const PORT: u16 = 8090;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("APP_ENV").as_deref() != Ok("development") {
        return Err("dev-issuer only runs with APP_ENV=development".into());
    }
    let users: Vec<DevUser> =
        serde_json::from_str(include_str!("../../../../database/seeds/dev-users.json"))?;
    let audience = std::env::var("OIDC_AUDIENCE").unwrap_or_else(|_| "commerce-api".into());
    let issuer = Arc::new(DevIssuer::new(
        format!("http://127.0.0.1:{PORT}"),
        audience,
        users,
    ));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await?;
    println!("DEVELOPMENT ONLY identity provider on {}", issuer.issuer);
    axum::serve(listener, router(issuer)).await?;
    Ok(())
}
