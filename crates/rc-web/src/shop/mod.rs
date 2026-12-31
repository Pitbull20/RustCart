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
use rc_app::content::layout::{self, PageKind, Preview, Whereabouts};
use rc_app::storefront::{self, Blocks, Found, Target, Tree, Visit};
use rc_app::{App, AppError, Permission, Scope, Who};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use uuid::Uuid;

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
    let currency = place.query.currency.clone().or_else(|| cookie(headers, "currency"));
    let mut v = Visit::new(&web.app, front, &place.locale, currency.as_deref())?;
    if place.query.currency.is_some() {
        return Ok(remember_currency(&v, &place));
    }
    if let Some(r) = robots::serve(&web.app, &v, &site, &place).await? {
        return Ok(r);
    }
    let open = v.front.status == "live";
    // Whoever writes texts has to see them in the shop as much as whoever fills the catalogue.
    let may = |p| who.actor.may(p, Scope::Store(v.front.id));
    let insider = open || may(Permission::CatalogRead) || may(Permission::ContentRead);
    if !insider && place.query.draft.is_none() {
        return closed(web, &v);
    }
    let asked = Asked::find(&web.app, &v, &place.path).await?;
    let page = asked.page();
    let preview = match (&place.query.draft, page) {
        (Some(signature), Some((kind, entity))) => {
            layout::preview(&web.app, Whereabouts { store: v.front.id, kind, entity }, signature).await?
        }
        _ => None,
    };
    // A shop that is not open yet is shown to those who have been given a link, and only the pages that it is for.
    if !insider && preview.is_none() {
        return closed(web, &v);
    }
    if let Some((kind, entity)) = page {
        v.arrange(kind, entity, preview.as_ref().and_then(|p| p.slots.as_ref()));
    }
    Shop { web, who, v: &v, site: &site, place: &place, preview }.page(asked).await
}

/// Words of owners, ready for templates. Making them ready takes longer than using them.
#[derive(Clone, Default)]
pub struct Words(Arc<Mutex<Ready>>);
type Ready = HashMap<(Uuid, String), (i64, Arc<rc_theme::OwnWords>)>;
impl Words {
    fn of(&self, v: &Visit) -> Option<Arc<rc_theme::OwnWords>> {
        let words = v.front.look.words(&v.locale)?;
        let (key, version) = ((v.front.id, v.locale.clone()), v.front.look_version);
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, ready)) = all.get(&key).filter(|w| w.0 == version) {
            return Some(ready.clone());
        }
        let ready = Arc::new(rc_theme::OwnWords::new(&v.locale, words.iter()));
        all.insert(key, (version, ready.clone()));
        Some(ready)
    }
}

/// What the address leads to.
enum Asked {
    Home,
    Results,
    Suggestions,
    Thing(Target),
    Nothing,
}
impl Asked {
    async fn find(app: &App, v: &Visit, path: &str) -> Result<Self, AppError> {
        let path = path.to_lowercase();
        Ok(match path.strip_prefix(storefront::SEARCH) {
            _ if path.is_empty() => Asked::Home,
            Some("") => Asked::Results,
            Some("/suggest") => Asked::Suggestions,
            _ => storefront::resolve(app, v.front.id, &path).await?.map_or(Asked::Nothing, Asked::Thing),
        })
    }
    /// For pages that the owner may put blocks on.
    fn page(&self) -> Option<(PageKind, Option<Uuid>)> {
        Some(match self {
            Asked::Home => (PageKind::Home, None),
            Asked::Results => (PageKind::Search, None),
            Asked::Thing(Target::Category(id)) => (PageKind::Category, Some(*id)),
            Asked::Thing(Target::Product(id)) => (PageKind::Product, Some(*id)),
            Asked::Thing(Target::Page(id)) => (PageKind::Page, Some(*id)),
            Asked::Suggestions | Asked::Nothing => return None,
        })
    }
}

/// One request for a page.
struct Shop<'a> {
    web: &'a Web,
    who: &'a Who,
    v: &'a Visit,
    site: &'a head::Site,
    place: &'a Place,
    /// The visitor has a signature for what has not been published.
    preview: Option<Preview>,
}
impl Shop<'_> {
    fn may(&self, permission: Permission) -> bool {
        self.who.actor.may(permission, Scope::Store(self.v.front.id))
    }
    async fn page(&self, asked: Asked) -> Result<Response, AppError> {
        let (app, v, place) = (&self.web.app, self.v, self.place);
        match asked {
            Asked::Home => {
                let tree = storefront::menu(app, v).await?;
                self.show_with("home", head::home(v, self.site), &tree, &()).await
            }
            Asked::Results => self.results().await,
            Asked::Suggestions => {
                let found = storefront::suggest(app, v, &place.query.words).await?;
                self.show(StatusCode::OK, "suggest", head::plain(v), &Tree::default(), &Suggestions::new(&found))
            }
            Asked::Thing(Target::Category(id)) => {
                let look = &place.query.look;
                let Some(p) = storefront::category(app, v, id, look).await? else { return self.missing().await };
                if let Some(r) = self.elsewhere(&p.url) {
                    return Ok(r);
                }
                let at = Address { url: &p.url, words: "", picked: &p.shelf.filters.picked, sort: look.sort };
                let view = Listing::new(&p, &p.shelf, &p.tree.children, at);
                self.show_with("category", head::category(v, self.site, &p, look), &p.tree, &view).await
            }
            Asked::Thing(Target::Product(id)) => {
                match storefront::product(app, v, id, place.query.sku.as_deref(), self.may(Permission::CatalogRead)).await? {
                    Some(Found::Page(p)) => match self.elsewhere(&p.url) {
                        Some(r) => Ok(r),
                        None => self.show_with("product", head::product(v, self.site, &p), &p.tree, &p).await,
                    },
                    Some(Found::Gone { tree }) => {
                        let model = page::Gone { instead: tree.crumbs.last() };
                        self.show(StatusCode::GONE, "gone", head::plain(v), &tree, &model)
                    }
                    None => self.missing().await,
                }
            }
            Asked::Thing(Target::Page(id)) => {
                // Whoever may show its blocks to a friend may show the page itself too: it is the same right.
                let drafts = self.may(Permission::ContentRead) || self.preview.as_ref().is_some_and(|p| p.exact);
                match storefront::text_page(app, v, id, drafts).await? {
                    Some(p) => match self.elsewhere(&p.url) {
                        Some(r) => Ok(r),
                        None => self.show_with("page", head::text_page(v, self.site, &p), &p.tree, &p).await,
                    },
                    None => self.missing().await,
                }
            }
            Asked::Nothing => self.missing().await,
        }
    }

    async fn results(&self) -> Result<Response, AppError> {
        let (v, look, words) = (self.v, &self.place.query.look, &self.place.query.words);
        let Some(p) = storefront::results(&self.web.app, v, words, look).await? else { return self.missing().await };
        let at = Address { url: &p.url, words, picked: &p.shelf.filters.picked, sort: look.sort };
        self.show_with("search", head::results(v, words), &p.tree, &Listing::new(&p, &p.shelf, &[], at)).await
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
    /// A page that the owner may put blocks on.
    async fn show_with(&self, name: &str, mut head: head::Head, tree: &Tree, model: &impl Serialize) -> Result<Response, AppError> {
        head.noindex |= self.preview.is_some();
        let draft = self.preview.as_ref().is_some_and(|p| p.draft);
        let blocks = storefront::blocks(&self.web.app, self.v, tree).await?;
        render(self.web, self.v, StatusCode::OK, name, &View::new(self.v, self.place, tree, head, (&blocks, draft), model))
    }
    fn show(&self, status: StatusCode, name: &str, head: head::Head, tree: &Tree, model: &impl Serialize) -> Result<Response, AppError> {
        render(self.web, self.v, status, name, &View::new(self.v, self.place, tree, head, (&Blocks::new(), false), model))
    }
}

fn render(web: &Web, v: &Visit, status: StatusCode, name: &str, model: &impl Serialize) -> Result<Response, AppError> {
    let html = web.theme.current().render(name, model, web.words.of(v)).map_err(AppError::internal)?;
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
    let mut r = render(web, v, status, "closed", &page::Closed::new(v, head::plain(v)))?;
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
