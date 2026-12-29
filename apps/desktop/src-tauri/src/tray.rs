//! The icon near the clock. Closing the window leaves the application there, so that
//! notifications keep arriving; "Esci" ends every process of the application.
use crate::App;
use std::time::Duration;
use tauri::{
    AppHandle, Manager, WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

const PAGES: [(&str, &str); 7] = [
    ("/dashboard", "Dashboard"),
    ("/orders", "Ordini"),
    ("/orders/new", "Crea ordine"),
    ("/payments", "Pagamenti"),
    ("/customers", "Clienti"),
    ("/licenses", "Licenze"),
    ("/account", "Informazioni e aggiornamenti"),
];

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Only the fixed routes above reach the script.
fn open_page(app: &AppHandle, route: &str) {
    show_window(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!("window.location.hash = '#{route}'"));
    }
}

pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if app.state::<App>().saved().notifications_off {
        return;
    }
    let cut = |text: &str| text.chars().take(200).collect::<String>();
    let _ = app
        .notification()
        .builder()
        .title(cut(title))
        .body(cut(body))
        .show();
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<App>();
    let open = MenuItem::with_id(app, "open", "Apri VyrnCore Commerce", true, None::<&str>)?;
    let server = MenuItem::with_id(app, "server", "Server: verifica…", false, None::<&str>)?;
    let notifications = CheckMenuItem::with_id(
        app,
        "notifications",
        "Notifiche di Windows",
        true,
        !state.saved().notifications_off,
        None::<&str>,
    )?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Avvia con Windows",
        true,
        app.autolaunch().is_enabled().unwrap_or(false),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Esci e chiudi tutto", true, None::<&str>)?;
    let menu = Menu::new(app)?;
    menu.append(&open)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for (route, label) in PAGES {
        menu.append(&MenuItem::with_id(app, route, label, true, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&server)?;
    menu.append(&notifications)?;
    menu.append(&autostart)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&quit)?;

    let checkbox = notifications.clone();
    let startup = autostart.clone();
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("VyrnCore Commerce")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            "notifications" => {
                let off = !checkbox.is_checked().unwrap_or(true);
                app.state::<App>().update(|s| s.notifications_off = off);
            }
            "autostart" => {
                let launcher = app.autolaunch();
                let changed = if startup.is_checked().unwrap_or(false) {
                    launcher.enable()
                } else {
                    launcher.disable()
                };
                if changed.is_err() {
                    notify(
                        app,
                        "Avvio con Windows",
                        "Impossibile cambiare l’impostazione.",
                    );
                }
                // The tick always tells the truth.
                let _ = startup.set_checked(launcher.is_enabled().unwrap_or(false));
            }
            route if PAGES.iter().any(|(r, _)| *r == route) => open_page(app, route),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let reachable = handle.state::<App>().server_reachable().await;
            let text = if reachable {
                "Server: collegato"
            } else {
                "Server: non raggiungibile"
            };
            let _ = server.set_text(text);
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
    Ok(())
}

/// The close button hides the window; the first time, say where it went.
pub fn keep_running(window: &tauri::Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        let _ = window.hide();
        let app = window.app_handle();
        let state = app.state::<App>();
        if !state.saved().tray_hint_shown {
            notify(
                app,
                "VyrnCore Commerce è ancora attivo",
                "Lo trovi nell’area di notifica. Per chiuderlo: tasto destro, Esci e chiudi tutto.",
            );
            state.update(|s| s.tray_hint_shown = true);
        }
    }
}
