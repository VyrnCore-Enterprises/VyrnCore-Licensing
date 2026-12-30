//! Commercial contracts with attachments and a full revision history.
use crate::{
    error::{ApiError, ApiResult},
    files,
    http::{AppState, Auth},
    validate::{self, CURRENCIES},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, NaiveDate, Utc};
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Contract {
    id: Uuid,
    number: String,
    customer_id: Uuid,
    customer_name: String,
    product_id: Option<Uuid>,
    title: String,
    terms: String,
    starts_on: NaiveDate,
    ends_on: Option<NaiveDate>,
    #[schema(value_type = Option<String>)]
    value: Option<Decimal>,
    currency: String,
    status: String,
    /// The end date has passed on an active contract.
    expired: bool,
    auto_renew: bool,
    renewal_months: i32,
    version: i32,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Revision {
    revision: i32,
    note: String,
    changed_by_name: Option<String>,
    changed_at: DateTime<Utc>,
    #[schema(value_type = Object)]
    snapshot: Value,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Attachment {
    id: Uuid,
    file_name: String,
    content_type: String,
    size_bytes: i32,
}

#[derive(Serialize, ToSchema)]
pub struct ContractDetail {
    #[serde(flatten)]
    contract: Contract,
    revisions: Vec<Revision>,
    attachments: Vec<Attachment>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    customer_id: Option<Uuid>,
    /// Text to look for.
    q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ContractInput {
    customer_id: Uuid,
    product_id: Option<Uuid>,
    title: String,
    #[serde(default)]
    terms: String,
    starts_on: NaiveDate,
    ends_on: Option<NaiveDate>,
    #[schema(value_type = Option<String>)]
    value: Option<Decimal>,
    currency: String,
    status: String,
    auto_renew: bool,
    renewal_months: i32,
    /// Why this revision exists.
    #[serde(default)]
    note: String,
    version: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Renewal {
    #[serde(default)]
    note: String,
}

const COLUMNS: &str = "k.id, k.number, k.customer_id, c.name AS customer_name, k.product_id,
    k.title, k.terms, k.starts_on, k.ends_on, k.value, k.currency::text AS currency, k.status,
    COALESCE(k.status = 'active' AND k.ends_on < (now() AT TIME ZONE 'Europe/Rome')::date, false)
        AS expired,
    k.auto_renew, k.renewal_months, k.version
    FROM commerce.contracts k JOIN commerce.customers c ON c.id = k.customer_id";

fn check(input: &ContractInput) -> ApiResult<()> {
    validate::required("title", &input.title, 200)?;
    validate::max("terms", &input.terms, 20_000)?;
    validate::max("note", &input.note, 500)?;
    validate::one_of("currency", &input.currency, &CURRENCIES)?;
    validate::one_of("status", &input.status, &["draft", "active", "terminated"])?;
    if let Some(value) = input.value {
        validate::amount("value", value)?;
    }
    if !(1..=120).contains(&input.renewal_months)
        || input.ends_on.is_some_and(|end| end < input.starts_on)
        || (input.auto_renew && input.ends_on.is_none())
    {
        return Err(ApiError::invalid(
            "check the dates: automatic renewal needs an end date after the start",
        ));
    }
    Ok(())
}

async fn add_revision(
    conn: &mut PgConnection,
    id: Uuid,
    note: &str,
    user: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO commerce.contract_revisions (contract_id, revision, snapshot, note, changed_by)
         SELECT id, version, to_jsonb(k), $2, $3 FROM commerce.contracts k WHERE id = $1",
    )
    .bind(id)
    .bind(note)
    .bind(user)
    .execute(conn)
    .await?;
    Ok(())
}

#[utoipa::path(get, path = "/admin/v1/contracts", params(Filter, validate::Paging),
    responses((status = 200, body = [Contract])))]
pub async fn list_contracts(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<Contract>>> {
    auth.require(Permission::ContractsRead)?;
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE ($1::uuid IS NULL OR k.customer_id = $1)
            AND ($2::text IS NULL OR strpos(lower(c.name), lower($2)) > 0
                 OR strpos(lower(k.title), lower($2)) > 0
                 OR strpos(lower(k.number), lower($2)) > 0)
          ORDER BY k.created_at DESC, k.id LIMIT $3 OFFSET $4"
    )))
    .bind(filter.customer_id)
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, path = "/admin/v1/contracts/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = ContractDetail), (status = 404)))]
pub async fn get_contract(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ContractDetail>> {
    auth.require(Permission::ContractsRead)?;
    let contract = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} WHERE k.id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let revisions = sqlx::query_as(
        "SELECT r.revision, r.note, u.display_name AS changed_by_name, r.changed_at, r.snapshot
           FROM commerce.contract_revisions r LEFT JOIN commerce.users u ON u.id = r.changed_by
          WHERE r.contract_id = $1 ORDER BY r.revision DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    let attachments = sqlx::query_as(
        "SELECT id, file_name, content_type, size_bytes FROM commerce.contract_assets
          WHERE contract_id = $1 ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(ContractDetail {
        contract,
        revisions,
        attachments,
    }))
}

#[utoipa::path(post, path = "/admin/v1/contracts", request_body = ContractInput,
    responses((status = 201), (status = 422)))]
pub async fn create_contract(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<ContractInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::ContractsWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.contracts (number, customer_id, product_id, title, terms, starts_on,
             ends_on, value, currency, status, auto_renew, renewal_months)
         VALUES ('CTR-' || to_char(now() AT TIME ZONE 'Europe/Rome', 'YYYY') || '-' ||
                 lpad(nextval('commerce.contract_number_seq')::text, 6, '0'),
                 $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING id",
    )
    .bind(body.customer_id)
    .bind(body.product_id)
    .bind(body.title.trim())
    .bind(&body.terms)
    .bind(body.starts_on)
    .bind(body.ends_on)
    .bind(body.value)
    .bind(&body.currency)
    .bind(&body.status)
    .bind(body.auto_renew)
    .bind(body.renewal_months)
    .fetch_one(&mut *tx)
    .await?;
    add_revision(&mut tx, id, "creazione", Some(auth.principal.user_id)).await?;
    auth.audit(
        &mut tx,
        "contract.create",
        "contract",
        id,
        None,
        Some(json!({ "status": body.status })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn lock(conn: &mut PgConnection, id: Uuid) -> ApiResult<(String, i32)> {
    sqlx::query_as("SELECT status, version FROM commerce.contracts WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(ApiError::not_found)
}

#[utoipa::path(put, path = "/admin/v1/contracts/{id}", params(("id" = Uuid, Path)),
    request_body = ContractInput, responses((status = 204), (status = 404), (status = 409)))]
pub async fn update_contract(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<ContractInput>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::ContractsWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    let (status, version) = lock(&mut tx, id).await?;
    validate::version(body.version, version)?;
    if status == "terminated" || (status == "active" && body.status == "draft") {
        return Err(ApiError::conflict(
            "invalid_transition",
            "a terminated contract is final and an active one cannot return to draft",
        ));
    }
    sqlx::query(
        "UPDATE commerce.contracts SET customer_id = $2, product_id = $3, title = $4, terms = $5,
             starts_on = $6, ends_on = $7, value = $8, currency = $9, status = $10,
             auto_renew = $11, renewal_months = $12, version = version + 1
          WHERE id = $1",
    )
    .bind(id)
    .bind(body.customer_id)
    .bind(body.product_id)
    .bind(body.title.trim())
    .bind(&body.terms)
    .bind(body.starts_on)
    .bind(body.ends_on)
    .bind(body.value)
    .bind(&body.currency)
    .bind(&body.status)
    .bind(body.auto_renew)
    .bind(body.renewal_months)
    .execute(&mut *tx)
    .await?;
    add_revision(&mut tx, id, body.note.trim(), Some(auth.principal.user_id)).await?;
    auth.audit(
        &mut tx,
        "contract.update",
        "contract",
        id,
        Some(json!({ "status": status, "version": version })),
        Some(json!({ "status": body.status })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn extend(
    conn: &mut PgConnection,
    id: Uuid,
    note: &str,
    user: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    // A term ending on the last day of a month keeps doing so: 31/01, 28/02, 31/03.
    sqlx::query(
        "UPDATE commerce.contracts
            SET ends_on = CASE
                    WHEN extract(day FROM ends_on + 1) = 1
                    THEN (ends_on + 1 + make_interval(months => renewal_months))::date - 1
                    ELSE (ends_on + make_interval(months => renewal_months))::date
                END,
                version = version + 1
          WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    add_revision(conn, id, note, user).await
}

#[utoipa::path(post, path = "/admin/v1/contracts/{id}/renew", params(("id" = Uuid, Path)),
    request_body = Renewal, responses((status = 204), (status = 404), (status = 409)))]
pub async fn renew_contract(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<Renewal>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::ContractsWrite)?;
    validate::max("note", &body.note, 500)?;
    let mut tx = state.pool.begin().await?;
    let (status, _) = lock(&mut tx, id).await?;
    let has_end: bool =
        sqlx::query_scalar("SELECT ends_on IS NOT NULL FROM commerce.contracts WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if status != "active" || !has_end {
        return Err(ApiError::conflict(
            "invalid_transition",
            "only an active contract with an end date can be renewed",
        ));
    }
    let note = if body.note.trim().is_empty() {
        "rinnovo"
    } else {
        body.note.trim()
    };
    extend(&mut tx, id, note, Some(auth.principal.user_id)).await?;
    auth.audit(&mut tx, "contract.renew", "contract", id, None, None)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Extends automatically renewing contracts past their end date, one term per run.
pub async fn renew_due(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM commerce.contracts
          WHERE status = 'active' AND auto_renew
            AND ends_on < (now() AT TIME ZONE 'Europe/Rome')::date
          FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;
    for id in &due {
        extend(&mut tx, *id, "rinnovo automatico", None).await?;
    }
    tx.commit().await?;
    Ok(due.len())
}

#[utoipa::path(post, path = "/admin/v1/contracts/{id}/assets", params(("id" = Uuid, Path)),
    request_body = files::Upload, responses((status = 201), (status = 404), (status = 422)))]
pub async fn upload_attachment(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<files::Upload>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::ContractsWrite)?;
    let name = validate::required("file_name", &body.file_name, 200)?;
    let file = files::decode(&body)?;
    let mut tx = state.pool.begin().await?;
    lock(&mut tx, id).await?;
    let asset: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.contract_assets
             (contract_id, file_name, content_type, size_bytes, sha256, uploaded_by)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(id)
    .bind(name)
    .bind(&body.content_type)
    .bind(file.data.len() as i32)
    .bind(&file.sha256)
    .bind(auth.principal.user_id)
    .fetch_one(&mut *tx)
    .await?;
    files::store(&state.asset_dir, asset, &file.data).await?;
    auth.audit(
        &mut tx,
        "contract.attach",
        "contract",
        id,
        None,
        Some(json!({ "file_name": name })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": asset }))))
}

#[utoipa::path(get, path = "/admin/v1/contract-assets/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = files::Content), (status = 404)))]
pub async fn download_attachment(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<files::Content>> {
    auth.require(Permission::ContractsRead)?;
    let meta = sqlx::query_as(
        "SELECT file_name, content_type, sha256 FROM commerce.contract_assets WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    Ok(Json(files::load(&state.asset_dir, id, meta).await?))
}
