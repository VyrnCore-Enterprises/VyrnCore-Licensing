//! The API of the website. Every customer route derives the customer from the access
//! token: no request can name a customer, so one can never read another's data.
pub mod catalog;
pub mod checkout;
pub mod records;

use crate::{
    error::{ApiError, ApiResult},
    http::AppState,
};
use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use commerce_platform::auth::Claims;
use uuid::Uuid;

/// A verified website identity, registered or not.
pub struct Identity(pub Claims);

/// A verified identity linked to an active customer.
pub struct Customer(pub Uuid);

impl FromRequestParts<AppState> for Identity {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let verifier = state.integrations.verifier()?;
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(super::integrations::InvalidToken)?;
        Ok(Self(verifier.verify(token).await?))
    }
}

impl FromRequestParts<AppState> for Customer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let Identity(claims) = Identity::from_request_parts(parts, state).await?;
        sqlx::query_scalar(
            "SELECT id FROM commerce.customers
              WHERE identity_issuer = $1 AND identity_subject = $2 AND status = 'active'",
        )
        .bind(state.integrations.verifier()?.issuer())
        .bind(&claims.sub)
        .fetch_optional(&state.pool)
        .await?
        .map(Self)
        .ok_or_else(|| ApiError::forbidden("customer_not_registered", "no active customer profile"))
    }
}
