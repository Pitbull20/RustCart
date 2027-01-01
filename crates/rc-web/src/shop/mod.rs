//! The storefront: pages for people, made on the server. Any address that belongs to nothing else comes here.

mod act;
mod dress;
pub mod guests;
mod head;
pub mod letters;
mod page;
pub mod pay;
mod place;
mod robots;

use crate::measure::PageShown;
use crate::session::Me;
use crate::{Problem, Web};
use axum::Extension;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use dress::Dress;
pub use dress::Wardrobe;
use guests::Guests;
pub use guests::check_package;
use page::{Address, Listing, Suggestions, View};
use place::Place;
use rc_app::content::layout::{self, PageKind, Preview, Whereabouts};
use rc_app::order::payment::{self, Next, Step};
use rc_app::order::{self, Holder};
use rc_app::storefront::{self, Blocks, Checkout, Found, SortBy, Target, Tree, Visit};
use rc_app::{App, AppError, Permission, Scope, Who};
use rc_theme::OfStore;
use serde::Serialize;
use std::borrow::Cow;
use std::sync::{Mutex, PoisonError};
use uuid::Uuid;

/// Scripts and styles only from the theme. Pictures in descriptions may come from other sites.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' https: data:; media-src 'self'; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";
/// A year.
const CURRENCY_COOKIE_AGE: u32 = 365 * 24 * 3600;

pub async fn serve(State(web): State<Web>, Me(who): Me, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let path = uri.path();
    let form = (method == Method::POST).then_some(body);
    if !(form.is_some() || matches!(method, Method::GET | Method::HEAD))
        || ["/api/", "/files/", "/admin/"].iter().any(|p| path.starts_with(p))
    {
        return Problem::not_found().into_response();
    }
    match answer(&web, &who, &uri, &headers, form.as_deref()).await {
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

async fn answer(web: &Web, who: &Who, uri: &Uri, headers: &HeaderMap, form: Option<&[u8]>) -> Result<Response, AppError> {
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
    if let Some(cookie) = dress::trial_cookie(web, &v, &place) {
        return Ok(back_with(&v, &place, &cookie));
    }
    if let Some(r) = robots::serve(&web.app, &v, &site, &place).await? {
        return Ok(r);
    }
    let open = v.front.status == "live";
    // Whoever writes texts has to see them in the shop as much as whoever fills the catalogue.
    let may = |p| who.actor.may(p, Scope::Store(v.front.id));
    let insider = open || may(Permission::CatalogRead) || may(Permission::ContentRead);
    if !insider && place.query.draft.is_none() {
        return closed(web, &v, headers).await;
    }
    let asked = Asked::find(&web.app, &v, &place.path).await?;
    if let Some(form) = form {
        return match asked {
            Asked::Cart if insider => act::act(web, who, &v, &place, headers, form).await,
            Asked::Checkout if insider => act::order(web, who, &v, headers, form).await,
            Asked::Order(id, holder) => pay::act(web, who, &v, (id, holder), headers, form).await,
            _ => Ok(Problem::not_found().into_response()),
        };
    }
    let page = asked.page();
    let preview = match (&place.query.draft, page) {
        (Some(signature), Some((kind, entity))) => {
            layout::preview(&web.app, Whereabouts { store: v.front.id, kind, entity }, signature).await?
        }
        _ => None,
    };
    // A shop that is not open yet is shown to those who have been given a link, and only the pages that it is for.
    if !insider && preview.is_none() {
        return closed(web, &v, headers).await;
    }
    let mut guests = Guests::default();
    if let Some((kind, entity)) = page {
        v.arrange(kind, entity, preview.as_ref().and_then(|p| p.slots.as_ref()));
        guests = guests::ask(web, &v, kind, entity, preview.is_some());
    }
    let dress = web.wardrobe.dress(web, &v, headers).await?;
    Shop { web, who, v: &v, site: &site, place: &place, headers, preview, dress, guests: guests.into() }.page(asked).await
}

/// What the address leads to.
enum Asked {
    Home,
    Results,
    Suggestions,
    Brands,
    Compare,
    Cart,
    Checkout,
    Order(Uuid, Holder),
    Thing(Target),
    Nothing,
}
impl Asked {
    async fn find(app: &App, v: &Visit, path: &str) -> Result<Self, AppError> {
        let path = path.to_lowercase();
        if let Some(token) = path.strip_prefix(storefront::CHECKOUT).and_then(|p| p.strip_prefix('/')) {
            return Ok(order::open(app, token).map_or(Asked::Nothing, |(id, holder)| Asked::Order(id, holder)));
        }
        Ok(match path.strip_prefix(storefront::SEARCH) {
            _ if path.is_empty() => Asked::Home,
            Some("") => Asked::Results,
            Some("/suggest") => Asked::Suggestions,
            _ if path == storefront::COMPARE => Asked::Compare,
            _ if path == storefront::CART => Asked::Cart,
            _ if path == storefront::CHECKOUT => Asked::Checkout,
            _ => match storefront::resolve(app, v.front.id, &path).await? {
                Some(thing) => Asked::Thing(thing),
                // A page of the owner may have had this address before the program needed it.
                None if path == storefront::BRANDS => Asked::Brands,
                None => Asked::Nothing,
            },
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
            Asked::Thing(Target::Brand(_)) | Asked::Brands | Asked::Compare => return None,
            Asked::Cart | Asked::Checkout | Asked::Order(..) | Asked::Suggestions | Asked::Nothing => return None,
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
    headers: &'a HeaderMap,
    /// The visitor has a signature for what has not been published.
    preview: Option<Preview>,
    dress: Dress,
    /// Taken by the one page that has blocks.
    guests: Mutex<Guests>,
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
                let view = Listing::new(&p, &p.shelf, &p.tree.children, &SortBy::ALL, at);
                self.show_with("category", head::category(v, self.site, &p, look), &p.tree, &view).await
            }
            Asked::Thing(Target::Brand(id)) => {
                let look = &place.query.look;
                let Some(p) = storefront::brand(app, v, id, look).await? else { return self.missing().await };
                if let Some(r) = self.elsewhere(&p.url) {
                    return Ok(r);
                }
                let at = Address { url: &p.url, words: "", picked: &p.shelf.filters.picked, sort: look.sort };
                // The owner has not put them in any order, so the newest go first anyway.
                let sorts: Vec<SortBy> = SortBy::ALL.into_iter().filter(|s| *s != SortBy::Newest).collect();
                let view = Listing::new(&p, &p.shelf, &[], &sorts, at);
                self.show(StatusCode::OK, "brand", head::brand(v, self.site, &p, look), &p.tree, &view)
            }
            Asked::Brands => {
                let p = storefront::brands(app, v).await?;
                self.show(StatusCode::OK, "brands", head::brands(v, self.site, &p), &p.tree, &p)
            }
            Asked::Compare => {
                let p = storefront::compare(app, v, &place.query.compare).await?;
                self.show(StatusCode::OK, "compare", head::plain(v), &p.tree, &p)
            }
            Asked::Cart => {
                // It is on its way to become an order, and only the customer knows whether it will.
                if let Some(o) = pay::mine(self.web, v, self.headers).await?.filter(|o| o.waiting) {
                    return Ok(act::to(&pay::address(self.web, v, o.order, Holder::Customer)));
                }
                let p = storefront::cart(app, v, act::token(self.web, self.headers)).await?;
                let model = page::Cart { page: &p, note: self.note(act::NOTES), checkout: v.link(storefront::CHECKOUT) };
                let mut r = self.show(StatusCode::OK, "cart", head::plain(v), &p.tree, &model)?;
                act::correct_sign(self.web, self.headers, p.items, &mut r);
                Ok(fresh(r))
            }
            Asked::Checkout => self.checkout().await,
            Asked::Order(id, holder) => self.order(id, holder).await,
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

    /// A page says only what its own forms may have come to.
    fn note(&self, of: &[&str]) -> Option<&'static str> {
        self.place.query.note.filter(|n| of.contains(n))
    }
    async fn order(&self, id: Uuid, holder: Holder) -> Result<Response, AppError> {
        let (web, v, query) = (self.web, self.v, &self.place.query);
        let here = pay::address(web, v, id, holder);
        let step = if query.pay || query.trial { payment::next_step(&web.app, id).await? } else { None };
        if step.is_none()
            && let Err(e) = web.till.look(id).await
        {
            // The page says what was known before.
            tracing::warn!(order = %id, error = %e, "cannot ask about a payment");
        }
        let p = match order::shown(&web.app, id, Some(&v.locale)).await {
            Ok(p) if p.store == v.front.id => p,
            Ok(_) | Err(AppError::NotFound(_)) => return self.missing().await,
            Err(e) => return Err(e),
        };
        if let Some(step) = &step {
            return self.on_the_way(&p, step, here).await;
        }
        if query.pay || query.trial {
            return Ok(act::to(&here));
        }
        let mine = pay::mine(web, v, self.headers).await?.filter(|m| m.order == id);
        if holder == Holder::Passer && mine.is_some() {
            return Ok(act::to(&pay::address(web, v, id, Holder::Customer)));
        }
        let mut p = if holder == Holder::Passer { p.for_a_passer() } else { p };
        // Only the browser that has the cart can go back to it.
        p.waiting &= mine.is_some();
        let tree = storefront::menu(&web.app, v).await?;
        let model = pay::Order { page: &p, note: self.note(pay::NOTES), url: here };
        let mut r = fresh(self.show(StatusCode::OK, "order", head::plain(v), &tree, &model)?);
        if mine.is_some_and(|m| !m.waiting) {
            act::forget(web, &mut r);
        }
        Ok(r)
    }
    async fn on_the_way(&self, p: &order::OrderShown, Next { provider, step }: &Next, here: String) -> Result<Response, AppError> {
        let tree = storefront::menu(&self.web.app, self.v).await?;
        let pretends = matches!(step, Step::Go(to) if to.ends_with("?trial"));
        if self.place.query.trial
            && pretends
            && let Some(sum) = &p.due
        {
            let model = pay::Trial { number: &p.number, sum, url: here };
            return Ok(fresh(self.show(StatusCode::OK, "trial", head::plain(self.v), &tree, &model)?));
        }
        let Some(model) = pay::Leave::new(p, step).filter(|_| self.place.query.pay) else { return Ok(act::to(&here)) };
        let mut r = fresh(self.show(StatusCode::OK, "pay", head::plain(self.v), &tree, &model)?);
        if model.form.is_some() {
            // The provider may lead the form further, and browsers look at every address on the way.
            let there: String = self.web.till.sends_to(provider).iter().map(|d| format!(" https://{d}")).collect();
            let policy = POLICY.replace("form-action 'self'", &format!("form-action 'self'{there}"));
            r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy).map_err(AppError::internal)?);
        }
        Ok(r)
    }

    async fn checkout(&self) -> Result<Response, AppError> {
        let (v, query) = (self.v, &self.place.query);
        let offers = self.web.till.offers(v).await?;
        match storefront::checkout(&self.web.app, v, act::token(self.web, self.headers), query.check, &offers).await? {
            Checkout::Page(p) => {
                let countries = page::Country::named(&v.locale, &p.countries);
                let model = page::Checkout { page: &p, note: self.note(act::NOTES), url: v.link(storefront::CHECKOUT), countries };
                let mut r = self.show(StatusCode::OK, "checkout", head::plain(v), &p.tree, &model)?;
                act::correct_sign(self.web, self.headers, p.items, &mut r);
                Ok(fresh(r))
            }
            Checkout::Ordered(id) => {
                let waiting = pay::mine(self.web, v, self.headers).await?.is_some_and(|m| m.waiting);
                Ok(if waiting { act::to(&pay::address(self.web, v, id, Holder::Customer)) } else { act::ordered(self.web, v, id) })
            }
            // Somebody has just tried to order, and the cart says what is wrong with it.
            Checkout::NotReady => {
                let note = self.note(act::NOTES).map(|n| format!("?note={n}")).unwrap_or_default();
                Ok(act::to(&format!("{}{note}", v.link(storefront::CART))))
            }
        }
    }
    async fn results(&self) -> Result<Response, AppError> {
        let (v, look, words) = (self.v, &self.place.query.look, &self.place.query.words);
        let Some(p) = storefront::results(&self.web.app, v, words, look).await? else { return self.missing().await };
        let at = Address { url: &p.url, words, picked: &p.shelf.filters.picked, sort: look.sort };
        self.show_with("search", head::results(v, words), &p.tree, &Listing::new(&p, &p.shelf, &[], &SortBy::ALL, at)).await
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
    async fn show_with(&self, name: &'static str, mut head: head::Head, tree: &Tree, model: &impl Serialize) -> Result<Response, AppError> {
        head.noindex |= self.preview.is_some();
        let draft = self.preview.as_ref().is_some_and(|p| p.draft);
        let mut blocks = storefront::blocks(&self.web.app, self.v, tree).await?;
        let guests = std::mem::take(&mut *self.guests.lock().unwrap_or_else(PoisonError::into_inner));
        guests.show(self.web, self.v, &self.dress, &mut blocks).await;
        self.render(
            StatusCode::OK,
            name,
            &View::new(self.v, self.place, head, (tree, &blocks, draft), self.dress.trial, act::items(self.headers), model),
        )
    }
    fn show(
        &self,
        status: StatusCode,
        name: &'static str,
        head: head::Head,
        tree: &Tree,
        model: &impl Serialize,
    ) -> Result<Response, AppError> {
        self.render(
            status,
            name,
            &View::new(self.v, self.place, head, (tree, &Blocks::new(), false), self.dress.trial, act::items(self.headers), model),
        )
    }
    fn render(&self, status: StatusCode, name: &'static str, model: &impl Serialize) -> Result<Response, AppError> {
        render(self.web, &self.dress, status, name, model)
    }
}

/// Going back to it, people have to see what is there now and not what was. And nobody after them has to see it at all.
fn fresh(mut r: Response) -> Response {
    r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// A page that the theme cannot show is shown by the standard one: customers need the page more than its look.
fn render(web: &Web, dress: &Dress, status: StatusCode, name: &'static str, model: &impl Serialize) -> Result<Response, AppError> {
    let html = dress.theme.render(name, model, &dress.of_store).or_else(|e| {
        // Whoever tries it on wants to see what is wrong, and nobody else is looking.
        if dress.trial {
            return Err(e);
        }
        tracing::error!(theme = dress.code, page = name, error = %e, "the page is shown by the standard theme");
        web.themes.failed(&dress.code, name, &e);
        let of_store = OfStore { words: dress.of_store.words.clone(), ..Default::default() };
        web.themes.standard().render(name, model, &of_store)
    });
    let html = html.map_err(AppError::internal)?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY)),
        // Prices depend on a cookie, and staff see more than others. Without `no-store` going back is instant.
        (header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
    ];
    Ok((status, Extension(PageShown(name)), headers, html).into_response())
}
/// A store that is being prepared, repaired or has been closed for good.
async fn closed(web: &Web, v: &Visit, headers: &HeaderMap) -> Result<Response, AppError> {
    let dress = web.wardrobe.dress(web, v, headers).await?;
    let forever = v.front.status == "closed";
    let status = if forever { StatusCode::GONE } else { StatusCode::SERVICE_UNAVAILABLE };
    let mut r = render(web, &dress, status, "closed", &page::Closed::new(v, head::plain(v)))?;
    if !forever {
        r.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("3600"));
    }
    Ok(r)
}

/// `?currency=EUR` is a link that works without scripts: it leaves a cookie and goes back to the same page.
fn remember_currency(v: &Visit, place: &Place) -> Response {
    back_with(v, place, &format!("currency={}; Path=/; Max-Age={CURRENCY_COOKIE_AGE}; SameSite=Lax; HttpOnly", v.currency.code()))
}
fn back_with(v: &Visit, place: &Place, cookie: &str) -> Response {
    let mut r = redirect(StatusCode::SEE_OTHER, &format!("{}{}", v.link(&place.path), place.query.for_currency()));
    if let Ok(c) = HeaderValue::from_str(cookie) {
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

/// Files of themes. Their names contain a fingerprint, so they may be kept forever.
pub async fn asset(State(web): State<Web>, crate::error::Path(name): crate::error::Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let found = match web.wardrobe.style(&name) {
        Some(css) => Some((css.as_bytes().to_vec().into(), "text/css; charset=utf-8", true)),
        None => web.themes.asset(&name).map(|(a, exact)| (a.data, a.mime, exact)),
    };
    let found = match found {
        None if name.starts_with("settings-") => styles_of(&web, &uri, &headers, &name).await,
        found => found,
    };
    let Some((data, mime, exact)) = found else { return Problem::not_found().into_response() };
    let keep = if exact { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, HeaderValue::from_static(mime)), (header::CACHE_CONTROL, HeaderValue::from_static(keep))], data)
        .into_response()
}
/// Another process has made the page. The same store gives the same styles here, unless they have just been changed.
async fn styles_of(web: &Web, uri: &Uri, headers: &HeaderMap, name: &str) -> Option<(Cow<'static, [u8]>, &'static str, bool)> {
    let host = host(uri, headers);
    let main = web.config.public_url.host_str() == Some(host.as_str());
    let front = storefront::find(&web.app, &host, main).await.ok()??;
    let locale = front.languages.first()?.locale.clone();
    let v = Visit::new(&web.app, front, &locale, None).ok()?;
    let dress = web.wardrobe.dress(web, &v, headers).await.ok()?;
    let now = dress.of_store.settings_url?;
    let now = now.strip_prefix("/theme/")?;
    Some((web.wardrobe.style(now)?.as_bytes().to_vec().into(), "text/css; charset=utf-8", now == name))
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
