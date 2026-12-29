use crate::{
    error::ApiResult,
    http::{AppState, Auth},
};
use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct AuditEntry {
    id: i64,
    occurred_at: DateTime<Utc>,
    actor_name: Option<String>,
    action: String,
    entity_type: String,
    entity_id: String,
    #[schema(value_type = Option<Object>)]
    before_data: Option<serde_json::Value>,
    #[schema(value_type = Option<Object>)]
    after_data: Option<serde_json::Value>,
}

#[derive(Deserialize, IntoParams)]
pub struct Page {
    /// Return entries older than this id.
    before: Option<i64>,
    limit: Option<i64>,
}

#[utoipa::path(get, path = "/admin/v1/audit-logs", params(Page),
    responses((status = 200, body = [AuditEntry])))]
pub async fn list(
    auth: Auth,
    State(state): State<AppState>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<AuditEntry>>> {
    auth.require(Permission::AuditRead)?;
    let entries = sqlx::query_as(
        "SELECT a.id, a.occurred_at, u.display_name AS actor_name, a.action,
                a.entity_type, a.entity_id, a.before_data, a.after_data
           FROM commerce.audit_logs a
           LEFT JOIN commerce.users u ON u.id = a.actor_user_id
          WHERE $1::bigint IS NULL OR a.id < $1
          ORDER BY a.id DESC
          LIMIT $2",
    )
    .bind(page.before)
    .bind(page.limit.unwrap_or(50).clamp(1, 200))
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(entries))
}
