//! Uploaded attachments: type checked by signature, stored under a server-chosen name.
use crate::error::{ApiError, ApiResult};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_BYTES: usize = 5 * 1024 * 1024;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Upload {
    pub file_name: String,
    pub content_type: String,
    pub data_base64: String,
}

#[derive(Serialize, ToSchema)]
pub struct Content {
    pub file_name: String,
    pub content_type: String,
    pub data_base64: String,
}

pub struct Decoded {
    pub data: Vec<u8>,
    pub sha256: String,
}

fn matches_signature(content_type: &str, data: &[u8]) -> bool {
    match content_type {
        "image/png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => data.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
        "application/pdf" => data.starts_with(b"%PDF-"),
        _ => false,
    }
}

pub fn decode(upload: &Upload) -> ApiResult<Decoded> {
    let data = STANDARD
        .decode(&upload.data_base64)
        .map_err(|_| ApiError::invalid("data_base64 is not valid base64"))?;
    if data.is_empty() || data.len() > MAX_BYTES {
        return Err(ApiError::invalid("files must be between 1 byte and 5 MiB"));
    }
    if !matches_signature(&upload.content_type, &data) {
        return Err(ApiError::invalid(
            "only PNG, JPEG, WebP and PDF files are accepted",
        ));
    }
    let sha256 = format!("{:x}", Sha256::digest(&data));
    Ok(Decoded { data, sha256 })
}

/// The stored name is the generated id: the client's file name never becomes a path.
pub async fn store(dir: &Path, id: Uuid, data: &[u8]) -> ApiResult<()> {
    tokio::fs::write(dir.join(id.to_string()), data)
        .await
        .map_err(ApiError::storage)
}

pub async fn load(
    dir: &Path,
    id: Uuid,
    (file_name, content_type, sha256): (String, String, String),
) -> ApiResult<Content> {
    let data = tokio::fs::read(dir.join(id.to_string()))
        .await
        .map_err(ApiError::storage)?;
    if format!("{:x}", Sha256::digest(&data)) != sha256 {
        return Err(ApiError::storage(std::io::Error::other(
            "checksum mismatch",
        )));
    }
    Ok(Content {
        file_name,
        content_type,
        data_base64: STANDARD.encode(data),
    })
}
