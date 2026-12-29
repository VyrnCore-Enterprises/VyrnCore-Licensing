//! OAuth 2.0 Authorization Code + PKCE with a loopback redirect (RFC 8252).
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;

const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(B64.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    B64.encode(Sha256::digest(verifier.as_bytes()))
}

/// Returns the code when the request line is our callback with the expected state.
fn read_callback(request: &str, expected_state: &str) -> Option<String> {
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    if value("state")? != expected_state {
        return None;
    }
    value("code")
}

async fn wait_for_code(listener: TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buffer = vec![0u8; 8192];
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await;
        let Ok(Ok(length)) = read else { continue };
        let code = read_callback(&String::from_utf8_lossy(&buffer[..length]), state);
        let (status, text) = match code {
            Some(_) => (
                "200 OK",
                "Accesso ricevuto. Puoi tornare a VyrnCore Commerce.",
            ),
            None => ("404 Not Found", "Richiesta non riconosciuta."),
        };
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        // The login does not depend on the browser receiving this page.
        let _ = stream.write_all(reply.as_bytes()).await;
        if let Some(code) = code {
            return Ok(code);
        }
    }
}

pub async fn sign_in(
    http: &reqwest::Client,
    issuer: &str,
    client_id: &str,
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, String> {
    let fail = |e: reqwest::Error| format!("Provider di identità non raggiungibile: {e}");
    let discovery: Discovery = http
        .get(format!(
            "{}/.well-known/openid-configuration",
            issuer.trim_end_matches('/')
        ))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)?;
    if discovery.issuer != issuer {
        return Err("L'issuer del provider non corrisponde alla configurazione".into());
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let (state, verifier) = (random()?, random()?);
    let mut authorize = Url::parse(&discovery.authorization_endpoint).map_err(|e| e.to_string())?;
    // Only a web page may be handed to the operating system.
    if !matches!(authorize.scheme(), "http" | "https") {
        return Err("Endpoint di autorizzazione non valido".into());
    }
    authorize
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", "openid profile email")
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge(&verifier))
        .append_pair("code_challenge_method", "S256");
    open_browser(authorize.as_str())?;

    let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(listener, &state))
        .await
        .map_err(|_| "Accesso scaduto: riprova".to_string())??;
    let token: TokenResponse = http
        .post(discovery.token_endpoint)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("client_id", client_id),
            ("redirect_uri", &redirect_uri),
            ("code_verifier", &verifier),
        ])
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)?;
    Ok(token.access_token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use commerce_dev_issuer::{DevIssuer, DevUser, router};
    use std::sync::Arc;

    #[test]
    fn callback_needs_the_right_path_and_state() {
        assert_eq!(
            read_callback("GET /callback?code=c&state=s HTTP/1.1", "s").as_deref(),
            Some("c")
        );
        assert_eq!(
            read_callback("GET /callback?code=c&state=x HTTP/1.1", "s"),
            None
        );
        assert_eq!(
            read_callback("GET /other?code=c&state=s HTTP/1.1", "s"),
            None
        );
        assert_eq!(
            read_callback("POST /callback?code=c&state=s HTTP/1.1", "s"),
            None
        );
    }

    #[test]
    fn pkce_challenge_matches_the_rfc_7636_example() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signs_in_against_the_dev_issuer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", listener.local_addr().unwrap());
        let user = DevUser {
            subject: "tester".into(),
            name: "Tester".into(),
        };
        let idp = Arc::new(DevIssuer::new(
            issuer.clone(),
            "commerce-api".into(),
            vec![user],
        ));
        tokio::spawn(async move { axum::serve(listener, router(idp)).await.unwrap() });

        let http = reqwest::Client::new();
        let browser = http.clone();
        // Stands in for the user: picks the test account and follows the redirect.
        let token = sign_in(&http, &issuer, "desktop", move |url| {
            let url = format!("{url}&login_as=tester&mfa=on");
            tokio::spawn(async move { browser.get(url).send().await.unwrap() });
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(token.split('.').count(), 3);
    }
}
