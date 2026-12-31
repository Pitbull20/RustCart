//! The storefront: pages for people, made on the server. Any address that belongs to nothing else comes here.

mod head;
mod page;
mod place;
mod robots;

use crate::session::Me;
use crate::{Problem, Web};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use page::{Address, Listing, Suggestions, View};
use place::Place;
use rc_app::storefront::{self, Found, Target, Tree, Visit};
use rc_app::{AppError, Who};
use serde::Serialize;

/// Scripts and styles only from the theme. Pictures in descriptions may come from other sites.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' https: data:; media-src 'self'; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";
/// A year.
const CURRENCY_COOKIE_AGE: u32 = 365 * 24 * 3600;

pub async fn serve(State(web): State<Web>, Me(who): Me, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path();
    if !matches!(method, Method::GET | Method::HEAD) || ["/api/", "/files/", "/admin/"].iter().any(|p| path.starts_with(p)) {
        return Problem::not_found().into_response();
    }
    match answer(&web, &who, &uri, &headers).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, path, "a page of the storefront has failed");
            broken(&e)
        }
    }
}
/// The theme or the database may be what is broken, so this page needs neither.
fn broken(e: &AppError) -> Response {
    // Only in a debug build: whoever changes the theme wants to see the line with the mistake.
    let why = if cfg!(debug_assertions) { format!("\n\n{e}") } else { String::new() };
    if let AppError::Unavailable(_) = e {
        let text = format!("There are too many visitors right now. Please try again in a moment.{why}");
        return (StatusCode::SERVICE_UNAVAILABLE, [(header::RETRY_AFTER, "5")], text).into_response();
    }
    let text = format!("Something went wrong. Please try again in a few minutes.{why}");
    (StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
}

async fn answer(web: &Web, who: &Who, uri: &Uri, headers: &HeaderMap) -> Result<Response, AppError> {
    let host = host(uri, headers);
    let main = web.config.public_url.host_str() == Some(host.as_str());
    let Some(front) = storefront::find(&web.app, &host, main).await? else {
        return Ok(if main && uri.path() == "/" {
            redirect(StatusCode::TEMPORARY_REDIRECT, "/admin/")
        } else {
            (StatusCode::NOT_FOUND, "There is no shop at this address.").into_response()
        });
    };
    let site = head::Site::new(&web.config.public_url, front.domain.as_deref());
    if front.domain.as_ref().is_some_and(|d| *d != host) {
        let rest = uri.path_and_query().map_or("/", |p| p.as_str());
        return Ok(redirect(StatusCode::MOVED_PERMANENTLY, &format!("{}{rest}", site.origin)));
    }
    let place = match Place::read(&front, uri) {
        Ok(p) => p,
        Err(other) => return Ok(redirect(StatusCode::MOVED_PERMANENTLY, &other)),
    };
    let staff = who.actor.may(rc_app::Permission::CatalogRead, rc_app::Scope::Store(front.id));
    let currency = place.query.currency.clone().or_else(|| cookie(headers, "currency"));
    let v = Visit::new(&web.app, front, &place.locale, currency.as_deref())?;
    if place.query.currency.is_some() {
        return Ok(remember_currency(&v, &place));
    }
    if let Some(r) = robots::serve(&web.app, &v, &site, &place).await? {
        return Ok(r);
    }
    let open = v.front.status == "live";
    if !open && !staff {
        return closed(web, &v);
    }
    let shop = Shop { web, v: &v, site: &site, place: &place, staff: !open };
    shop.page(staff).await
}

/// One request for a page.
struct Shop<'a> {
    web: &'a Web,
    v: &'a Visit,
    site: &'a head::Site,
    place: &'a Place,
    /// The store is not open, and this person sees it only because they work here.
    staff: bool,
}
impl Shop<'_> {
    async fn page(&self, staff: bool) -> Result<Response, AppError> {
        let (app, v, place) = (&self.web.app, self.v, self.place);
        if place.path.is_empty() {
            let p = storefront::home(app, v).await?;
            return self.show(StatusCode::OK, "home", head::home(v, self.site), &p.tree, &p);
        }
        let path = place.path.to_lowercase();
        match path.strip_prefix(storefront::SEARCH) {
            Some("") => return self.results().await,
            Some("/suggest") => {
                let found = storefront::suggest(app, v, &place.query.words).await?;
                return self.show(StatusCode::OK, "suggest", head::plain(v), &Tree::default(), &Suggestions::new(&found));
            }
            _ => {}
        }
        match storefront::resolve(app, v.front.id, &path).await? {
            Some(Target::Category(id)) => {
                let look = &place.query.look;
                let Some(p) = storefront::category(app, v, id, look).await? else { return self.missing().await };
                if let Some(r) = self.elsewhere(&p.url) {
                    return Ok(r);
                }
                let at = Address { url: &p.url, words: "", picked: &p.shelf.filters.picked, sort: look.sort };
                let view = Listing::new(&p, &p.shelf, &p.tree.children, at);
                self.show(StatusCode::OK, "category", head::category(v, self.site, &p, look), &p.tree, &view)
            }
            Some(Target::Product(id)) => match storefront::product(app, v, id, place.query.sku.as_deref(), staff).await? {
                Some(Found::Page(p)) => match self.elsewhere(&p.url) {
                    Some(r) => Ok(r),
                    None => self.show(StatusCode::OK, "product", head::product(v, self.site, &p), &p.tree, &p),
                },
                Some(Found::Gone { tree }) => {
                    let model = page::Gone { instead: tree.crumbs.last() };
                    self.show(StatusCode::GONE, "gone", head::plain(v), &tree, &model)
                }
                None => self.missing().await,
            },
            None => self.missing().await,
        }
    }

    async fn results(&self) -> Result<Response, AppError> {
        let (v, look, words) = (self.v, &self.place.query.look, &self.place.query.words);
        let Some(p) = storefront::results(&self.web.app, v, words, look).await? else { return self.missing().await };
        let at = Address { url: &p.url, words, picked: &p.shelf.filters.picked, sort: look.sort };
        self.show(StatusCode::OK, "search", head::results(v, words), &p.tree, &Listing::new(&p, &p.shelf, &[], at))
    }
    /// There is one address for every page in every language. All others lead to it.
    fn elsewhere(&self, right: &str) -> Option<Response> {
        let here = self.v.link(&self.place.path);
        (here != right).then(|| redirect(StatusCode::MOVED_PERMANENTLY, &format!("{right}{}", self.place.query.raw)))
    }
    async fn missing(&self) -> Result<Response, AppError> {
        let tree = storefront::menu(&self.web.app, self.v).await?;
        self.show(StatusCode::NOT_FOUND, "missing", head::plain(self.v), &tree, &())
    }
    fn show(
        &self,
        status: StatusCode,
        name: &str,
        head: head::Head,
        tree: &storefront::Tree,
        model: &impl Serialize,
    ) -> Result<Response, AppError> {
        let view = View::new(self.v, self.place, tree, head, self.staff, model);
        render(self.web, status, name, &view)
    }
}

fn render(web: &Web, status: StatusCode, name: &str, model: &impl Serialize) -> Result<Response, AppError> {
    let html = web.theme.current().render(name, model).map_err(AppError::internal)?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY)),
        // Prices depend on a cookie, and staff see more than others. Without `no-store` going back is instant.
        (header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
    ];
    Ok((status, headers, html).into_response())
}
/// A store that is being prepared, repaired or has been closed for good.
fn closed(web: &Web, v: &Visit) -> Result<Response, AppError> {
    let forever = v.front.status == "closed";
    let status = if forever { StatusCode::GONE } else { StatusCode::SERVICE_UNAVAILABLE };
    let mut r = render(web, status, "closed", &page::Closed::new(v, head::plain(v)))?;
    if !forever {
        r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("3600"));
    }
    Ok(r)
}

/// `?currency=EUR` is a link that works without scripts: it leaves a cookie and goes back to the same page.
fn remember_currency(v: &Visit, place: &Place) -> Response {
    let mut r = redirect(StatusCode::SEE_OTHER, &format!("{}{}", v.link(&place.path), place.query.for_currency()));
    let cookie = format!("currency={}; Path=/; Max-Age={CURRENCY_COOKIE_AGE}; SameSite=Lax; HttpOnly", v.currency.code());
    if let Ok(c) = HeaderValue::from_str(&cookie) {
        r.headers_mut().insert(header::SET_COOKIE, c);
    }
    r
}
/// Inside of the shop, or to its other domain.
fn redirect(status: StatusCode, to: &str) -> Response {
    let outside = to.strip_prefix('/').is_some_and(|rest| rest.starts_with(['/', '\\']));
    match HeaderValue::from_str(to) {
        Ok(to) if !outside => (status, [(header::LOCATION, to)]).into_response(),
        _ => Problem::not_found().into_response(),
    }
}
fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    crate::session::cookie(h, name).map(str::to_string)
}
/// Without the port, in lower case.
fn host(uri: &Uri, headers: &HeaderMap) -> String {
    let given = uri.host().map(str::to_string).or_else(|| Some(headers.get(header::HOST)?.to_str().ok()?.to_string()));
    let given = given.unwrap_or_default().to_lowercase();
    // `[::1]:8080`, `shop.example:8080`, `shop.example.`
    let name = given.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(given.as_str(), |x| x.0);
    name.trim_end_matches('.').to_string()
}

/// Files of the theme. Their names contain a fingerprint, so they may be kept forever.
pub async fn asset(State(web): State<Web>, crate::error::Path(name): crate::error::Path<String>) -> Response {
    let Some(a) = web.theme.current().asset(&name) else { return Problem::not_found().into_response() };
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static(a.mime)),
        (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
    ];
    (headers, a.data).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_is_a_plain_name() {
        let h = |v: &str| host(&Uri::from_static("/x"), &HeaderMap::from_iter([(header::HOST, v.parse().unwrap())]));
        assert_eq!(h("Shop.Example:8080"), "shop.example");
        assert_eq!((h("shop.example."), h("[::1]:80")), ("shop.example".into(), "[::1]".into()));
        assert_eq!(host(&"https://a.example/x".parse().unwrap(), &HeaderMap::new()), "a.example", "HTTP/2 has it in the address");
    }
}
