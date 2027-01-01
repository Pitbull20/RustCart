//! Modules.

use super::{Answer, At, Before, DONE, Done, PutSettings, need, read_form};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::{Multipart, State};
use rc_app::{AppError, Permission, settings};
use rc_modules::{CallContext, Inspection, InstallOptions, ModuleView};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_modules))
        .routes(routes!(module_settings, put_module_settings))
        .routes(routes!(switch_module))
        .routes(routes!(erase_module))
        .routes(routes!(module_log))
        .routes(routes!(module_page))
}
/// These take files.
pub(super) fn uploads() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(inspect_module)).routes(routes!(install_module))
}

#[utoipa::path(get, path = "/modules", responses((status = 200, body = Vec<ModuleView>)))]
async fn list_modules(State(web): State<Web>, Me(who): Me) -> Answer<Vec<ModuleView>> {
    Ok(Json(web.modules.list(&who).await?))
}
#[derive(ToSchema)]
#[allow(dead_code)]
struct PackageForm {
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// Permission keys the owner has agreed to, separated by commas.
    accept: Option<String>,
    /// `true` to install a package without a signature.
    allow_unsigned: Option<String>,
}
/// Templates are the business of the storefront, so modules themselves do not check them.
async fn checked(package: &bytes::Bytes) -> Result<(), AppError> {
    let package = package.clone();
    let done = tokio::task::spawn_blocking(move || crate::check_package(&package)).await.map_err(AppError::internal)?;
    done.map_err(|e| AppError::Invalid { code: "bad_package", field: None, detail: e })
}
/// What the package is and what it asks for. Installs nothing.
#[utoipa::path(post, path = "/modules/inspect", request_body(content = PackageForm, content_type = "multipart/form-data"), responses((status = 200, body = Inspection), (status = 422, body = Problem)))]
async fn inspect_module(State(web): State<Web>, Me(who): Me, form: Multipart) -> Answer<Inspection> {
    let (_, data) = need(read_form(&web, &who, Permission::ModuleManage, false, form).await?.0)?;
    checked(&data).await?;
    Ok(Json(web.modules.inspect(&who, &data).await?))
}
/// Installs a new module or updates an existing one.
#[utoipa::path(post, path = "/modules", request_body(content = PackageForm, content_type = "multipart/form-data"), responses((status = 200, body = ModuleView), (status = 422, body = Problem), (status = 409, body = Problem)))]
async fn install_module(State(web): State<Web>, Me(who): Me, form: Multipart) -> Answer<ModuleView> {
    let (file, rest) = read_form(&web, &who, Permission::ModuleManage, true, form).await?;
    let text = |k: &str| rest.get(k).and_then(Value::as_str).unwrap_or_default();
    let options = InstallOptions {
        accept: text("accept").split(',').filter(|s| !s.is_empty()).map(Into::into).collect(),
        allow_unsigned: text("allow_unsigned") == "true",
    };
    // On its own task: closing the browser tab must not leave the installation half-way.
    let (_, data) = need(file)?;
    checked(&data).await?;
    let modules = web.modules.clone();
    let done = tokio::spawn(async move { modules.install(&who, data, options).await });
    Ok(Json(done.await.map_err(|_| Problem::internal())??))
}
#[utoipa::path(get, path = "/modules/{id}/settings", params(("id" = String, Path), At), responses((status = 200, body = settings::SettingsView)))]
async fn module_settings(
    State(web): State<Web>,
    Me(who): Me,
    Path(id): Path<String>,
    Query(at): Query<At>,
) -> Answer<settings::SettingsView> {
    Ok(Json(web.app.query(&who, &settings::GetSettings { namespace: format!("{}{id}", settings::MODULE), place: at.into() }).await?))
}
/// Checked by the module's own schema. Fields marked `x-secret` are stored encrypted.
#[utoipa::path(put, path = "/modules/{id}/settings", request_body = PutSettings, params(("id" = String, Path), At), responses((status = 204), (status = 422, body = Problem)))]
async fn put_module_settings(
    State(web): State<Web>,
    Me(who): Me,
    Path(id): Path<String>,
    Query(at): Query<At>,
    Json(b): Json<PutSettings>,
) -> Done {
    web.modules.put_settings(&who, &id, at.into(), b.values, b.version).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum Switch {
    Enable,
    Disable,
    /// Back to the previous version.
    Rollback,
    /// Keeps all data.
    Uninstall,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SwitchModule {
    action: Switch,
}
#[utoipa::path(post, path = "/modules/{id}/state", request_body = SwitchModule, params(("id" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn switch_module(State(web): State<Web>, Me(who): Me, Path(id): Path<String>, Json(b): Json<SwitchModule>) -> Done {
    let modules = web.modules.clone();
    let done = tokio::spawn(async move {
        match b.action {
            Switch::Enable => modules.enable(&who, &id).await.map(drop),
            Switch::Disable => modules.disable(&who, &id).await,
            Switch::Rollback => modules.rollback(&who, &id).await.map(drop),
            Switch::Uninstall => modules.uninstall(&who, &id).await,
        }
    });
    done.await.map_err(|_| Problem::internal())??;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Erase {
    /// The id of the module, typed by hand.
    confirm: String,
}
/// Deletes everything the module has stored. Cannot be undone.
#[utoipa::path(post, path = "/modules/{id}/erase", request_body = Erase, params(("id" = String, Path)), responses((status = 204), (status = 409, body = Problem), (status = 422, body = Problem)))]
async fn erase_module(State(web): State<Web>, Me(who): Me, Path(id): Path<String>, Json(b): Json<Erase>) -> Done {
    web.modules.erase(&who, &id, &b.confirm).await?;
    DONE
}
#[utoipa::path(get, path = "/modules/{id}/log", params(("id" = String, Path), Before), responses((status = 200, body = Vec<rc_modules::LogView>)))]
async fn module_log(
    State(web): State<Web>,
    Me(who): Me,
    Path(id): Path<String>,
    Query(q): Query<Before>,
) -> Answer<Vec<rc_modules::LogView>> {
    Ok(Json(web.modules.log(&who, &id, q.before).await?))
}
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
struct PageQuery {
    store: Option<Uuid>,
    locale: Option<String>,
    cursor: Option<String>,
}
/// Data for a table described in the module's manifest: `{"columns": [...], "rows": [...], "next": …}`.
#[utoipa::path(get, path = "/modules/{id}/pages/{source}", params(("id" = String, Path), ("source" = String, Path), PageQuery), responses((status = 200, body = Object), (status = 503, body = Problem)))]
async fn module_page(
    State(web): State<Web>,
    Me(who): Me,
    Path((id, source)): Path<(String, String)>,
    Query(q): Query<PageQuery>,
) -> Answer<Value> {
    let ctx = CallContext {
        store_id: q.store.map(|s| s.to_string()).unwrap_or_default(),
        vendor_id: None,
        locale: q.locale.unwrap_or("en".into()),
        currency: String::new(),
        request_id: who.request_id.clone(),
        sandbox: false,
    };
    let query = serde_json::json!({ "cursor": q.cursor });
    Ok(Json(web.modules.page(&who, &id, &source, ctx, query).await?))
}
