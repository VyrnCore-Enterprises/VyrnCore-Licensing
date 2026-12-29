//! Updates from the project's GitHub releases. Each package is checked against the public
//! key in tauri.conf.json before it runs, whatever the server answers.
use crate::{App, tray};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

async fn check(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let fail = |e: tauri_plugin_updater::Error| format!("Aggiornamento non disponibile: {e}");
    app.updater().map_err(fail)?.check().await.map_err(fail)
}

/// Downloads, installs and starts the new version. On Windows the installer ends this one.
async fn apply(app: &AppHandle, update: tauri_plugin_updater::Update) -> Result<(), String> {
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Aggiornamento non riuscito: {e}"))?;
    app.restart()
}

#[tauri::command]
pub async fn update_available(app: AppHandle) -> Result<Option<String>, String> {
    Ok(check(&app).await?.map(|u| u.version))
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    match check(&app).await? {
        Some(update) => apply(&app, update).await,
        None => Ok(()),
    }
}

/// At start, before anyone has signed in, an update installs by itself: there is no work to
/// lose. Later ones are only announced, and the user chooses when.
pub fn watch(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut at_start = true;
        let mut announced = String::new();
        loop {
            if let Ok(Some(update)) = check(&app).await {
                let signed_out = app.state::<App>().token.lock().await.is_none();
                let version = update.version.clone();
                // A failed installation falls back to announcing it.
                let failed = !(at_start && signed_out) || apply(&app, update).await.is_err();
                if failed && announced != version {
                    tray::notify(
                        &app,
                        "Aggiornamento disponibile",
                        &format!("VyrnCore Commerce {version}: apri l’app per installarlo."),
                    );
                    announced = version;
                }
            }
            at_start = false;
            tokio::time::sleep(EVERY).await;
        }
    });
}
