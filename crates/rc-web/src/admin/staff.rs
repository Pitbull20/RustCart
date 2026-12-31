//! People and roles.

use super::{Answer, Created, DONE, Done};
use crate::error::{Json, Path};
use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use rc_app::{Permission, Scope, staff};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(list_staff, invite_staff))
        .routes(routes!(update_staff))
        .routes(routes!(reset_access))
        .routes(routes!(list_roles, create_role))
        .routes(routes!(update_role, delete_role))
        .routes(routes!(list_permissions))
}

#[utoipa::path(get, path = "/staff", responses((status = 200, body = Vec<staff::StaffView>)))]
async fn list_staff(State(web): State<Web>, Me(who): Me) -> Answer<Vec<staff::StaffView>> {
    Ok(Json(web.app.query(&who, &staff::ListStaff).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Invite {
    email: String,
    name: String,
    grants: Vec<staff::RoleGrant>,
}
#[derive(Serialize, ToSchema)]
struct Invited {
    id: Uuid,
    /// Send it to the person. Works once, for three days.
    link: String,
}
fn link(web: &Web, token: &str) -> String {
    // After `#` it is never sent to any server.
    format!("{}admin/link#{token}", web.config.public_url)
}
#[utoipa::path(post, path = "/staff", request_body = Invite, responses((status = 200, body = Invited), (status = 422, body = Problem)))]
async fn invite_staff(State(web): State<Web>, Me(who): Me, Json(b): Json<Invite>) -> Answer<Invited> {
    let (id, token) = web.app.execute(&who, &staff::InviteStaff { email: b.email, name: b.name, grants: b.grants }).await?;
    Ok(Json(Invited { id, link: link(&web, &token) }))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct PatchStaff {
    name: Option<String>,
    grants: Option<Vec<staff::RoleGrant>>,
    disabled: Option<bool>,
}
#[utoipa::path(patch, path = "/staff/{id}", request_body = PatchStaff, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn update_staff(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<PatchStaff>) -> Done {
    web.app.execute(&who, &staff::UpdateStaff { id, name: b.name, grants: b.grants, disabled: b.disabled }).await?;
    DONE
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ResetAccess {
    /// Also switch the second factor off: the person has lost the phone.
    drop_mfa: bool,
}
#[utoipa::path(post, path = "/staff/{id}/reset-access", request_body = ResetAccess, params(("id" = Uuid, Path)), responses((status = 200, body = Invited), (status = 422, body = Problem)))]
async fn reset_access(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<ResetAccess>) -> Answer<Invited> {
    let token = web.app.execute(&who, &staff::ResetAccess { id, drop_mfa: b.drop_mfa }).await?;
    Ok(Json(Invited { id, link: link(&web, &token) }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Role {
    name: String,
    permissions: Vec<String>,
}
#[utoipa::path(get, path = "/roles", responses((status = 200, body = Vec<staff::RoleView>)))]
async fn list_roles(State(web): State<Web>, Me(who): Me) -> Answer<Vec<staff::RoleView>> {
    Ok(Json(web.app.query(&who, &staff::ListRoles).await?))
}
#[utoipa::path(post, path = "/roles", request_body = Role, responses((status = 200, body = Created), (status = 422, body = Problem)))]
async fn create_role(State(web): State<Web>, Me(who): Me, Json(b): Json<Role>) -> Answer<Created> {
    Ok(Json(Created { id: web.app.execute(&who, &staff::SaveRole { id: None, name: b.name, permissions: b.permissions }).await? }))
}
#[utoipa::path(put, path = "/roles/{id}", request_body = Role, params(("id" = Uuid, Path)), responses((status = 204), (status = 422, body = Problem)))]
async fn update_role(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>, Json(b): Json<Role>) -> Done {
    web.app.execute(&who, &staff::SaveRole { id: Some(id), name: b.name, permissions: b.permissions }).await?;
    DONE
}
#[utoipa::path(delete, path = "/roles/{id}", params(("id" = Uuid, Path)), responses((status = 204), (status = 409, body = Problem)))]
async fn delete_role(State(web): State<Web>, Me(who): Me, Path(id): Path<Uuid>) -> Done {
    web.app.execute(&who, &staff::DeleteRole { id }).await?;
    DONE
}
#[derive(Serialize, ToSchema)]
struct PermissionView {
    key: String,
    /// Needs a second factor by default.
    strong: bool,
}
/// Everything a role may contain, including what installed modules have added.
#[utoipa::path(get, path = "/permissions", responses((status = 200, body = Vec<PermissionView>)))]
async fn list_permissions(State(web): State<Web>, Me(who): Me) -> Answer<Vec<PermissionView>> {
    web.app.authorize(&who, Permission::Myself, Scope::All, false).await?;
    let core = Permission::ALL.iter().map(|p| PermissionView { key: p.key().into(), strong: p.strong() });
    let modules = web.modules.permissions().into_iter().map(|key| PermissionView { key, strong: false });
    Ok(Json(core.chain(modules).collect()))
}
