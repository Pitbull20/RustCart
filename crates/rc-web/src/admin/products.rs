//! Products, bulk actions, files with products.

use super::{Answer, Created, DONE, Done, need, read_form};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::body::Body;
use axum::extract::{Multipart, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use rc_app::Permission;
use rc_app::catalog::product::{
    BulkAction, BulkEdit, BulkResult, CopyProduct, CreateProduct, DeleteProduct, GetProduct, ListProducts, Product, ProductChanges,
    ProductFilter, ProductIds, ProductPage, Sort, UpdateProduct,
};
use rc_app::catalog::transfer::{
    CancelImport, Export, GetImport, ImportRowView, ImportView, ListImportRows, ListImports, StartImport, upload,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_products, create_product))
        .routes(routes!(get_product, update_product, delete_product))
        .routes(routes!(copy_product))
        .routes(routes!(product_ids))
        .routes(routes!(bulk_products))
        .routes(routes!(export_products))
        .routes(routes!(list_imports))
        .routes(routes!(get_import))
        .routes(routes!(import_rows))
        .routes(routes!(start_import))
        .routes(routes!(cancel_import))
}
/// These take files.
pub(super) fn uploads() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(upload_import))
}

/// Three addresses take the same filter. `flatten` would do, but with it a misspelled name is silently ignored.
macro_rules! with_filter {
    ($name:ident { $($more:tt)* }) => {
        #[derive(Clone, Default, Deserialize, IntoParams)]
        #[serde(default, deny_unknown_fields)]
        #[into_params(parameter_in = Query)]
        struct $name {
            /// Words of a name in any language, a SKU, a barcode, a brand. All words must be there.
            q: Option<String>,
            /// `draft`, `active` or `archived`. Without it archived products are not shown.
            status: Option<String>,
            /// Together with everything inside.
            category: Option<Uuid>,
            /// `true`: only those right in the `category`, without what lies in subcategories.
            direct: Option<bool>,
            /// `true`: only those that are in no category.
            uncategorized: Option<bool>,
            brand: Option<Uuid>,
            /// Sold in this store.
            store: Option<Uuid>,
            /// Those that have this option, value of an option, attribute or choice of an attribute.
            uses: Option<Uuid>,
            $($more)*
        }
        impl $name {
            fn filter(&self) -> ProductFilter {
                ProductFilter {
                    q: self.q.clone(),
                    status: self.status.clone(),
                    category: self.category,
                    direct: self.direct,
                    uncategorized: self.uncategorized,
                    brand: self.brand,
                    store: self.store,
                    uses: self.uses,
                }
            }
        }
    };
}
with_filter!(Find {});
with_filter!(List {
    /// `newest` if empty.
    #[param(inline)]
    sort: Option<Sort>,
    /// `next` of the previous page.
    cursor: Option<String>,
    /// 50 if empty, up to 200.
    limit: Option<i64>,
});
with_filter!(ExportParams {
    /// `true` for Excel in countries where a comma separates kopecks.
    semicolon: Option<bool>,
    /// `true`: without descriptions, which take most of the file.
    brief: Option<bool>,
});

#[utoipa::path(get, path = "/products", params(List), responses((status = 200, body = ProductPage)))]
async fn list_products(State(web): State<Web>, Me(who): Me, Query(l): Query<List>) -> Answer<ProductPage> {
    let query = ListProducts { filter: l.filter(), sort: l.sort.unwrap_or_default(), cursor: l.cursor, limit: l.limit.unwrap_or(50) };
    Ok(Json(web.app.query(&who, &query).await?))
}
/// Only a name is required. Without `stores` it is sold in all of them; without `variants` it gets one with a number for a SKU.
#[utoipa::path(post, path = "/products", request_body = ProductChanges, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_product(State(web): State<Web>, Me(who): Me, Json(changes): Json<ProductChanges>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &CreateProduct { changes }).await? }))
}
#[utoipa::path(get, path = "/products/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = Product), (status = 404, body = Problem)))]
async fn get_product(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<Product> {
    Ok(Json(web.app.query(&who, &GetProduct { id }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchProduct {
    /// From the last read; protects from overwriting somebody else's changes.
    version: Option<i32>,
    changes: ProductChanges,
}
#[utoipa::path(patch, path = "/products/{id}", request_body = PatchProduct, params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn update_product(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchProduct>) -> Done {
    web.app.execute(&who, &UpdateProduct { id, version: b.version, changes: b.changes }).await?;
    DONE
}
#[utoipa::path(delete, path = "/products/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn delete_product(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &DeleteProduct { id }).await?;
    DONE
}
/// A draft with the same contents, new SKUs and without barcodes.
#[utoipa::path(post, path = "/products/{id}/copy", params(("id" = Uuid, Path)), responses((status = 200, body = Created), (status = 404, body = Problem)))]
async fn copy_product(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &CopyProduct { id }).await? }))
}
/// Ids of everything that matches: for "select all" before a bulk action.
#[utoipa::path(get, path = "/product-ids", params(Find), responses((status = 200, body = Vec<Uuid>)))]
async fn product_ids(State(web): State<Web>, Me(who): Me, Query(f): Query<Find>) -> Answer<Vec<Uuid>> {
    Ok(Json(web.app.query(&who, &ProductIds { filter: f.filter() }).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Bulk {
    /// Up to 500.
    ids: Vec<Uuid>,
    action: BulkAction,
}
/// A failure of one product does not stop the others.
#[utoipa::path(post, path = "/product-bulk", request_body = Bulk, responses((status = 200, body = BulkResult), (status = 422, body = Problem)))]
async fn bulk_products(State(web): State<Web>, Me(who): Me, Json(b): Json<Bulk>) -> Answer<BulkResult> {
    Ok(Json(web.app.execute(&who, &BulkEdit { ids: b.ids, action: b.action }).await?))
}

// ---------- Files ----------

/// All products that match as CSV, one line for a variant. The same file can be imported back, up to 64 MB of it.
#[utoipa::path(get, path = "/product-export", params(ExportParams), responses((status = 200, body = String, content_type = "text/csv")))]
async fn export_products(State(web): State<Web>, Me(who): Me, Query(p): Query<ExportParams>) -> std::result::Result<Response, Problem> {
    let export = Export::new(&web.app, &who, p.filter(), p.semicolon == Some(true), p.brief != Some(true)).await?;
    let name = format!("attachment; filename=\"products-{}.csv\"", web.app.now().0.strftime("%Y-%m-%d"));
    let parts = futures::stream::try_unfold(export, async |mut e| {
        let part = e.next().await.inspect_err(|e| tracing::error!(error = %e, "the export has broken off"))?;
        Ok::<_, rc_app::AppError>(part.map(|p| (p, e)))
    });
    let headers = [(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, name)];
    Ok((headers, Body::from_stream(parts)).into_response())
}

#[derive(ToSchema)]
#[allow(dead_code)]
struct TableForm {
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
}
/// Reads and checks a CSV file. Nothing changes until it is started.
#[utoipa::path(post, path = "/imports", request_body(content = TableForm, content_type = "multipart/form-data"), responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn upload_import(State(web): State<Web>, Me(who): Me, form: Multipart) -> Answer<Created> {
    let (name, data) = need(read_form(&web, &who, Permission::CatalogWrite, false, form).await?.0)?;
    Ok(Json(Created { id: upload(&web.app, &who, &name, data).await? }))
}
/// The last fifty.
#[utoipa::path(get, path = "/imports", responses((status = 200, body = Vec<ImportView>)))]
async fn list_imports(State(web): State<Web>, Me(who): Me) -> Answer<Vec<ImportView>> {
    Ok(Json(web.app.query(&who, &ListImports).await?))
}
#[utoipa::path(get, path = "/imports/{id}", params(("id" = Uuid, Path)), responses((status = 200, body = ImportView), (status = 404, body = Problem)))]
async fn get_import(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<ImportView> {
    Ok(Json(web.app.query(&who, &GetImport { id }).await?))
}
#[derive(Default, Deserialize, IntoParams)]
#[serde(default, deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct Rows {
    /// Only lines with errors.
    errors: Option<bool>,
    /// The last line of the previous page.
    after: Option<i32>,
}
/// A hundred lines at a time.
#[utoipa::path(get, path = "/imports/{id}/rows", params(("id" = Uuid, Path), Rows), responses((status = 200, body = Vec<ImportRowView>)))]
async fn import_rows(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Query(q): Query<Rows>) -> Answer<Vec<ImportRowView>> {
    let query = ListImportRows { id, only_errors: q.errors == Some(true), after: q.after.unwrap_or(0) };
    Ok(Json(web.app.query(&who, &query).await?))
}
#[utoipa::path(post, path = "/imports/{id}/start", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn start_import(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &StartImport { id }).await?;
    DONE
}
/// What has been done stays done.
#[utoipa::path(post, path = "/imports/{id}/cancel", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn cancel_import(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &CancelImport { id }).await?;
    DONE
}
