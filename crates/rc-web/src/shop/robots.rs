//! Files for search engines.

use super::head::Site;
use super::place::Place;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rc_app::storefront::{self, SitemapPart, Visit};
use rc_app::{App, AppError};
use std::fmt::Write;

/// `None` if the address is not one of them.
pub async fn serve(app: &App, v: &Visit, site: &Site, place: &Place) -> Result<Option<Response>, AppError> {
    let open = v.front.status == "live";
    Ok(match place.path.as_str() {
        "robots.txt" => Some(robots(site, open)),
        "sitemap.xml" if open => Some(xml(index(site, &storefront::sitemap(app, v).await?))),
        p => match p.strip_prefix("sitemap/").and_then(part).filter(|_| open) {
            Some(part) => {
                let mut out = String::from("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
                for e in storefront::sitemap_part(app, v, part).await? {
                    let changed = e.changed.map(|t| format!("<lastmod>{t}</lastmod>")).unwrap_or_default();
                    let _ = writeln!(out, "<url><loc>{}</loc>{changed}</url>", site.full(&e.url));
                }
                Some(xml(out + "</urlset>\n"))
            }
            None => None,
        },
    })
}
fn robots(site: &Site, open: bool) -> Response {
    let text = if open {
        format!("User-agent: *\nDisallow: /admin/\nDisallow: /api/\nDisallow: /*?*currency=\n\nSitemap: {}\n", site.full("/sitemap.xml"))
    } else {
        "User-agent: *\nDisallow: /\n".into()
    };
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"))], text).into_response()
}
fn index(site: &Site, parts: &[SitemapPart]) -> String {
    let mut out = String::from("<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    for p in parts {
        let _ = writeln!(out, "<sitemap><loc>{}</loc></sitemap>", site.full(&format!("/sitemap/{}", name(*p))));
    }
    out + "</sitemapindex>\n"
}
fn name(p: SitemapPart) -> String {
    match p {
        SitemapPart::Sections => "sections.xml".into(),
        SitemapPart::Products { after: None } => "products.xml".into(),
        SitemapPart::Products { after: Some(id) } => format!("products-{id}.xml"),
    }
}
fn part(file: &str) -> Option<SitemapPart> {
    match file.strip_suffix(".xml")? {
        "sections" | "categories" => Some(SitemapPart::Sections),
        "products" => Some(SitemapPart::Products { after: None }),
        p => Some(SitemapPart::Products { after: Some(p.strip_prefix("products-")?.parse().ok()?) }),
    }
}
/// Addresses are percent-encoded, so there is nothing to escape in them.
fn xml(body: String) -> Response {
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("application/xml; charset=utf-8")),
        (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=3600")),
    ];
    (StatusCode::OK, headers, format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{body}")).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_find_their_way_back() {
        let id = uuid::Uuid::now_v7();
        for p in [SitemapPart::Sections, SitemapPart::Products { after: None }, SitemapPart::Products { after: Some(id) }] {
            assert_eq!(part(&name(p)), Some(p));
        }
        assert!(part("products-x.xml").is_none() && part("anything").is_none());
    }
}
