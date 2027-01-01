//! Admin API, `/api/admin/v1`. Thin on purpose: rights and rules live in `rc-app`, so there is nothing
//! to forget here.

mod auth;
mod catalog;
mod content;
mod keys;
mod media;
mod modules;
mod orders;
mod products;
mod sales;
mod staff;
mod stores;
mod system;
mod taxes;
mod themes;

use crate::error::Json;
use crate::{Problem, Web};
use axum::extract::{DefaultBodyLimit, Multipart};
use axum::http::StatusCode;
use bytes::Bytes;
use rc_app::settings::Place;
use rc_app::{AppError, Permission, Scope, Who};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use uuid::Uuid;

type Answer<T> = std::result::Result<Json<T>, Problem>;
type Done = std::result::Result<StatusCode, Problem>;
const DONE: Done = Ok(StatusCode::NO_CONTENT);

#[derive(OpenApi)]
#[openapi(info(title = "RustCart Admin API", version = "1"), components(schemas(Problem)))]
struct Doc;

pub fn router() -> OpenApiRouter<Web> {
    let api = auth::router()
        .merge(staff::router())
        .merge(keys::router())
        .merge(stores::router())
        .merge(catalog::router())
        .merge(products::router())
        .merge(sales::router())
        .merge(orders::router())
        .merge(content::router())
        .merge(themes::router())
        .merge(taxes::router())
        .merge(media::router())
        .merge(system::router())
        .merge(modules::router());
    // Files are larger than anything else.
    let uploads = media::uploads().merge(modules::uploads()).merge(products::uploads()).layer(DefaultBodyLimit::max(70 << 20));
    OpenApiRouter::with_openapi(Doc::openapi()).nest("/api/admin/v1", api.merge(uploads))
}

// ---------- Shared by several groups ----------

#[derive(Serialize, ToSchema)]
pub(super) struct Created {
    pub(super) id: Uuid,
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub(super) struct At {
    /// Nothing means common for all stores.
    pub(super) store: Option<Uuid>,
}
impl From<At> for Place {
    fn from(a: At) -> Self {
        Place { store: a.store, vendor: None }
    }
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PutSettings {
    /// `null` removes the value, and the inherited one is in force again.
    #[schema(value_type = Object)]
    pub(super) values: Map<String, Value>,
    /// From the last read; protects from overwriting somebody else's changes.
    pub(super) version: Option<i64>,
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub(super) struct Before {
    /// Id of the last record of the previous page.
    pub(super) before: Option<Uuid>,
}

/// Fields of a form with one file and a few texts. A form takes tens of megabytes of memory, so the right
/// to send it is checked before the first byte is read.
pub(super) async fn read_form(
    web: &Web,
    who: &Who,
    permission: Permission,
    confirm: bool,
    mut form: Multipart,
) -> std::result::Result<(Option<(String, Bytes)>, Map<String, Value>), Problem> {
    web.app.authorize(who, permission, Scope::All, confirm).await?;
    let bad = |e: axum::extract::multipart::MultipartError| Problem::from(AppError::invalid("bad_form", None, e.body_text()));
    let (mut file, mut rest) = (None, Map::new());
    while let Some(f) = form.next_field().await.map_err(bad)? {
        let name = f.name().unwrap_or_default().to_string();
        if name == "file" {
            let original = f.file_name().unwrap_or_default().to_string();
            file = Some((original, f.bytes().await.map_err(bad)?));
        } else {
            rest.insert(name, f.text().await.map_err(bad)?.into());
        }
    }
    Ok((file, rest))
}
pub(super) fn need<T>(file: Option<T>) -> std::result::Result<T, Problem> {
    file.ok_or_else(|| AppError::invalid("required", "file", "choose a file").into())
}
