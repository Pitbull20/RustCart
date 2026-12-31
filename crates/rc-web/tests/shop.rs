//! The storefront as a browser and a search engine see it.

#![allow(clippy::unwrap_used)]

mod site;

use axum::http::header;
use serde_json::{Value, json};
use site::{Reply, Site, cookie};

struct Shop {
    s: Site,
    me: String,
    store: String,
}
impl Shop {
    /// An open store in two languages with a category and a product in it.
    async fn new() -> Self {
        let s = Site::new().await;
        let me = s.owner().await;
        let store =
            json!({ "code": "main", "name": "Дім <і> двір", "locale": "uk", "currency": "UAH", "timezone": "UTC", "country": "UA" });
        let store = s.call(&me, "POST", "/stores", store).await.id();
        let shop = Shop { s, me, store };
        shop.store(json!({ "status": "live", "locales": ["uk", "en"], "currencies": ["UAH", "EUR"] })).await;
        let texts = json!({ "translations": { "uk": { "name": "Одяг" }, "en": { "name": "Clothes" } } });
        let category = shop.post("/categories", json!({ "changes": texts })).await;
        shop.post(
            "/products",
            json!({ "status": "active", "categories": [category],
                    "translations": { "uk": { "name": "Футболка \"Зірка\" <b>", "summary": "М'яка", "description_html": "<p>Опис<script>x</script></p>" }, "en": { "name": "T-shirt" } },
                    "variants": [{ "sku": "A&B", "codes": { "ean": "4820000000017" }, "prices": { "UAH": { "amount": "1299.9" }, "EUR": { "amount": "30" } } }] }),
        )
        .await;
        shop
    }
    async fn store(&self, change: Value) {
        let r = self.s.call(&self.me, "PATCH", &format!("/stores/{}", self.store), change).await;
        assert_eq!(r.status, 204, "{}", r.text());
    }
    async fn post(&self, path: &str, body: Value) -> String {
        self.s.call(&self.me, "POST", path, body).await.id()
    }
    async fn get(&self, path: &str) -> Reply {
        self.s.get("shop.example.com", path, "").await
    }
    async fn product(&self) -> Value {
        self.s.call(&self.me, "GET", "/products", Value::Null).await.json()["items"][0].clone()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_has_one_address() {
    let shop = Shop::new().await;
    for (asked, right) in [
        ("/odiah/", "/odiah"),
        ("//odiah", "/odiah"),
        ("/Odiah", "/odiah"),
        ("/en", "/en/"),
        ("/EN/clothes?utm_source=x", "/en/clothes?utm_source=x"),
        ("/clothes", "/odiah"),
        ("/en/odiah?sort=new&x=1", "/en/clothes?sort=new&x=1"),
        ("/futbolka-zirka-b/?sku=A%26B", "/futbolka-zirka-b?sku=A%26B"),
        ("/%2Fodiah%2F", "/odiah"),
        ("/en/%2F/clothes", "/en/clothes"),
        ("/%6Fdiah", "/odiah"),
    ] {
        let r = shop.get(asked).await;
        assert_eq!((r.status.as_u16(), r.location()), (301, right), "{asked}");
        assert_eq!(shop.get(right).await.status, 200, "{right}");
    }
    // Something that a browser would take for another site never gets into a redirect.
    for evil in [
        "//evil.example/",
        "/\\evil.example/",
        "/en//evil.example/",
        "/%5Cevil.example/",
        "///evil.example",
        "/%2Fevil.example/",
        "/%2f%2Fevil.example",
        "/en/%2Fevil.example",
        "/%2Fevil.example?currency=EUR",
        "/en/%5C%2Fevil.example/?currency=EUR",
    ] {
        let r = shop.get(evil).await;
        assert!(!r.location().replace('\\', "/").starts_with("//"), "{evil} → {}", r.location());
        let html = r.text();
        assert!(!html.contains("=\"//") && !html.contains("=\"/\\"), "{evil}: a link to another site");
    }
    for nothing in ["/nema", "/en/nema", "/odiah?page=7", "/odiah?page=0", "/odiah?page=x", "/%FF", "/%00", "/odiah%00", "/admin2"] {
        let r = shop.get(nothing).await;
        assert_eq!((r.status.as_u16(), r.headers[header::CONTENT_TYPE].to_str().unwrap()), (404, "text/html; charset=utf-8"), "{nothing}");
    }
    assert_eq!(shop.get("/api/nema").await.code(), "not_found", "programs get what programs understand");

    let id = shop.product().await["id"].as_str().unwrap().to_string();
    let r = shop
        .s
        .call(&shop.me, "PATCH", &format!("/products/{id}"), json!({ "changes": { "addresses": { "uk": "взуття/футболка" } } }))
        .await;
    assert_eq!(r.status, 204);
    let new = "/%D0%B2%D0%B7%D1%83%D1%82%D1%82%D1%8F/%D1%84%D1%83%D1%82%D0%B1%D0%BE%D0%BB%D0%BA%D0%B0";
    let r = shop.get("/futbolka-zirka-b").await;
    assert_eq!((r.status.as_u16(), r.location()), (301, new));
    assert_eq!(shop.get(new).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_says_what_search_engines_need() {
    let shop = Shop::new().await;
    let r = shop.get("/futbolka-zirka-b?sku=A%26B&utm=1").await;
    let html = r.text();
    for part in [
        "<html lang=\"uk\" dir=\"ltr\">",
        "<title>Футболка &quot;Зірка&quot; &lt;b&gt; — Дім &lt;і&gt; двір</title>",
        "<meta name=\"description\" content=\"М&#39;яка\">",
        "<link rel=\"canonical\" href=\"https://shop.example.com/futbolka-zirka-b\">",
        "hreflang=\"en\" href=\"https://shop.example.com/en/t-shirt\"",
        "hreflang=\"x-default\" href=\"https://shop.example.com/futbolka-zirka-b\"",
        "1\u{a0}299,90\u{a0}₴",
        "<p>Опис</p>",
    ] {
        assert!(html.contains(part), "{part}\n{html}");
    }
    assert!(!html.contains("noindex") && !html.contains("<b>") && !html.contains("<script>x"));
    let data = html.split("application/ld+json\">").nth(1).unwrap().split("</script>").next().unwrap();
    let data: Value = serde_json::from_str(data).unwrap();
    let thing = &data["@graph"][0];
    assert_eq!((&thing["name"], &thing["gtin"], &thing["sku"]), (&json!("Футболка \"Зірка\" <b>"), &json!("4820000000017"), &json!("A&B")));
    assert_eq!((&thing["offers"]["price"], &thing["offers"]["priceCurrency"]), (&json!("1299.90"), &json!("UAH")));
    assert_eq!(data["@graph"][1]["itemListElement"][1]["item"], "https://shop.example.com/odiah");

    let policy = r.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(policy.contains("script-src 'self'") && !policy.contains("unsafe"));
    assert_eq!(r.headers[header::CACHE_CONTROL], "private, no-cache");
    assert!(shop.get("/odiah?sort=price").await.text().contains("noindex"), "the same products in another order");

    // Files of the theme are kept by browsers forever, so another content is another name.
    let css = html.split("rel=\"stylesheet\" href=\"").nth(1).unwrap().split('"').next().unwrap();
    let r = shop.get(css).await;
    assert_eq!((r.status.as_u16(), r.headers[header::CACHE_CONTROL].to_str().unwrap()), (200, "public, max-age=31536000, immutable"));
    assert_eq!(shop.get("/theme/shop.css").await.status, 404);

    let map = shop.get("/sitemap.xml").await.text();
    assert!(map.contains("<loc>https://shop.example.com/sitemap/products.xml</loc>"), "{map}");
    let products = shop.get("/sitemap/products.xml").await.text();
    assert!(products.contains("/futbolka-zirka-b</loc>") && products.contains("/en/t-shirt</loc><lastmod>"), "{products}");
    assert!(shop.get("/sitemap/categories.xml").await.text().contains("<loc>https://shop.example.com/en/clothes</loc>"));
    assert!(shop.get("/robots.txt").await.text().contains("Sitemap: https://shop.example.com/sitemap.xml"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_currency_is_remembered() {
    let shop = Shop::new().await;
    let r = shop.get("/odiah?sort=new&currency=eur&page=1").await;
    assert_eq!((r.status.as_u16(), r.location()), (303, "/odiah?sort=new&page=1"));
    let c = r.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(c.starts_with("currency=EUR;") && c.contains("SameSite=Lax"));
    let html = shop.s.get("shop.example.com", "/en/clothes", &cookie(&r)).await.text();
    assert!(html.contains("€30") && !html.contains('₴'), "{html}");
    for strange in ["/?currency", "/?%63urrency=EUR&a=1", "/?currency=&currency=EUR"] {
        assert!(!shop.get(strange).await.location().contains("urrency"), "{strange} would go round and round");
    }
    let r = shop.get("/?currency=XXX").await;
    assert!(r.headers[header::SET_COOKIE].to_str().unwrap().starts_with("currency=UAH;"), "not everything that is asked for");
    assert!(shop.s.get("shop.example.com", "/odiah", "currency=ZZZ").await.text().contains('₴'));
}

#[tokio::test(flavor = "multi_thread")]
async fn stores_live_on_their_domains() {
    let shop = Shop::new().await;
    assert_eq!(shop.s.get("stranger.example", "/", "").await.status, 404);
    shop.store(json!({ "domains": ["kava.example", "www.kava.example"] })).await;
    let r = shop.s.get("www.kava.example:8080", "/odiah?a=1", "").await;
    assert_eq!((r.status.as_u16(), r.location()), (301, "https://kava.example/odiah?a=1"));
    assert!(shop.s.get("KAVA.example", "/odiah", "").await.text().contains("href=\"https://kava.example/odiah\""));
    // The address of the shop itself has no store any more, only the admin UI.
    let r = shop.get("/").await;
    assert_eq!((r.status.as_u16(), r.location()), (307, "/admin/"));
    assert_eq!(shop.get("/odiah").await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_store_is_seen_only_by_those_who_work_in_it() {
    let shop = Shop::new().await;
    for (status, code, says) in [("draft", 503, "готуємося"), ("maintenance", 503, "Наводимо лад"), ("closed", 410, "зачинено")]
    {
        shop.store(json!({ "status": status })).await;
        let r = shop.get("/futbolka-zirka-b").await;
        let html = r.text();
        assert!(r.status == code && html.contains(says) && !html.contains("Футболка"), "{status}: {html}");
        assert_eq!(shop.get("/robots.txt").await.text(), "User-agent: *\nDisallow: /\n");
        assert_eq!(shop.get("/sitemap.xml").await.status.as_u16(), code);
        let r = shop.s.get("shop.example.com", "/futbolka-zirka-b", &shop.me).await;
        assert!(r.status == 200 && r.text().contains("ще не відкрито"));
    }
    shop.store(json!({ "status": "live" })).await;
    let id = shop.product().await["id"].as_str().unwrap().to_string();
    let set = async |status: &str| {
        shop.s.call(&shop.me, "PATCH", &format!("/products/{id}"), json!({ "changes": { "status": status } })).await;
        (shop.get("/futbolka-zirka-b").await, shop.s.get("shop.example.com", "/futbolka-zirka-b", &shop.me).await)
    };
    let (stranger, staff) = set("draft").await;
    assert_eq!((stranger.status.as_u16(), staff.status.as_u16()), (404, 200));
    assert!(staff.text().contains("Це чернетка") && staff.text().contains("noindex"));
    let (stranger, _) = set("archived").await;
    assert!(stranger.status == 410 && stranger.text().contains("href=\"/odiah\""), "there may be something similar");
    assert!(!stranger.text().contains("Футболка"), "maybe it has never been on sale");
    // A shop that is not ready is often closed by a password on the proxy, and the browser sends it with every request.
    let r =
        axum::http::Request::builder().uri("/odiah").header(header::HOST, "shop.example.com").header(header::AUTHORIZATION, "Basic eDp5");
    assert_eq!(shop.s.send(r.body(axum::body::Body::empty()).unwrap()).await.status, 200);
}
