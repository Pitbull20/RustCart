//! HTTP: the storefront, the Admin API, the admin UI and health checks.

mod admin;
mod assets;
mod error;
mod files;
mod measure;
mod session;
mod shop;

use axum::Router;
use axum::extract::{ConnectInfo, DefaultBodyLimit};
use axum::http::{HeaderName, HeaderValue, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use ipnetwork::IpNetwork;
use rc_app::App;
use rc_app::order::payment::Till;
use rc_modules::Modules;
use rc_theme::Themes;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use utoipa::openapi::OpenApi;

pub use error::Problem;
pub use shop::{Wardrobe, check_package, letters};

/// What handlers need.
#[derive(Clone)]
pub struct Web {
    pub app: App,
    pub modules: Modules,
    pub config: Arc<Options>,
    pub themes: Themes,
    pub wardrobe: Wardrobe,
    pub till: Till,
}
pub struct Options {
    /// Where people open the admin UI. Requests that change something must come from here.
    pub public_url: url::Url,
    pub trusted_proxies: Vec<IpNetwork>,
    /// Told only to those who ask from the same machine.
    pub version: &'static str,
}
impl Options {
    fn origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }
    /// Over plain HTTP a browser would drop a `Secure` cookie, and only local work goes over plain HTTP.
    fn secure(&self) -> bool {
        self.public_url.scheme() == "https"
    }
}

/// Description of the Admin API. The client of the admin UI is generated from it.
pub fn openapi() -> OpenApi {
    admin::router().split_for_parts().1
}

pub fn router(web: Web) -> Router {
    let (admin, api) = admin::router().split_for_parts();
    let api = Arc::new(serde_json::to_value(&api).unwrap_or_default());
    let secure = web.config.secure();
    Router::new()
        .merge(admin)
        .route("/api/admin/v1/openapi.json", get(move || async move { axum::Json(api.as_ref().clone()) }))
        .route("/files/{id}", get(files::serve))
        .route("/health/live", get(|| async { "ok" }))
        .route("/health/ready", get(ready))
        .route("/theme/{name}", get(shop::asset))
        .route("/hooks/{provider}/{store}", post(shop::pay::hook))
        .route("/admin", get(|| async { axum::response::Redirect::permanent("/admin/") }))
        .route("/admin/{*path}", get(assets::serve))
        .route("/admin/", get(assets::serve))
        .fallback(shop::serve)
        .layer(axum::middleware::from_fn(measure::measure))
        .layer(axum::middleware::from_fn_with_state(web.clone(), session::guard))
        .layer(DefaultBodyLimit::max(1 << 20))
        .layer(CompressionLayer::new())
        .layer(TimeoutLayer::with_status_code(axum::http::StatusCode::GATEWAY_TIMEOUT, Duration::from_secs(180)))
        .layer(CatchPanicLayer::custom(|panic: Box<dyn std::any::Any + Send>| {
            let text = panic.downcast_ref::<String>().cloned().or(panic.downcast_ref::<&str>().map(ToString::to_string));
            tracing::error!(panic = text, "a request has panicked");
            Problem::internal().into_response()
        }))
        .layer(axum::middleware::map_response(move |r| headers(r, secure)))
        .layer(TraceLayer::new_for_http().make_span_with(|r: &axum::extract::Request| {
            // Without the query: links to files and invitations carry secrets.
            tracing::info_span!("http", method = %r.method(), path = %r.uri().path())
        }))
        .with_state(web)
}

async fn headers(mut r: axum::response::Response, secure: bool) -> axum::response::Response {
    let h = r.headers_mut();
    let mut set = |name: HeaderName, value: &'static str| {
        h.entry(name).or_insert(HeaderValue::from_static(value));
    };
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::X_FRAME_OPTIONS, "DENY");
    set(header::REFERRER_POLICY, "same-origin");
    set(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; media-src 'self'; font-src 'self'; connect-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
    );
    set(header::CACHE_CONTROL, "no-store");
    if secure {
        set(header::STRICT_TRANSPORT_SECURITY, "max-age=31536000");
    }
    r
}

/// Ready means the database answers. A load balancer stops sending requests otherwise.
async fn ready(
    axum::extract::State(web): axum::extract::State<Web>,
    peer: Option<axum::Extension<ConnectInfo<SocketAddr>>>,
) -> axum::response::Response {
    let local = peer.is_some_and(|p| p.0.0.ip().is_loopback());
    let ask = rc_app::system::ping(&web.app);
    match tokio::time::timeout(Duration::from_secs(2), ask).await {
        Ok(Ok(())) if local => ([("x-rustcart-version", web.config.version)], "ok").into_response(),
        Ok(Ok(())) => "ok".into_response(),
        _ => (axum::http::StatusCode::SERVICE_UNAVAILABLE, "the database does not answer").into_response(),
    }
}
