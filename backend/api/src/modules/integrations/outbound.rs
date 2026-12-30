//! Delivery of queued events to the website, signed and retried.
use super::signature;
use chrono::{DateTime, Utc};
use commerce_platform::secrets::FieldCipher;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};
use url::{Host, Url};
use uuid::Uuid;

/// About a day of retries with the backoff below.
const MAX_ATTEMPTS: i32 = 12;

/// Whether the address is not a public one: our own network, or nothing reachable.
fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                // "This network", carrier-grade NAT, multicast, reserved and broadcast.
                || a == 0
                || (a == 100 && (64..128).contains(&b))
                || a >= 224
        }
        IpAddr::V6(ip) => {
            // NAT64 and 6to4 addresses lead to the IPv4 address inside them.
            let s = ip.segments();
            let embedded = |high: u16, low: u16| {
                private(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)).into())
            };
            ip.to_ipv4_mapped().is_some_and(|v4| private(v4.into()))
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && embedded(s[6], s[7]))
                || (s[0] == 0x2002 && embedded(s[1], s[2]))
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
    }
}

/// https to a public host; plain http and local addresses only in development.
/// What a name resolves to is checked again when sending.
pub fn acceptable_url(url: &str, development: bool) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    if development {
        return matches!(url.scheme(), "http" | "https");
    }
    url.scheme() == "https"
        && match url.host() {
            Some(Host::Domain(d)) => d != "localhost" && !d.ends_with(".localhost"),
            Some(Host::Ipv4(ip)) => !private(ip.into()),
            Some(Host::Ipv6(ip)) => !private(ip.into()),
            None => false,
        }
}

#[derive(sqlx::FromRow)]
struct Due {
    id: Uuid,
    endpoint_id: Uuid,
    url: String,
    secret_enc: Vec<u8>,
    event_type: String,
    payload: Value,
    created_at: DateTime<Utc>,
    attempts: i32,
}

/// Sends what is due; returns how many were delivered. Safe with several servers.
pub async fn deliver_due(
    pool: &PgPool,
    cipher: &FieldCipher,
    development: bool,
) -> Result<usize, sqlx::Error> {
    // Claiming moves the next attempt forward, so a crash only delays a delivery.
    let due: Vec<Due> = sqlx::query_as(
        "WITH claimed AS (
             SELECT d.id FROM commerce.webhook_deliveries d
               JOIN commerce.webhook_endpoints e ON e.id = d.endpoint_id AND e.active
              WHERE d.delivered_at IS NULL AND d.next_attempt_at <= now()
              ORDER BY d.next_attempt_at LIMIT 20
              FOR UPDATE OF d SKIP LOCKED)
         UPDATE commerce.webhook_deliveries d
            SET attempts = d.attempts + 1, next_attempt_at = now() + interval '5 minutes'
           FROM claimed, commerce.webhook_endpoints e
          WHERE d.id = claimed.id AND e.id = d.endpoint_id
         RETURNING d.id, d.endpoint_id, e.url, e.secret_enc, d.event_type, d.payload,
                   d.created_at, d.attempts",
    )
    .fetch_all(pool)
    .await?;
    let mut delivered = 0;
    for event in due {
        let error = send(cipher, &event, development).await.err();
        if error.is_none() {
            delivered += 1;
        }
        let backoff = 30i64 << event.attempts.clamp(0, 10);
        sqlx::query(
            "UPDATE commerce.webhook_deliveries SET
                    delivered_at = CASE WHEN $2 = '' THEN now() END,
                    next_attempt_at = CASE WHEN $2 <> '' AND attempts < $3
                                           THEN now() + make_interval(secs => $4) END,
                    last_error = $2
              WHERE id = $1",
        )
        .bind(event.id)
        .bind(error.unwrap_or_default())
        .bind(MAX_ATTEMPTS)
        .bind(backoff.min(6 * 3600) as f64)
        .execute(pool)
        .await?;
    }
    Ok(delivered)
}

/// Outside development the connection is pinned to the addresses that were checked, so a
/// name cannot point at our own network, now or a moment later.
async fn client(url: &str, development: bool) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none());
    if !development {
        let url = Url::parse(url).map_err(|_| "invalid address".to_owned())?;
        if let Some(Host::Domain(host)) = url.host() {
            let port = url.port_or_known_default().unwrap_or(443);
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
                .await
                .map_err(|_| "name not found".to_owned())?
                .collect();
            if addresses.is_empty() || addresses.iter().any(|a| private(a.ip())) {
                return Err("address not allowed".into());
            }
            // A proxy would resolve the name again on its own.
            builder = builder.no_proxy().resolve_to_addrs(host, &addresses);
        }
    }
    builder.build().map_err(|_| "cannot send".to_owned())
}

async fn send(cipher: &FieldCipher, event: &Due, development: bool) -> Result<(), String> {
    if !acceptable_url(&event.url, development) {
        return Err("address not allowed".into());
    }
    let http = client(&event.url, development).await?;
    let secret = cipher
        .decrypt(&event.secret_enc, event.endpoint_id.as_bytes())
        .map_err(|e| e.to_string())?;
    let body = json!({
        "id": event.id, "type": event.event_type, "created_at": event.created_at,
        "data": event.payload,
    })
    .to_string();
    let response = http
        .post(&event.url)
        .header("content-type", "application/json")
        .header(
            "commerce-signature",
            signature::sign(&secret, Utc::now().timestamp(), body.as_bytes()),
        )
        .body(body)
        .send()
        .await
        .map_err(|_| "not reachable".to_owned())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {}", response.status().as_u16()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_development_only_public_https_is_accepted() {
        assert!(acceptable_url("https://shop.example.com/hooks", false));
        for url in [
            "http://shop.example.com",
            "https://localhost/x",
            "https://127.0.0.1",
            "https://10.1.2.3",
            "https://169.254.169.254",
            "https://[::1]",
            "https://[::ffff:192.168.0.1]",
            "https://100.100.100.200",
            "https://0.1.2.3",
            "https://255.255.255.255",
            "https://224.0.0.1",
            "https://[64:ff9b::a00:1]",
            "https://[2002:a00:1::]",
            "https://[ff02::1]",
            "https://user:pw@example.com",
            "ftp://example.com",
        ] {
            assert!(!acceptable_url(url, false), "{url}");
        }
        assert!(acceptable_url("http://127.0.0.1:9000/x", true));
    }

    #[tokio::test]
    async fn a_name_that_resolves_inside_is_refused_when_sending() {
        let refused = client("https://localhost/x", false).await;
        assert_eq!(refused.err().as_deref(), Some("address not allowed"));
        assert!(client("https://localhost/x", true).await.is_ok());
    }
}
