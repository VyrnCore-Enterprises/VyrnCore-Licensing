//! Where the application connects and whether it may notify: a small file in the user's
//! configuration folder. Never holds tokens or passwords.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use url::{Host, Url};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Connection {
    pub api_url: String,
    pub issuer: String,
    pub client_id: String,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Saved {
    pub connection: Option<Connection>,
    pub notifications_off: bool,
    pub tray_hint_shown: bool,
}

pub fn load(path: &Path) -> Saved {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn store(path: &PathBuf, saved: &Saved) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| format!("Impossibile salvare: {e}"))
}

/// https anywhere; plain http only when the traffic never leaves this computer.
pub fn require_secure(url: &str) -> Result<(), String> {
    let refused = || Err("Server non configurato: serve un indirizzo https".to_owned());
    let Ok(url) = Url::parse(url) else {
        return refused();
    };
    if !url.username().is_empty() || url.password().is_some() {
        return refused();
    }
    let local = match url.host() {
        Some(Host::Domain(d)) => d == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    match url.scheme() {
        "https" => Ok(()),
        "http" if local => Ok(()),
        _ => refused(),
    }
}

#[cfg(test)]
mod tests {
    use super::require_secure;

    #[test]
    fn plain_http_is_only_for_this_computer() {
        for url in [
            "https://api.example.com",
            "http://127.0.0.1:8080",
            "http://localhost:8090",
        ] {
            assert!(require_secure(url).is_ok(), "{url}");
        }
        for url in [
            "",
            "http://api.example.com",
            "http://192.168.1.10",
            "ftp://localhost",
            "http://127.0.0.1@evil.example",
            "https://user:pw@example.com",
        ] {
            assert!(require_secure(url).is_err(), "{url}");
        }
    }
}
