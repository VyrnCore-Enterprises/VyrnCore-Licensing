//! `t=<unix seconds>,v1=<hex HMAC-SHA256 of "t.body">`: what Stripe sends us and what
//! we send to the website. The timestamp bounds how long a captured message is usable.
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const TOLERANCE_SECONDS: i64 = 300;

fn mac(secret: &str, timestamp: i64, body: &[u8]) -> Hmac<Sha256> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    mac
}

pub fn sign(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let digest = mac(secret, timestamp, body).finalize().into_bytes();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("t={timestamp},v1={hex}")
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// Accepts if any `v1` matches (there are two while a secret is being rotated).
pub fn verify(secret: &str, header: &str, body: &[u8], now: i64) -> bool {
    let mut timestamp = None;
    let mut signatures = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", value)) => timestamp = value.parse::<i64>().ok(),
            Some(("v1", value)) => signatures.extend(unhex(value)),
            _ => {}
        }
    }
    let Some(timestamp) = timestamp else {
        return false;
    };
    now.abs_diff(timestamp) <= TOLERANCE_SECONDS as u64
        && signatures
            .iter()
            .any(|s| mac(secret, timestamp, body).verify_slice(s).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_fresh_untouched_message_with_the_right_secret_passes() {
        let header = sign("secret", 1000, b"{\"a\":1}");
        assert!(verify("secret", &header, b"{\"a\":1}", 1200));
        assert!(!verify("other", &header, b"{\"a\":1}", 1200));
        assert!(!verify("secret", &header, b"{\"a\":2}", 1200));
        assert!(!verify("secret", &header, b"{\"a\":1}", 1301));
        assert!(!verify("secret", "t=1000,v1=zz", b"{\"a\":1}", 1000));
        assert!(!verify("secret", "", b"{\"a\":1}", 1000));
    }
}
