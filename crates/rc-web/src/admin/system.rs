//! Audit log and health.

use super::{Answer, DONE, Done};
use crate::error::{Json, Query};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::{audit, system};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(list_audit)).routes(routes!(health)).routes(routes!(resolve_failed))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
struct AuditQuery {
    /// Id of the last record of the previous page.
    before: Option<Uuid>,
    target_kind: Option<String>,
    target_id: Option<String>,
}
#[utoipa::path(get, path = "/audit", params(AuditQuery), responses((status = 200, body = Vec<audit::AuditRecord>)))]
async fn list_audit(State(web): State<Web>, Me(who): Me, Query(q): Query<AuditQuery>) -> Answer<Vec<audit::AuditRecord>> {
    Ok(Json(web.app.query(&who, &audit::ListAudit { before: q.before, target: q.target_kind.zip(q.target_id), limit: 50 }).await?))
}

#[utoipa::path(get, path = "/system/health", responses((status = 200, body = system::Health)))]
async fn health(State(web): State<Web>, Me(who): Me) -> Answer<system::Health> {
    Ok(Json(web.app.query(&who, &system::GetHealth).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Resolve {
    id: String,
    /// `false` drops it.
    retry: bool,
}
#[utoipa::path(post, path = "/system/failed", request_body = Resolve, responses((status = 204), (status = 404, body = Problem)))]
async fn resolve_failed(State(web): State<Web>, Me(who): Me, Json(b): Json<Resolve>) -> Done {
    web.app.execute(&who, &system::ResolveFailed { id: b.id, retry: b.retry }).await?;
    DONE
}
