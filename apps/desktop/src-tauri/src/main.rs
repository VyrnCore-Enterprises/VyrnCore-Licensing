#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Desktop shell. Tokens live here, never in the webview, and only until the app closes.
mod auth;
mod files;

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tauri::State;
use tokio::sync::Mutex;
use url::Url;

struct App {
    api_url: String,
    issuer: String,
    client_id: String,
    http: reqwest::Client,
    token: Mutex<Option<String>>,
}

#[derive(Serialize)]
struct ApiResponse {
    status: u16,
    body: Value,
}

/// Debug builds read the environment and fall back to the local development services.
/// Release builds use only the values present at compile time, and require https.
fn setting(name: &str, baked: Option<&str>, development: &str) -> String {
    if cfg!(debug_assertions) {
        std::env::var(name).unwrap_or_else(|_| baked.unwrap_or(development).to_owned())
    } else {
        baked.unwrap_or_default().to_owned()
    }
}

fn require_secure(url: &str) -> Result<(), String> {
    if cfg!(debug_assertions) || url.starts_with("https://") {
        Ok(())
    } else {
        Err("Applicazione non configurata: manca un indirizzo https".into())
    }
}

/// The webview may only reach the Admin API of the configured server.
fn admin_url(api_url: &str, path: &str) -> Result<Url, String> {
    let base = Url::parse(api_url).map_err(|e| e.to_string())?;
    let url = base.join(path).map_err(|e| e.to_string())?;
    if url.origin() != base.origin() || !url.path().starts_with("/admin/v1/") {
        return Err("Percorso non consentito".into());
    }
    Ok(url)
}

#[tauri::command]
async fn auth_status(app: State<'_, App>) -> Result<bool, String> {
    Ok(app.token.lock().await.is_some())
}

#[tauri::command]
async fn auth_sign_in(app: State<'_, App>) -> Result<(), String> {
    require_secure(&app.issuer)?;
    let token = auth::sign_in(&app.http, &app.issuer, &app.client_id, |url| {
        open::that(url).map_err(|e| format!("Impossibile aprire il browser: {e}"))
    })
    .await?;
    *app.token.lock().await = Some(token);
    Ok(())
}

#[tauri::command]
async fn auth_sign_out(app: State<'_, App>) -> Result<(), String> {
    *app.token.lock().await = None;
    Ok(())
}

#[tauri::command]
async fn api_request(
    app: State<'_, App>,
    method: String,
    path: String,
    body: Option<Value>,
    idempotency_key: Option<String>,
) -> Result<ApiResponse, String> {
    require_secure(&app.api_url)?;
    let method = match method.as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        _ => return Err("Metodo non consentito".into()),
    };
    let url = admin_url(&app.api_url, &path)?;
    let token = app.token.lock().await.clone().ok_or("Accesso richiesto")?;
    let mut request = app.http.request(method, url).bearer_auth(token);
    if let Some(key) = idempotency_key {
        request = request.header("Idempotency-Key", key);
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("API non raggiungibile: {e}"))?;
    let status = response.status().as_u16();
    let body = response.json().await.unwrap_or(Value::Null);
    Ok(ApiResponse { status, body })
}

fn main() {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        // A redirect must never carry the access token elsewhere.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("build HTTP client");
    let app = App {
        api_url: setting(
            "COMMERCE_API_URL",
            option_env!("COMMERCE_API_URL"),
            "http://127.0.0.1:8080",
        ),
        issuer: setting(
            "OIDC_ISSUER",
            option_env!("OIDC_ISSUER"),
            "http://127.0.0.1:8090",
        ),
        client_id: setting(
            "OIDC_CLIENT_ID",
            option_env!("OIDC_CLIENT_ID"),
            "commerce-desktop",
        ),
        http,
        token: Mutex::default(),
    };
    tauri::Builder::default()
        .manage(app)
        .invoke_handler(tauri::generate_handler![
            auth_status,
            auth_sign_in,
            auth_sign_out,
            api_request,
            files::save_file
        ])
        .run(tauri::generate_context!())
        .expect("run VyrnCore Commerce");
}

#[cfg(test)]
mod tests {
    use super::admin_url;

    #[test]
    fn only_admin_paths_on_the_configured_server_are_allowed() {
        let api = "https://api.example.com";
        assert!(admin_url(api, "/admin/v1/me").is_ok());
        for path in [
            "/health/live",
            "/admin/v1/../../secret",
            "/admin/v1/%2e%2e/%2e%2e/secret",
            "https://evil.example/admin/v1/me",
            "//evil.example/admin/v1/me",
        ] {
            assert!(admin_url(api, path).is_err(), "{path}");
        }
    }
}
