use super::*;

async fn spawn() -> (String, reqwest::Client) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let user = DevUser {
        subject: "tester".into(),
        name: "Tester".into(),
    };
    let idp = Arc::new(DevIssuer::new(
        base.clone(),
        "commerce-api".into(),
        vec![user],
    ));
    tokio::spawn(async move { axum::serve(listener, router(idp)).await.unwrap() });
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    (base, client)
}

async fn authorize(base: &str, http: &reqwest::Client, verifier: &str) -> String {
    let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
    let response = http
        .get(format!("{base}/authorize"))
        .query(&[
            ("response_type", "code"),
            ("client_id", "desktop"),
            ("redirect_uri", "http://127.0.0.1:5999/callback"),
            ("state", "s"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("login_as", "tester"),
        ])
        .send()
        .await
        .unwrap();
    let location = response.headers()["location"].to_str().unwrap();
    url::Url::parse(location)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned()
}

async fn exchange(base: &str, http: &reqwest::Client, code: &str, verifier: &str) -> u16 {
    http.post(format!("{base}/token"))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", "desktop"),
            ("redirect_uri", "http://127.0.0.1:5999/callback"),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn codes_need_the_right_verifier_and_work_once() {
    let (base, http) = spawn().await;
    let code = authorize(&base, &http, "right").await;
    assert_eq!(exchange(&base, &http, &code, "wrong").await, 400);
    assert_eq!(
        exchange(&base, &http, &code, "right").await,
        400,
        "code already burnt"
    );
    let code = authorize(&base, &http, "right").await;
    assert_eq!(exchange(&base, &http, &code, "right").await, 200);
    assert_eq!(exchange(&base, &http, &code, "right").await, 400);
}

#[test]
fn only_loopback_redirects_are_accepted() {
    assert!(is_loopback_redirect("http://127.0.0.1:1234/callback"));
    assert!(!is_loopback_redirect("https://evil.example/callback"));
    assert!(!is_loopback_redirect("http://127.0.0.1.evil.example/"));
}
