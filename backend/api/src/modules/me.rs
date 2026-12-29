use crate::http::Auth;
use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
pub struct Me {
    id: Uuid,
    subject: String,
    display_name: String,
    email: String,
    roles: Vec<String>,
    permissions: Vec<String>,
}

#[utoipa::path(get, path = "/admin/v1/me", responses((status = 200, body = Me)))]
pub async fn get_me(auth: Auth) -> Json<Me> {
    let p = auth.principal;
    Json(Me {
        id: p.user_id,
        subject: auth.subject,
        display_name: p.display_name,
        email: p.email,
        roles: p.roles,
        permissions: p.permissions.into_iter().collect(),
    })
}
