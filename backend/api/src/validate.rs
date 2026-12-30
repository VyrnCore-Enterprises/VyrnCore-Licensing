//! Input checks shared by the modules.
use crate::error::{ApiError, ApiResult};
use rust_decimal::Decimal;

pub const CURRENCIES: [&str; 4] = ["EUR", "USD", "GBP", "CHF"];

/// The slice of a list to return. Without parameters: the first 500 rows.
#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Paging {
    limit: Option<i64>,
    offset: Option<i64>,
}

impl Paging {
    pub fn limit(&self) -> i64 {
        self.limit.unwrap_or(500).clamp(1, 500)
    }

    pub fn offset(&self) -> i64 {
        self.offset.unwrap_or(0).max(0)
    }
}

pub fn required<'a>(field: &str, value: &'a str, max_len: usize) -> ApiResult<&'a str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max_len {
        return Err(ApiError::invalid(format!(
            "{field} must be 1-{max_len} characters"
        )));
    }
    Ok(value)
}

pub fn max(field: &str, value: &str, max_len: usize) -> ApiResult<()> {
    if value.chars().count() > max_len {
        return Err(ApiError::invalid(format!(
            "{field} must be at most {max_len} characters"
        )));
    }
    Ok(())
}

pub fn one_of(field: &str, value: &str, allowed: &[&str]) -> ApiResult<()> {
    if !allowed.contains(&value) {
        return Err(ApiError::invalid(format!(
            "{field} must be one of {}",
            allowed.join(", ")
        )));
    }
    Ok(())
}

/// Non-negative, at most 4 decimals, and small enough that totals cannot overflow.
pub fn amount(field: &str, value: Decimal) -> ApiResult<()> {
    if value < Decimal::ZERO
        || value > Decimal::from(1_000_000_000)
        || value.normalize().scale() > 4
    {
        return Err(ApiError::invalid(format!(
            "{field} must be between 0 and 1000000000 with at most 4 decimals"
        )));
    }
    Ok(())
}

pub fn percentage(field: &str, value: Decimal) -> ApiResult<()> {
    if value < Decimal::ZERO || value > Decimal::ONE_HUNDRED || value.normalize().scale() > 4 {
        return Err(ApiError::invalid(format!(
            "{field} must be 0-100 with at most 4 decimals"
        )));
    }
    Ok(())
}

pub fn version(sent: Option<i32>, stored: i32) -> ApiResult<()> {
    if sent != Some(stored) {
        return Err(ApiError::conflict(
            "stale_version",
            "the record was changed by someone else; reload and try again",
        ));
    }
    Ok(())
}
