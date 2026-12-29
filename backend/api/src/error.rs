use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use commerce_platform::auth::AuthError;
use serde_json::json;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            message,
        )
    }
    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }
    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }
    pub fn storage(error: std::io::Error) -> Self {
        tracing::error!(%error, "asset storage error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "internal error",
        )
    }
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "resource not found")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({ "code": self.code, "message": self.message })),
        )
            .into_response()
    }
}

/// Database details are logged, never returned to the caller.
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        if let Some(db) = error.as_database_error()
            && db.is_unique_violation()
        {
            return Self::conflict(
                "already_exists",
                "a record with these values already exists",
            );
        }
        if error
            .as_database_error()
            .is_some_and(|db| db.is_foreign_key_violation())
        {
            return Self::invalid("a referenced record does not exist");
        }
        tracing::error!(%error, "database error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "internal error",
        )
    }
}

impl From<AuthError> for ApiError {
    fn from(error: AuthError) -> Self {
        match error {
            AuthError::InvalidToken => Self::new(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "missing or invalid access token",
            ),
            AuthError::MfaRequired => {
                Self::forbidden("mfa_required", "multi-factor authentication is required")
            }
            AuthError::Provider(detail) => {
                tracing::error!(%detail, "identity provider error");
                Self::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "identity_unavailable",
                    "identity provider unavailable",
                )
            }
        }
    }
}
