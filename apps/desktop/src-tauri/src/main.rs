#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Desktop shell. Tokens live here, never in the webview, and only until the app closes.
mod auth;
mod files;
mod settings;
mod tray;
mod updates;

use serde::Serialize;
use serde_json::Value;
use settings::{Connection, Saved, require_secure};
use std::{path::PathBuf, sync::RwLock, time::Duration};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_window_state::StateFlags;
use tokio::sync::Mutex;
use url::Url;

struct App {
    /// Used until the user saves their own.
    built_in: Connection,
    saved: RwLock<Saved>,
    file: RwLock<PathBuf>,
    http: reqwest::Client,
    token: Mutex<Option<String>>,
}

impl App {
    fn saved(&self) -> std::sync::RwLockReadGuard<'_, Saved> {
        self.saved.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the preferences and writes them; a failed write only loses the preference.
    fn update(&self, change: impl FnOnce(&mut Saved)) {
        let mut saved = self.saved.write().unwrap_or_else(|e| e.into_inner());
        change(&mut saved);
        let file = self.file.read().unwrap_or_else(|e| e.into_inner());
        let _ = settings::store(&file, &saved);
    }

    fn connection(&self) -> Connection {
        self.saved()
            .connection
            .clone()
            .unwrap_or_else(|| self.built_in.clone())
    }

    async fn server_reachable(&self) -> bool {
        let base = self.connection().api_url;
        if require_secure(&base).is_err() {
            return false;
        }
        let url = format!("{}/health/ready", base.trim_end_matches('/'));
        matches!(
            self.http.get(url).timeout(Duration::from_secs(4)).send().await,
            Ok(response) if response.status().is_success()
        )
    }
}

#[derive(Serialize)]
struct ApiResponse {
    status: u16,
    body: Value,
}

/// Debug builds read the environment and fall back to the local development services.
/// Release builds start from the values present at compile time, if any.
fn setting(name: &str, baked: Option<&str>, development: &str) -> String {
    if cfg!(debug_assertions) {
        std::env::var(name).unwrap_or_else(|_| baked.unwrap_or(development).to_owned())
    } else {
        baked.unwrap_or_default().to_owned()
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
    let connection = app.connection();
    require_secure(&connection.issuer)?;
    let token = auth::sign_in(
        &app.http,
        &connection.issuer,
        &connection.client_id,
        |url| open::that(url).map_err(|e| format!("Impossibile aprire il browser: {e}")),
    )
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
    let api_url = app.connection().api_url;
    require_secure(&api_url)?;
    let method = match method.as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        _ => return Err("Metodo non consentito".into()),
    };
    let url = admin_url(&api_url, &path)?;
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

/// Command line argument that closes the application.
const QUIT: &str = "--quit";
/// Passed when Windows starts the application at sign-in: it stays in the notification area.
const HIDDEN: &str = "--hidden";

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
    tray::notify(&app, &title, &body);
}

#[tauri::command]
async fn server_status(app: State<'_, App>) -> Result<bool, String> {
    Ok(app.server_reachable().await)
}

#[tauri::command]
fn set_theme(app: AppHandle, theme: Option<String>) {
    app.set_theme(match theme.as_deref() {
        Some("light") => Some(tauri::Theme::Light),
        Some("dark") => Some(tauri::Theme::Dark),
        _ => None,
    });
}

#[tauri::command]
fn get_connection(app: State<'_, App>) -> Connection {
    app.connection()
}

#[tauri::command]
async fn set_connection(app: State<'_, App>, connection: Connection) -> Result<(), String> {
    // A token belongs to the server that issued it.
    if app.token.lock().await.is_some() {
        return Err("Esci prima di cambiare server".into());
    }
    require_secure(&connection.api_url)?;
    require_secure(&connection.issuer)?;
    if connection.client_id.trim().is_empty() {
        return Err("Manca l’identificativo dell’applicazione".into());
    }
    app.update(|s| s.connection = Some(connection));
    Ok(())
}

fn main() {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        // A redirect must never carry the access token elsewhere.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("build HTTP client");
    let app = App {
        built_in: Connection {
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
        },
        saved: RwLock::default(),
        file: RwLock::default(),
        http,
        token: Mutex::default(),
    };
    tauri::Builder::default()
        // Must come first: a second start brings the running one forward instead.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // The uninstaller asks the running application to close.
            if args.iter().any(|a| a == QUIT) {
                app.exit(0);
            } else {
                tray::show_window(app);
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
        // Size and position only: whether the window shows is decided below.
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::all() - StateFlags::VISIBLE)
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(app)
        .setup(|handle| {
            // Asked to close, but nothing was running.
            if std::env::args().any(|a| a == QUIT) {
                std::process::exit(0);
            }
            let file = handle.path().app_config_dir()?.join("settings.json");
            let state = handle.state::<App>();
            *state.saved.write().unwrap_or_else(|e| e.into_inner()) = settings::load(&file);
            *state.file.write().unwrap_or_else(|e| e.into_inner()) = file;
            tray::create(handle.handle())?;
            if !std::env::args().any(|a| a == HIDDEN) {
                tray::show_window(handle.handle());
            }
            updates::watch(handle.handle().clone());
            Ok(())
        })
        .on_window_event(tray::keep_running)
        .invoke_handler(tauri::generate_handler![
            auth_status,
            auth_sign_in,
            auth_sign_out,
            api_request,
            notify,
            server_status,
            get_connection,
            set_theme,
            set_connection,
            updates::update_available,
            updates::install_update,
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
