//! Field-level encryption for sensitive personal data (AES-256-GCM).
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};

const NONCE_LEN: usize = 12;

#[derive(Debug, thiserror::Error)]
#[error("encryption failed or data does not match the key")]
pub struct CipherError;

pub struct FieldCipher(Aes256Gcm);

impl FieldCipher {
    pub fn new(key: &[u8; 32]) -> Self {
        Self(Aes256Gcm::new(key.into()))
    }

    /// `context` binds the value to its row, so it cannot be moved to another one.
    pub fn encrypt(&self, plain: &str, context: &[u8]) -> Result<Vec<u8>, CipherError> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| CipherError)?;
        let payload = Payload {
            msg: plain.as_bytes(),
            aad: context,
        };
        let sealed = self
            .0
            .encrypt(&Nonce::from(nonce), payload)
            .map_err(|_| CipherError)?;
        Ok([nonce.as_slice(), &sealed].concat())
    }

    pub fn decrypt(&self, stored: &[u8], context: &[u8]) -> Result<String, CipherError> {
        if stored.len() <= NONCE_LEN {
            return Err(CipherError);
        }
        let (nonce, sealed) = stored.split_at(NONCE_LEN);
        let payload = Payload {
            msg: sealed,
            aad: context,
        };
        let plain = self
            .0
            .decrypt(
                &Nonce::from(<[u8; NONCE_LEN]>::try_from(nonce).map_err(|_| CipherError)?),
                payload,
            )
            .map_err(|_| CipherError)?;
        String::from_utf8(plain).map_err(|_| CipherError)
    }
}

pub fn parse_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_bound_to_key_and_context() {
        let cipher = FieldCipher::new(&[7; 32]);
        let sealed = cipher.encrypt("RSSMRA80A01H501U", b"row-1").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"RSSMRA"));
        assert_eq!(
            cipher.decrypt(&sealed, b"row-1").unwrap(),
            "RSSMRA80A01H501U"
        );
        assert!(cipher.decrypt(&sealed, b"row-2").is_err());
        assert!(
            FieldCipher::new(&[8; 32])
                .decrypt(&sealed, b"row-1")
                .is_err()
        );
    }
}
