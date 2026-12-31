//! The admin UI is built by Vite and embedded in the binary.

use crate::Problem;
use axum::http::{HeaderValue, Uri, header};
use axum::response::{IntoResponse, Response};

#[derive(rust_embed::RustEmbed)]
#[folder = "../../admin-ui/dist/"]
#[allow_missing = true]
struct Ui;

pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches("/admin").trim_start_matches('/');
    // Pages are drawn by the script, so any unknown path gets the same document. A missing asset does not:
    // HTML instead of a script gives a confusing error in the browser.
    let (name, file) = match Ui::get(path) {
        Some(f) if !path.is_empty() => (path, f),
        _ if path.starts_with("assets/") => return Problem::not_found().into_response(),
        _ => match Ui::get("index.html") {
            Some(f) => ("index.html", f),
            None => return "The admin UI is not included in this build: run `npm run build` in admin-ui.".into_response(),
        },
    };
    let mime = match name.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    // Names of assets contain a hash of their contents.
    let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, HeaderValue::from_static(mime)), (header::CACHE_CONTROL, HeaderValue::from_static(cache))], file.data)
        .into_response()
}
