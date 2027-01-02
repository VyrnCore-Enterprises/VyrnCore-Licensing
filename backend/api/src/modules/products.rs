//! Catalogue: categories, products, bundle contents and attached files.
use crate::{
    error::{ApiError, ApiResult},
    files,
    http::{AppState, Auth},
    validate,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use commerce_platform::rbac::Permission;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Category {
    id: Uuid,
    name: String,
    parent_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewCategory {
    name: String,
    parent_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Product {
    pub id: Uuid,
    sku: String,
    name: String,
    description: String,
    category_id: Option<Uuid>,
    product_type: String,
    status: String,
    available: bool,
    product_version: String,
    documentation_url: String,
    website_visible: bool,
    #[schema(value_type = Option<String>)]
    vat_rate: Option<Decimal>,
    version: i32,
}

/// Body for create and update. `sku` is fixed after creation.
#[derive(Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProductInput {
    sku: String,
    name: String,
    #[serde(default)]
    description: String,
    category_id: Option<Uuid>,
    product_type: String,
    status: String,
    available: bool,
    #[serde(default)]
    product_version: String,
    #[serde(default)]
    documentation_url: String,
    website_visible: bool,
    #[schema(value_type = Option<String>)]
    vat_rate: Option<Decimal>,
    /// Required on update: the version that was read.
    version: Option<i32>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct Asset {
    id: Uuid,
    file_name: String,
    content_type: String,
    size_bytes: i32,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub struct BundleItem {
    product_id: Uuid,
    quantity: i32,
}

#[derive(Serialize, ToSchema)]
pub struct ProductDetail {
    #[serde(flatten)]
    product: Product,
    assets: Vec<Asset>,
    bundle_items: Vec<BundleItem>,
}

#[derive(Deserialize, IntoParams)]
pub struct Filter {
    /// Matches name or SKU.
    q: Option<String>,
    status: Option<String>,
}

#[utoipa::path(get, path = "/admin/v1/categories", responses((status = 200, body = [Category])))]
pub async fn list_categories(
    auth: Auth,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<Category>>> {
    auth.require(Permission::CatalogRead)?;
    let rows = sqlx::query_as(
        "SELECT id, name, parent_id FROM commerce.product_categories ORDER BY lower(name)",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(post, path = "/admin/v1/categories", request_body = NewCategory,
    responses((status = 201)))]
pub async fn create_category(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<NewCategory>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::CatalogWrite)?;
    let name = validate::required("name", &body.name, 100)?;
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.product_categories (name, parent_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(name)
    .bind(body.parent_id)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "category.create",
        "category",
        id,
        None,
        Some(json!({ "name": name })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

const COLUMNS: &str = "id, sku, name, description, category_id, product_type, status, available,
    product_version, documentation_url, website_visible, vat_rate, version";

#[utoipa::path(get, path = "/admin/v1/products", params(Filter, validate::Paging),
    responses((status = 200, body = [Product])))]
pub async fn list_products(
    auth: Auth,
    State(state): State<AppState>,
    Query(filter): Query<Filter>,
    Query(page): Query<validate::Paging>,
) -> ApiResult<Json<Vec<Product>>> {
    auth.require(Permission::CatalogRead)?;
    let rows = sqlx::query_as(
        "SELECT id, sku, name, description, category_id, product_type, status, available,
                product_version, documentation_url, website_visible, vat_rate, version
           FROM commerce.products
          WHERE ($1::text IS NULL OR strpos(lower(name), lower($1)) > 0
                 OR strpos(lower(sku), lower($1)) > 0)
            AND ($2::text IS NULL OR status = $2)
          ORDER BY lower(name), id
          LIMIT $3 OFFSET $4",
    )
    .bind(filter.q.filter(|q| !q.is_empty()))
    .bind(filter.status.filter(|s| !s.is_empty()))
    .bind(page.limit())
    .bind(page.offset())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

async fn find(conn: &mut PgConnection, id: Uuid, lock: bool) -> ApiResult<Product> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    // Only constants are interpolated; the id is a bound parameter.
    let sql = format!("SELECT {COLUMNS} FROM commerce.products WHERE id = $1{suffix}");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(ApiError::not_found)
}

#[utoipa::path(get, path = "/admin/v1/products/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = ProductDetail), (status = 404)))]
pub async fn get_product(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ProductDetail>> {
    auth.require(Permission::CatalogRead)?;
    let mut conn = state.pool.acquire().await?;
    let product = find(&mut conn, id, false).await?;
    let assets = sqlx::query_as(
        "SELECT id, file_name, content_type, size_bytes, created_at FROM commerce.product_assets
          WHERE product_id = $1 AND archived_at IS NULL ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let bundle_items = sqlx::query_as(
        "SELECT product_id, quantity FROM commerce.product_bundle_items WHERE bundle_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(ProductDetail {
        product,
        assets,
        bundle_items,
    }))
}

fn check(input: &ProductInput) -> ApiResult<()> {
    let sku_ok = (2..=64).contains(&input.sku.len())
        && input
            .sku
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && input
            .sku
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"._-".contains(&b));
    if !sku_ok {
        return Err(ApiError::invalid(
            "sku: 2-64 characters among A-Z, 0-9, dot, dash, underscore",
        ));
    }
    validate::required("name", &input.name, 200)?;
    validate::max("description", &input.description, 10_000)?;
    validate::max("product_version", &input.product_version, 50)?;
    validate::max("documentation_url", &input.documentation_url, 500)?;
    validate::one_of(
        "product_type",
        &input.product_type,
        &[
            "software",
            "saas",
            "digital_license",
            "it_service",
            "ai_service",
            "bundle",
        ],
    )?;
    validate::one_of("status", &input.status, &["draft", "active", "archived"])?;
    if !input.documentation_url.is_empty() && !input.documentation_url.starts_with("https://") {
        return Err(ApiError::invalid(
            "documentation_url must start with https://",
        ));
    }
    if let Some(rate) = input.vat_rate {
        validate::percentage("vat_rate", rate)?;
    }
    Ok(())
}

#[utoipa::path(post, path = "/admin/v1/products", request_body = ProductInput,
    responses((status = 201), (status = 403), (status = 409), (status = 422)))]
pub async fn create_product(
    auth: Auth,
    State(state): State<AppState>,
    Json(body): Json<ProductInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::CatalogWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.products (sku, name, description, category_id, product_type,
             status, available, product_version, documentation_url, website_visible, vat_rate)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(&body.sku)
    .bind(body.name.trim())
    .bind(&body.description)
    .bind(body.category_id)
    .bind(&body.product_type)
    .bind(&body.status)
    .bind(body.available)
    .bind(&body.product_version)
    .bind(&body.documentation_url)
    .bind(body.website_visible)
    .bind(body.vat_rate)
    .fetch_one(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "product.create",
        "product",
        id,
        None,
        serde_json::to_value(&body).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[utoipa::path(put, path = "/admin/v1/products/{id}", params(("id" = Uuid, Path)),
    request_body = ProductInput,
    responses((status = 204), (status = 404), (status = 409), (status = 422)))]
pub async fn update_product(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<ProductInput>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CatalogWrite)?;
    check(&body)?;
    let mut tx = state.pool.begin().await?;
    let before = find(&mut tx, id, true).await?;
    validate::version(body.version, before.version)?;
    if before.sku != body.sku {
        return Err(ApiError::invalid("sku cannot be changed"));
    }
    // Contents outlive a type change, and would still be granted by the new type.
    if (before.product_type == "bundle") != (body.product_type == "bundle") {
        let linked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM commerce.product_bundle_items
              WHERE bundle_id = $1 OR product_id = $1)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if linked {
            return Err(ApiError::conflict(
                "bundle_contents",
                "empty the bundle, or remove the product from its bundles, first",
            ));
        }
    }
    sqlx::query(
        "UPDATE commerce.products SET name = $2, description = $3, category_id = $4,
             product_type = $5, status = $6, available = $7, product_version = $8,
             documentation_url = $9, website_visible = $10, vat_rate = $11,
             version = version + 1
          WHERE id = $1",
    )
    .bind(id)
    .bind(body.name.trim())
    .bind(&body.description)
    .bind(body.category_id)
    .bind(&body.product_type)
    .bind(&body.status)
    .bind(body.available)
    .bind(&body.product_version)
    .bind(&body.documentation_url)
    .bind(body.website_visible)
    .bind(body.vat_rate)
    .execute(&mut *tx)
    .await?;
    auth.audit(
        &mut tx,
        "product.update",
        "product",
        id,
        serde_json::to_value(&before).ok(),
        serde_json::to_value(&body).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/admin/v1/products/{id}/bundle-items", params(("id" = Uuid, Path)),
    request_body = [BundleItem], responses((status = 204), (status = 422)))]
pub async fn set_bundle_items(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(items): Json<Vec<BundleItem>>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CatalogWrite)?;
    let mut tx = state.pool.begin().await?;
    if find(&mut tx, id, true).await?.product_type != "bundle" {
        return Err(ApiError::invalid("only bundles have contents"));
    }
    sqlx::query("DELETE FROM commerce.product_bundle_items WHERE bundle_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for item in &items {
        // Bundles cannot contain bundles, which also rules out cycles.
        let kind = find(&mut tx, item.product_id, false).await?.product_type;
        if kind == "bundle" || !(1..=10_000).contains(&item.quantity) {
            return Err(ApiError::invalid("invalid bundle item"));
        }
        sqlx::query(
            "INSERT INTO commerce.product_bundle_items (bundle_id, product_id, quantity)
             VALUES ($1, $2, $3)",
        )
        .bind(id)
        .bind(item.product_id)
        .bind(item.quantity)
        .execute(&mut *tx)
        .await?;
    }
    auth.audit(
        &mut tx,
        "product.bundle_items",
        "product",
        id,
        None,
        serde_json::to_value(&items).ok(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/admin/v1/products/{id}/assets", params(("id" = Uuid, Path)),
    request_body = files::Upload, responses((status = 201), (status = 422)))]
pub async fn upload_asset(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(body): Json<files::Upload>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    auth.require(Permission::CatalogWrite)?;
    let name = validate::required("file_name", &body.file_name, 200)?;
    let file = files::decode(&body)?;

    let mut tx = state.pool.begin().await?;
    find(&mut tx, id, false).await?;
    let asset: Uuid = sqlx::query_scalar(
        "INSERT INTO commerce.product_assets
             (product_id, file_name, content_type, size_bytes, sha256, uploaded_by)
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
        "asset.upload",
        "product",
        id,
        None,
        Some(json!({ "file_name": name })),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": asset }))))
}

#[utoipa::path(get, path = "/admin/v1/assets/{id}", params(("id" = Uuid, Path)),
    responses((status = 200, body = files::Content), (status = 404)))]
pub async fn download_asset(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<files::Content>> {
    auth.require(Permission::CatalogRead)?;
    let meta = sqlx::query_as(
        "SELECT file_name, content_type, sha256 FROM commerce.product_assets
          WHERE id = $1 AND archived_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(ApiError::not_found)?;
    Ok(Json(files::load(&state.asset_dir, id, meta).await?))
}

#[utoipa::path(put, path = "/admin/v1/assets/{id}/archive", params(("id" = Uuid, Path)),
    responses((status = 204), (status = 404)))]
pub async fn archive_asset(
    auth: Auth,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    auth.require(Permission::CatalogWrite)?;
    let mut tx = state.pool.begin().await?;
    let product: Uuid = sqlx::query_scalar(
        "UPDATE commerce.product_assets SET archived_at = now()
          WHERE id = $1 AND archived_at IS NULL RETURNING product_id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    auth.audit(
        &mut tx,
        "asset.archive",
        "product",
        product,
        Some(json!({ "asset": id })),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
