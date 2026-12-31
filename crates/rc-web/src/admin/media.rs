//! Files.

use super::{Answer, Before, Created, DONE, Done, need, read_form};
use crate::error::{Json, Path, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::{Multipart, State};
use rc_app::{Permission, media};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(list_media)).routes(routes!(delete_media)).routes(routes!(media_link))
}
/// These take files.
pub(super) fn uploads() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(upload_media))
}

#[utoipa::path(get, path = "/media", params(Before), responses((status = 200, body = Vec<media::MediaView>)))]
async fn list_media(State(web): State<Web>, Me(who): Me, Query(q): Query<Before>) -> Answer<Vec<media::MediaView>> {
    Ok(Json(web.app.query(&who, &media::ListMedia { before: q.before, limit: 60 }).await?))
}
#[derive(ToSchema)]
#[allow(dead_code)]
struct UploadForm {
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// `true` for files that are given out only by temporary links.
    private: Option<String>,
}
#[utoipa::path(post, path = "/media", request_body(content = UploadForm, content_type = "multipart/form-data"), responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn upload_media(State(web): State<Web>, Me(who): Me, form: Multipart) -> Answer<Created> {
    let (file, rest) = read_form(&web, &who, Permission::MediaWrite, false, form).await?;
    let (name, data) = need(file)?;
    let private = rest.get("private").is_some_and(|v| v == "true");
    Ok(Json(Created { id: media::upload(&web.app, &who, &name, private, data).await? }))
}
#[utoipa::path(delete, path = "/media/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn delete_media(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &media::DeleteMedia { id }).await?;
    DONE
}
#[derive(Serialize, ToSchema)]
struct MediaLink {
    url: String,
}
/// A temporary link to a private file, valid for five minutes.
#[utoipa::path(post, path = "/media/{id}/link", params(("id" = Uuid, Path)), responses((status = 200, body = MediaLink)))]
async fn media_link(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Answer<MediaLink> {
    let (until, sig) = media::link(&web.app, &who, id, jiff::SignedDuration::from_mins(5)).await?;
    Ok(Json(MediaLink { url: format!("/files/{id}?until={until}&sig={sig}") }))
}
