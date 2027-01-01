//! Stores and settings of the core.

use super::{Answer, At, Created, DONE, Done, PutSettings};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::{settings, store};
use serde::Deserialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_stores, create_store))
        .routes(routes!(update_store))
        .routes(routes!(get_settings, put_settings))
}

#[utoipa::path(get, path = "/stores", responses((status = 200, body = Vec<store::StoreView>)))]
async fn list_stores(State(web): State<Web>, Me(who): Me) -> Answer<Vec<store::StoreView>> {
    Ok(Json(web.app.query(&who, &store::ListStores).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewStore {
    code: String,
    name: String,
    /// For example `uk` or `pt-BR`.
    locale: String,
    currency: String,
    timezone: String,
    /// Two letters, for example `UA`.
    country: Option<String>,
}
#[utoipa::path(post, path = "/stores", request_body = NewStore, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_store(State(web): State<Web>, Me(who): Me, Json(b): Json<NewStore>) -> Answer<Created> {
    let c =
        store::CreateStore { code: b.code, name: b.name, locale: b.locale, currency: b.currency, timezone: b.timezone, country: b.country };
    Ok(Json(Created { id: web.app.execute(&who, &c).await? }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchStore {
    name: Option<String>,
    status: Option<String>,
    timezone: Option<String>,
    domains: Option<Vec<String>>,
    /// The whole list; the default language has to stay.
    locales: Option<Vec<String>>,
    /// The whole list; the default currency has to stay.
    currencies: Option<Vec<String>>,
    /// `null` forgets it, and prices are shown as they are written.
    #[serde(default, deserialize_with = "rc_app::catalog::given")]
    #[schema(value_type = Option<String>)]
    country: Option<Option<String>>,
    show_prices_with_tax: Option<bool>,
    /// `line` or `document`.
    tax_rounding: Option<String>,
}
#[utoipa::path(patch, path = "/stores/{id}", request_body = PatchStore, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn update_store(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchStore>) -> Done {
    let c = store::UpdateStore {
        id,
        name: b.name,
        status: b.status,
        timezone: b.timezone,
        domains: b.domains,
        locales: b.locales,
        currencies: b.currencies,
        country: b.country,
        show_prices_with_tax: b.show_prices_with_tax,
        tax_rounding: b.tax_rounding,
    };
    web.app.execute(&who, &c).await?;
    DONE
}

#[utoipa::path(get, path = "/settings/{namespace}", params(("namespace" = String, Path), At), responses((status = 200, body = settings::SettingsView)))]
async fn get_settings(
    State(web): State<Web>,
    Me(who): Me,
    Path(namespace): Path<String>,
    Query(at): Query<At>,
) -> Answer<settings::SettingsView> {
    Ok(Json(web.app.query(&who, &settings::GetSettings { namespace, place: at.into() }).await?))
}
#[utoipa::path(put, path = "/settings/{namespace}", request_body = PutSettings, params(("namespace" = String, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn put_settings(State(web): State<Web>, Me(who): Me, Path(namespace): Path<String>, Json(b): Json<PutSettings>) -> Done {
    // Settings of modules have to be checked by their schema, and that is another address.
    if !namespace.starts_with("core.") {
        return Err(Problem::not_found());
    }
    web.app.execute(&who, &settings::PutCoreSettings { namespace, values: b.values, expected_version: b.version }).await?;
    DONE
}
