//! Creates the first Super Administrator. Refuses to run once one exists.
use commerce_platform::{audit, rbac::SUPER_ADMIN};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug)]
pub enum BootstrapError {
    AlreadyInitialised,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for BootstrapError {
    fn from(e: sqlx::Error) -> Self {
        Self::Database(e)
    }
}

pub async fn first_super_admin(
    pool: &PgPool,
    issuer: &str,
    subject: &str,
    email: &str,
    name: &str,
) -> Result<Uuid, BootstrapError> {
    let mut tx = pool.begin().await?;
    crate::modules::users::lock_user_admin(&mut tx).await?;
    if crate::modules::users::active_super_admins(&mut tx).await? > 0 {
        return Err(BootstrapError::AlreadyInitialised);
    }
    let id = crate::modules::users::insert_user(&mut tx, issuer, subject, email, name).await?;
    sqlx::query("INSERT INTO commerce.user_roles (user_id, role_key) VALUES ($1, $2)")
        .bind(id)
        .bind(SUPER_ADMIN)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        audit::Entry {
            actor: None,
            action: "user.bootstrap",
            entity_type: "user",
            entity_id: id.to_string(),
            request_id: None,
            before: None,
            after: Some(serde_json::json!({ "email": email, "roles": [SUPER_ADMIN] })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(id)
}
