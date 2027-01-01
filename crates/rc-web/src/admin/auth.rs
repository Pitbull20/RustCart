//! Signing in and one's own account.

use super::{Answer, DONE, Done};
use crate::error::Json;
use crate::session::{Me, set_cookie};
use crate::{Problem, Web};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rc_app::access::{Actor, Grant, Mfa};
use rc_app::{auth, staff};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

pub(super) fn router() -> OpenApiRouter<Web> {
    OpenApiRouter::new()
        .routes(routes!(sign_in))
        .routes(routes!(enter_code))
        .routes(routes!(sign_out))
        .routes(routes!(me))
        .routes(routes!(confirm))
        .routes(routes!(change_password))
        .routes(routes!(offer_totp))
        .routes(routes!(enable_totp, disable_totp))
        .routes(routes!(link_info))
        .routes(routes!(use_link))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct SignIn {
    email: String,
    password: String,
}
#[derive(Serialize, ToSchema)]
struct SignedIn {
    /// Ask for the code from the app next.
    needs_code: bool,
}
fn agent(h: &HeaderMap) -> Option<&str> {
    h.get(header::USER_AGENT)?.to_str().ok()
}
fn with_session(web: &Web, s: auth::SignedIn) -> Response {
    ([(header::SET_COOKIE, set_cookie(web, &s.token))], Json(SignedIn { needs_code: s.needs_code })).into_response()
}

#[utoipa::path(post, path = "/auth/sign-in", request_body = SignIn, responses((status = 200, body = SignedIn), (status = 422, body = Problem), (status = 429, body = Problem)))]
async fn sign_in(State(web): State<Web>, Me(who): Me, headers: HeaderMap, Json(b): Json<SignIn>) -> std::result::Result<Response, Problem> {
    let s = auth::sign_in(&web.app, &who, &b.email, b.password, agent(&headers)).await?;
    Ok(with_session(&web, s))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}
/// From the app, or one of the recovery codes.
#[utoipa::path(post, path = "/auth/code", request_body = Code, responses((status = 204), (status = 422, body = Problem)))]
async fn enter_code(State(web): State<Web>, Me(who): Me, Json(b): Json<Code>) -> Done {
    auth::enter_code(&web.app, &who, &b.code).await?;
    DONE
}

#[utoipa::path(post, path = "/auth/sign-out", responses((status = 204)))]
async fn sign_out(State(web): State<Web>, Me(who): Me) -> std::result::Result<Response, Problem> {
    if !matches!(who.actor, Actor::Anonymous) {
        web.app.execute(&who, &auth::SignOut).await?;
    }
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, set_cookie(&web, ""))]).into_response())
}

#[derive(Default, Serialize, ToSchema)]
struct Profile {
    /// `anonymous`, `needs_code` or `signed_in`.
    state: &'static str,
    id: Option<Uuid>,
    email: Option<String>,
    name: Option<String>,
    mfa: bool,
    /// What the UI should show. The server checks every request anyway.
    permissions: Vec<String>,
    /// Those of them that cover the whole business, not just some stores.
    everywhere: Vec<String>,
    /// And those that somebody has only in some stores.
    by_store: BTreeMap<Uuid, Vec<String>>,
}
#[utoipa::path(get, path = "/auth/me", responses((status = 200, body = Profile)))]
async fn me(State(web): State<Web>, Me(who): Me) -> Answer<Profile> {
    let Actor::Staff { id, mfa, grants, .. } = &who.actor else {
        return Ok(Json(Profile { state: "anonymous", ..Default::default() }));
    };
    if *mfa == Mfa::Pending {
        return Ok(Json(Profile { state: "needs_code", mfa: true, ..Default::default() }));
    }
    let (email, name) = staff::name_of(&web.app, *id).await?;
    let keys = |wanted: fn(&Grant) -> bool| -> Vec<String> {
        let all: BTreeSet<_> = grants.iter().filter(|g| wanted(g)).flat_map(|g| g.permissions.iter().cloned()).collect();
        all.into_iter().collect()
    };
    let mut by_store = BTreeMap::<Uuid, BTreeSet<String>>::new();
    for (store, g) in grants.iter().filter(|g| g.vendor.is_none()).filter_map(|g| Some((g.store?, g))) {
        by_store.entry(store).or_default().extend(g.permissions.iter().cloned());
    }
    Ok(Json(Profile {
        state: "signed_in",
        id: Some(*id),
        email: Some(email),
        name: Some(name),
        mfa: *mfa == Mfa::Passed,
        permissions: keys(|_| true),
        everywhere: keys(|g| g.store.is_none() && g.vendor.is_none()),
        by_store: by_store.into_iter().map(|(store, keys)| (store, keys.into_iter().collect())).collect(),
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Password {
    password: String,
}
/// Dangerous actions answer `confirm_required` until this has been called.
#[utoipa::path(post, path = "/auth/confirm", request_body = Password, responses((status = 204), (status = 422, body = Problem)))]
async fn confirm(State(web): State<Web>, Me(who): Me, Json(b): Json<Password>) -> Done {
    auth::confirm(&web.app, &who, b.password).await?;
    DONE
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ChangePassword {
    old: String,
    new: String,
}
#[utoipa::path(post, path = "/auth/password", request_body = ChangePassword, responses((status = 204), (status = 422, body = Problem)))]
async fn change_password(State(web): State<Web>, Me(who): Me, Json(b): Json<ChangePassword>) -> Done {
    auth::change_password(&web.app, &who, b.old, b.new).await?;
    DONE
}

#[utoipa::path(post, path = "/auth/totp/offer", responses((status = 200, body = auth::TotpOffer), (status = 403, body = Problem)))]
async fn offer_totp(State(web): State<Web>, Me(who): Me) -> Answer<auth::TotpOffer> {
    Ok(Json(auth::offer_totp(&web.app, &who).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct EnableTotp {
    offer: String,
    code: String,
}
#[derive(Serialize, ToSchema)]
struct RecoveryCodes {
    /// Shown once.
    codes: Vec<String>,
}
#[utoipa::path(put, path = "/auth/totp", request_body = EnableTotp, responses((status = 200, body = RecoveryCodes), (status = 422, body = Problem)))]
async fn enable_totp(State(web): State<Web>, Me(who): Me, Json(b): Json<EnableTotp>) -> Answer<RecoveryCodes> {
    Ok(Json(RecoveryCodes { codes: web.app.execute(&who, &auth::EnableTotp { offer: b.offer, code: b.code }).await? }))
}
#[utoipa::path(delete, path = "/auth/totp", responses((status = 204), (status = 403, body = Problem)))]
async fn disable_totp(State(web): State<Web>, Me(who): Me) -> Done {
    web.app.execute(&who, &auth::DisableTotp).await?;
    DONE
}

/// The token goes in the body, not in the address: addresses end up in logs.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Link {
    token: String,
}
#[utoipa::path(post, path = "/auth/link", request_body = Link, responses((status = 200, body = auth::LinkInfo), (status = 404, body = Problem)))]
async fn link_info(State(web): State<Web>, Json(b): Json<Link>) -> Answer<auth::LinkInfo> {
    Ok(Json(auth::link_info(&web.app, &b.token).await?))
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct UseLink {
    token: String,
    password: String,
    /// Only for the very first link, which creates the owner.
    email: Option<String>,
    name: Option<String>,
}
#[utoipa::path(post, path = "/auth/link/use", request_body = UseLink, responses((status = 200, body = SignedIn), (status = 422, body = Problem)))]
async fn use_link(
    State(web): State<Web>,
    Me(who): Me,
    headers: HeaderMap,
    Json(b): Json<UseLink>,
) -> std::result::Result<Response, Problem> {
    let s = auth::use_link(&web.app, &who, &b.token, b.password, b.email.zip(b.name), agent(&headers)).await?;
    Ok(with_session(&web, s))
}
