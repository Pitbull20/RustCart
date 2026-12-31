//! Who is asking: a session cookie of a person or a key of an integration.

use crate::{Problem, Web};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use ipnetwork::IpNetwork;
use rc_app::{Actor, AppError, Who, api_client, auth};
use std::net::{IpAddr, SocketAddr};
use uuid::Uuid;

/// `__Host-` makes the browser itself refuse the cookie from subdomains and over plain HTTP.
fn cookie_name(secure: bool) -> &'static str {
    if secure { "__Host-rustcart" } else { "rustcart" }
}
pub fn set_cookie(web: &Web, token: &str) -> HeaderValue {
    let secure = web.config.secure();
    let age = if token.is_empty() { 0 } else { 7 * 24 * 3600 };
    let text = format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}",
        cookie_name(secure),
        if secure { "; Secure" } else { "" }
    );
    HeaderValue::from_str(&text).expect("the token is base64")
}
pub fn cookie<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(name)?.strip_prefix('='))
}

/// The nearest address in the chain that is not one of our proxies. Anything further to the left may be made up.
fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNetwork]) -> IpAddr {
    let mut ip = peer.to_canonical();
    let chain: Vec<&str> = headers.get_all("x-forwarded-for").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).collect();
    for next in chain.iter().rev() {
        if !trusted.iter().any(|n| n.contains(ip)) {
            break;
        }
        match next.trim().parse::<IpAddr>() {
            Ok(n) => ip = n.to_canonical(),
            Err(_) => break,
        }
    }
    ip
}

/// Runs before every handler: finds out who is asking and refuses requests forged by other sites.
pub async fn guard(State(web): State<Web>, mut req: Request, next: Next) -> Result<Response, Problem> {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
    let mut who = Who {
        actor: Actor::Anonymous,
        request_id: Uuid::now_v7().to_string(),
        ip: peer.map(|p| client_ip(p, req.headers(), &web.config.trusted_proxies)),
    };
    let changes = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    // Other kinds are not for us: a proxy may ask for a password of its own before letting people in.
    let bearer = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()?.strip_prefix("Bearer ").map(str::to_string));
    if let Some(key) = bearer {
        // Browsers never add this header by themselves, so such a request cannot be forged.
        who.actor = api_client::authenticate(&web.app, &who, &key).await?;
    } else {
        if changes && req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) != Some(web.config.origin().as_str()) {
            return Err(Problem::forbidden("bad_origin", "the request must come from the address in public_url"));
        }
        if let Some(token) = cookie(req.headers(), cookie_name(web.config.secure())) {
            who.actor = match auth::authenticate(&web.app, token).await {
                Ok(a) => a,
                // An expired cookie must not get in the way of signing in again.
                Err(AppError::Unauthenticated) => Actor::Anonymous,
                Err(e) => return Err(e.into()),
            };
        }
    }
    let id = HeaderValue::from_str(&who.request_id).expect("uuid");
    req.extensions_mut().insert(who);
    let mut response = next.run(req).await;
    response.headers_mut().insert("x-request-id", id);
    Ok(response)
}

/// Handlers take this to know who is asking.
pub struct Me(pub Who);
impl<S: Send + Sync> FromRequestParts<S> for Me {
    type Rejection = Problem;
    async fn from_request_parts(p: &mut Parts, _: &S) -> Result<Self, Problem> {
        p.extensions.get::<Who>().cloned().map(Me).ok_or_else(Problem::internal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwarded_address_is_believed_only_from_our_proxies() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let headers = |v: &str| HeaderMap::from_iter([("x-forwarded-for".parse().unwrap(), v.parse().unwrap())]);
        let ours = ["10.0.0.0/30".parse().unwrap()];
        assert_eq!(client_ip(ip("203.0.113.9"), &headers("1.1.1.1"), &ours), ip("203.0.113.9"));
        assert_eq!(client_ip(ip("10.0.0.1"), &headers("6.6.6.6, 198.51.100.7"), &ours), ip("198.51.100.7"), "6.6.6.6 is made up");
        assert_eq!(client_ip(ip("10.0.0.1"), &headers("198.51.100.7, 10.0.0.2"), &ours), ip("198.51.100.7"));
        assert_eq!(client_ip(ip("::ffff:10.0.0.1"), &headers("198.51.100.7"), &ours), ip("198.51.100.7"));
        assert_eq!(client_ip(ip("10.0.0.1"), &headers("garbage"), &ours), ip("10.0.0.1"));
    }
}
