//! How many requests there are, how they end and how long they take.

use axum::extract::{MatchedPath, Request};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use std::time::Instant;

/// What of the storefront has been shown. Addresses of the shop are countless, and kinds of its pages are not.
#[derive(Clone, Copy)]
pub struct PageShown(pub &'static str);

pub async fn measure(r: Request, next: Next) -> Response {
    let began = Instant::now();
    // Anybody may invent a method, and every new name would be kept until the restart.
    let method = match *r.method() {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        _ => "other",
    };
    let path = r.extensions().get::<MatchedPath>().map(|p| p.as_str().to_string());
    let done = next.run(r).await;
    let place = match (path, done.extensions().get::<PageShown>()) {
        // The template of the path and not the path itself.
        (Some(p), _) => format!("{method} {p}"),
        (None, Some(PageShown(name))) => format!("shop {name}"),
        (None, None) => "shop other".into(),
    };
    let status = done.status().as_u16().to_string();
    metrics::counter!("rustcart_http_requests_total", "place" => place.clone(), "status" => status).increment(1);
    metrics::histogram!("rustcart_http_request_seconds", "place" => place).record(began.elapsed());
    done
}
