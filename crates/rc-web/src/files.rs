//! Uploaded files.

use crate::error::{Path, Query};
use crate::{Problem, Web};
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use rc_app::{AppError, media, thumbnail};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct Signed {
    /// Width of a small copy.
    w: Option<u32>,
    until: Option<i64>,
    sig: Option<String>,
}

pub async fn serve(State(web): State<Web>, Path(id): Path<Uuid>, Query(q): Query<Signed>) -> Result<Response, Problem> {
    let signature = q.until.zip(q.sig.as_deref());
    let mut f = media::locate(&web.app, id, signature).await?;
    if let Some(w) = q.w {
        f = thumbnail::get(&web.app, f, w).await?;
    }
    let (size, stream) = web.app.files.stream(&f.key).await.map_err(AppError::from)?;
    let mut r = Response::new(Body::from_stream(stream));
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&f.mime).unwrap_or(HeaderValue::from_static("application/octet-stream")));
    h.insert(header::CONTENT_LENGTH, size.into());
    // Files never change: a new one gets a new address.
    let cache = if signature.is_some() { "private, max-age=300" } else { "public, max-age=31536000, immutable" };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    // Whatever gets here, it is not a page: no scripts, no frames.
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    let inline = f.mime.starts_with("image/") || f.mime.starts_with("video/");
    let name: String = f
        .name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b".-_".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect();
    let how = format!("{}; filename*=UTF-8''{name}", if inline { "inline" } else { "attachment" });
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&how).map_err(|_| Problem::internal())?);
    Ok(r)
}
