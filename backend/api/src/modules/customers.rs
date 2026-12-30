//! Customer records. Audit entries name the changed fields but never copy personal
//! data, because the audit log cannot be edited when someone asks to be forgotten.
use crate::{
    error::{ApiError, ApiResult},
    http::{AppState, Auth},
    validate,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use commerce_platform::rbac::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerSummary {
    id: Uuid,
    kind: String,
    name: String,
    email: String,
    vat_number: String,
    status: String,
}

#[derive(Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub struct Address {
    kind: String,
    line1: String,
    postal_code: String,
    city: String,
    #[serde(default)]
    province: String,
    country: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerRecord {
    id: Uuid,
    kind: String,
    name: String,
    email: String,
    phone: String,
    vat_number: String,
    #[sqlx(skip)]
    tax_code: String,
    #[serde(skip)]
    tax_code_enc: Option<Vec<u8>>,
    notes: String,
    external_ref: String,
    status: String,
    version: i32,
    #[sqlx(skip)]
    addresses: Vec<Address>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CustomerInput {
    kind: String,
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    vat_number: String,
    #[serde(default)]
    tax_code: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    external_ref: String,
    /// active or archived
    status: String,
    #[serde(default)]
    addresses: Vec<Address>,
    version: Option<i32>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    /// Matches name, email or VAT number.
    q: Option<String>,
}

fn check(input: &CustomerInput) -> ApiResult<()> {
    validate::one_of("kind", &input.kind, &["person", "company"])?;
    validate::one_of("status", &input.status, &["active", "archived"])?;
    validate::required("name", &input.name, 200)?;
    let email = input.email.trim();
    if !email.is_empty() && (email.len() > 320 || !email.contains('@')) {
        return Err(ApiError::invalid("email is not valid"));
    }
    validate::max("phone", &input.phone, 40)?;
    validate::max("vat_number", &input.vat_number, 32)?;
    validate::max("tax_code", &input.tax_code, 32)?;
    validate::max("notes", &input.notes, 5000)?;
    validate::max("external_ref", &input.external_ref, 100)?;
    if input.addresses.len() > 20 {
        return Err(ApiError::invalid("too many addresses"));
    }
    for a in &input.addresses {
        validate::one_of(
            "address kind",
            &a.kind,
            &["billing", "shipping", "registered"],
        )?;
        validate::required("line1", &a.line1, 200)?;
        validate::required("city", &a.city, 100)?;
        validate::max("postal_code", &a.postal_code, 20)?;
        validate::max("province", &a.province, 50)?;
        if a.country.len() != 2 || !a.country.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(ApiError::invalid("country must be a 2-letter ISO code"));
        }
    }
    Ok(())
}

#[utoipa::path(get, path = "/admin/v1/customers", params(Filter, validate::Paging),
    responses((status = 200, body = [CustomerSummary])))]
pub async fn list_customers(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<CustomerSummary>>> {
    auth.require(Permission::CustomersRead)?;
    let rows = sqlx::query_as(
        "SELECT id, kind, name, email, vat_number, status FROM commerce.customers
          WHERE $1::text IS NULL OR strpos(lower(name), lower($1)) > 0
             OR strpos(lower(email), lower($1)) > 0 OR strpos(vat_number, $1) > 0
          ORDER BY lower(name), id
          LIMIT $2 OFFSET $3",
    )
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

async fn find(conn: &mut PgConnection, id: Uuid, lock: bool) -> ApiResult<CustomerRecord> {
    let sql = if lock {
        "SELECT id, kind, name, email, phone, vat_number, tax_code_enc, notes, external_ref,
                status, version FROM commerce.customers WHERE id = $1 FOR UPDATE"
    } else {
        "SELECT id, kind, name, email, phone, vat_number, tax_code_enc, notes, external_ref,
                status, version FROM commerce.customers WHERE id = $1"
    };
    let mut record: CustomerRecord = sqlx::query_as(sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(ApiError::not_found)?;
    record.addresses = sqlx::query_as(
        "SELECT kind, line1, postal_code, city, province, country::text AS country
           FROM commerce.customer_addresses WHERE customer_id = $1 ORDER BY kind, line1",
    )
    .bind(id)
    .fetch_all(conn)
    .await?;
    Ok(record)
}

/// Billing data copied onto an order. `None` when the customer cannot buy.
pub(crate) async fn billing_snapshot(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT name, vat_number FROM commerce.customers WHERE id = $1 AND status = 'active'",
    )
    .bind(id)
    .fetch_optional(conn)
    .await
}

#[utoipa::path(get, path = "/admin/v1/customers/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = CustomerRecord), (status = 404)))]
pub async fn get_customer(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<CustomerRecord>> {
    auth.require(Permission::CustomersRead)?;
    let mut conn = state.pool.acquire().await?;
    let mut record = find(&mut conn, id, false).await?;
    if let Some(sealed) = &record.tax_code_enc {
        record.tax_code = state
            .cipher
            .decrypt(sealed, id.as_bytes())
            .map_err(cipher_error)?;
    }
    Ok(Json(record))
}

fn cipher_error(error: commerce_platform::secrets::CipherError) -> ApiError {
    ApiError::storage(std::io::Error::other(error))
}

async fn write(
    conn: &mut PgConnection,
    state: &AppState,
    id: Uuid,
    input: &CustomerInput,
) -> ApiResult<()> {
    let tax_code = input.tax_code.trim().to_ascii_uppercase();
    let sealed = if tax_code.is_empty() {
        None
    } else {
        Some(
            state
                .cipher
                .encrypt(&tax_code, id.as_bytes())
                .map_err(cipher_error)?,
        )
    };
    sqlx::query(
        "UPDATE commerce.customers SET kind = $2, name = $3, email = $4, phone = $5,
             vat_number = $6, tax_code_enc = $7, notes = $8, external_ref = $9, status = $10
          WHERE id = $1",
    )
    .bind(id)
    .bind(&input.kind)
    .bind(input.name.trim())
    .bind(input.email.trim())
    .bind(input.phone.trim())
    .bind(input.vat_number.trim())
    .bind(sealed)
    .bind(&input.notes)
    .bind(input.external_ref.trim())
    .bind(&input.status)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM commerce.customer_addresses WHERE customer_id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    for a in &input.addresses {
        sqlx::query(
            "INSERT INTO commerce.customer_addresses
                 (customer_id, kind, line1, postal_code, city, province, country)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(&a.kind)
        .bind(a.line1.trim())
        .bind(a.postal_code.trim())
        .bind(a.city.trim())
        .bind(a.province.trim())
        .bind(&a.country)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[utoipa::path(post, path = "/admin/v1/customers", request_body = CustomerInput,
    responses((status = 201), (status = 403), (status = 422)))]
pub async fn create_customer(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<CustomerInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::CustomersWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    // The id must exist before the tax code can be encrypted against it.
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.customers (kind, name) VALUES ($1, $2) RETURNING id",
    )
    .bind(&body.kind)
    .bind(body.name.trim())
    .fetch_one(&mut *tx)
    .await?;
    write(&mut tx, &state, id, &body).await?;
    auth.audit(&mut tx, "customer.create", "customer", id, None, None)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/customers/{id}", params(("id" = Uuid, Path)),
    request_body = CustomerInput, responses((status = 204), (status = 409), (status = 422)))]
pub async fn update_customer(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<CustomerInput>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CustomersWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    let before = find(&mut tx, id, true).await?;
    if before.status == "anonymised" {
        return Err(ApiError::conflict(
            "anonymised",
            "this record can no longer be changed",
        ));
    }
    validate::version(body.version, before.version)?;
    write(&mut tx, &state, id, &body).await?;
    sqlx::query("UPDATE commerce.customers SET version = version + 1 WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let old_tax_code = match &before.tax_code_enc {
        Some(sealed) => state
            .cipher
            .decrypt(sealed, id.as_bytes())
            .map_err(cipher_error)?,
        None => String::new(),
    };
    let changed: Vec<&str> = [
        ("kind", before.kind != body.kind),
        ("name", before.name != body.name.trim()),
        ("email", before.email != body.email.trim()),
        ("phone", before.phone != body.phone.trim()),
        ("vat_number", before.vat_number != body.vat_number.trim()),
        (
            "tax_code",
            old_tax_code != body.tax_code.trim().to_ascii_uppercase(),
        ),
        ("notes", before.notes != body.notes),
        (
            "external_ref",
            before.external_ref != body.external_ref.trim(),
        ),
        ("status", before.status != body.status),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect();
    auth.audit(
        &mut tx,
        "customer.update",
        "customer",
        id,
        None,
        Some(json!({ "changed": changed })),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GDPR erasure: removes personal data but keeps orders, which carry their own
/// billing snapshot because accounting law requires it. Irreversible.
#[utoipa::path(post, path = "/admin/v1/customers/{id}/anonymise", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 403), (status = 404)))]
pub async fn anonymise_customer(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CustomersWrite)?;
    if !auth.principal.can(Permission::SettingsWrite) {
        return Err(ApiError::forbidden(
            "permission_denied",
            "erasing a customer also requires settings.write",
        ));
    }
    let mut tx = state.pool.begin().await?;
    find(&mut tx, id, true).await?;
    let subscribed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM commerce.subscriptions
          WHERE customer_id = $1 AND status NOT IN ('cancelled', 'expired'))",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if subscribed {
        return Err(ApiError::conflict(
            "active_subscriptions",
            "cancel the customer's subscriptions first",
        ));
    }
    // Device names and identifiers can identify a person.
    sqlx::query(
        "UPDATE commerce.license_activations a SET device_name = '',
             device_id = 'anonymised-' || a.id::text,
             deactivated_at = COALESCE(a.deactivated_at, now())
           FROM commerce.licenses l WHERE l.id = a.license_id AND l.customer_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE commerce.customers SET name = 'Cliente anonimizzato', email = '', phone = '',
             vat_number = '', tax_code_enc = NULL, notes = '', external_ref = '',
             status = 'anonymised', identity_issuer = NULL, identity_subject = NULL,
             version = version + 1
          WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM commerce.customer_addresses WHERE customer_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    auth.audit(&mut tx, "customer.anonymise", "customer", id, None, None)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
