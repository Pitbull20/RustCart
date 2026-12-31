//! Keys of integrations.

use super::{Answer, DONE, Done};
use crate::error::{Json, Path};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::{Time, api_client};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new().routes(routes!(list_api_clients, create_api_client)).routes(routes!(revoke_api_client))
}

#[utoipa::path(get, path = "/api-clients", responses((status = 200, body = Vec<api_client::ApiClientView>)))]
async fn list_api_clients(State(web): State<Web>, Me(who): Me) -> Answer<Vec<api_client::ApiClientView>> {
    Ok(Json(web.app.query(&who, &api_client::ListApiClients).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct NewApiClient {
    name: String,
    permissions: Vec<String>,
    store_id: Option<Uuid>,
    expires_at: Option<Time>,
}
#[derive(Serialize, ToSchema)]
struct ApiKey {
    id: Uuid,
    /// Shown once.
    key: String,
}
#[utoipa::path(post, path = "/api-clients", request_body = NewApiClient, responses((status = 200, body = ApiKey), (status = 422, body = Problem)))]
async fn create_api_client(State(web): State<Web>, Me(who): Me, Json(b): Json<NewApiClient>) -> Answer<ApiKey> {
    let c = api_client::CreateApiClient { name: b.name, permissions: b.permissions, store_id: b.store_id, expires_at: b.expires_at };
    let (id, key) = web.app.execute(&who, &c).await?;
    Ok(Json(ApiKey { id, key }))
}
#[utoipa::path(delete, path = "/api-clients/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 404, body = Problem)))]
async fn revoke_api_client(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &api_client::RevokeApiClient { id }).await?;
    DONE
}
