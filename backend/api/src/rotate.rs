//! Re-encrypts every protected field with a new `DATA_ENCRYPTION_KEY`.
//! Run with the server stopped: it would keep writing with the old key.
use commerce_platform::secrets::{CipherError, FieldCipher};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum RotateError {
    #[error("the current key does not open the stored data: nothing was changed")]
    Cipher(#[from] CipherError),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, PartialEq)]
pub struct Rotated {
    pub customers: usize,
    pub webhook_endpoints: usize,
}

/// All or nothing. Needs the schema owner: the server's role cannot update these columns.
pub async fn data_key(
    owner: &PgPool,
    old: &FieldCipher,
    new: &FieldCipher,
) -> Result<Rotated, RotateError> {
    let mut tx = owner.begin().await?;
    sqlx::query("LOCK TABLE commerce.customers, commerce.webhook_endpoints IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;

    let codes: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT id, tax_code_enc FROM commerce.customers WHERE tax_code_enc IS NOT NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, sealed) in &codes {
        let plain = old.decrypt(sealed, id.as_bytes())?;
        sqlx::query("UPDATE commerce.customers SET tax_code_enc = $2 WHERE id = $1")
            .bind(id)
            .bind(new.encrypt(&plain, id.as_bytes())?)
            .execute(&mut *tx)
            .await?;
    }

    let secrets: Vec<(Uuid, Vec<u8>)> =
        sqlx::query_as("SELECT id, secret_enc FROM commerce.webhook_endpoints")
            .fetch_all(&mut *tx)
            .await?;
    for (id, sealed) in &secrets {
        let plain = old.decrypt(sealed, id.as_bytes())?;
        sqlx::query("UPDATE commerce.webhook_endpoints SET secret_enc = $2 WHERE id = $1")
            .bind(id)
            .bind(new.encrypt(&plain, id.as_bytes())?)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(Rotated {
        customers: codes.len(),
        webhook_endpoints: secrets.len(),
    })
}
