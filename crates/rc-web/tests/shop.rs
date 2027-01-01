//! The storefront as a browser and a search engine see it.

#![allow(clippy::unwrap_used)]

mod site;

use axum::http::header;
use serde_json::{Value, json};
use site::{ORIGIN, Reply, Site, cookie};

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
    assert_eq!((r.status.as_u16(), r.location()), (303, "/odiah?sort=new"));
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

/// What stands between `from` and `to`, every time.
fn between(html: &str, from: &str, to: &str) -> Vec<String> {
    html.split(from).skip(1).filter_map(|p| p.split_once(to)).map(|p| p.0.replace("&amp;", "&").replace("&#x2f;", "/")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_live_in_the_address() {
    let shop = Shop::new().await;
    let category = shop.product().await["id"].as_str().map(|id| format!("/products/{id}")).unwrap();
    let category = shop.s.call(&shop.me, "GET", &category, Value::Null).await.json()["categories"][0].clone();
    let brand = shop.post("/brands", json!({ "name": "Тепло & Co" })).await;
    let size = json!({ "code": "size", "label": { "uk": "Розмір", "en": "Size" }, "values": [{ "code": "s", "label": { "uk": "Малий", "en": "Small" } }, { "code": "m", "label": { "uk": "Середній" } }] });
    let size = shop.post("/options", size).await;
    let values = shop.s.call(&shop.me, "GET", "/options", Value::Null).await.json()[0]["values"].clone();
    for (name, brand, value, price) in [("Светр", Some(&brand), 0, "500"), ("Шарф", None, 1, "900")] {
        let variants = json!([{ "values": [values[value]["id"]], "prices": { "UAH": { "amount": price }, "EUR": { "amount": "9" } } }]);
        let new = json!({ "status": "active", "categories": [category], "brand_id": brand, "options": [size], "variants": variants, "translations": { "uk": { "name": name } } });
        shop.post("/products", new).await;
    }
    let plain = shop.get("/odiah").await.text();
    assert!(plain.contains("3 товари") && !plain.contains("noindex"), "{plain}");
    assert_eq!(between(&plain, "type=\"checkbox\" name=\"", "\""), ["brand", "o.size", "o.size"]);

    let chosen = "brand=%D0%A2%D0%B5%D0%BF%D0%BB%D0%BE+%26+Co&o.size=s&price.to=600&sort=price";
    let html = shop.get(&format!("/odiah?{chosen}&utm_source=x&o.size=ghost&price.from=")).await.text();
    assert!(html.contains("1 товар<") && html.contains("Светр") && !html.contains("Шарф"), "{html}");
    assert!(html.contains("name=\"robots\" content=\"noindex\""));
    assert_eq!(between(&html, "rel=\"canonical\" href=\"", "\""), ["https://shop.example.com/odiah"], "one page for search engines");
    assert!(!html.contains("hreflang=\"x-default\""));
    assert_eq!(between(&html, "type=\"hidden\" name=\"sort\" value=\"", "\""), ["price"], "the form keeps the order");
    let chips = between(&html, "<li><a href=\"", "\" rel=\"nofollow\" data-list><span class=\"unseen\">");
    assert_eq!(chips.len(), 3, "{chips:?}");
    assert!(chips.contains(&"/odiah?price.to=600&o.size=s&sort=price".to_string()), "{chips:?}");
    assert!(
        html.contains("class=\"clear\" href=\"/odiah?sort=price\"") || html.contains("class=\"clear\" href=\"&#x2f;odiah?sort=price\""),
        "{html}"
    );
    // Another language is the same choice. Another currency is not the same price.
    let to = |mark: &str| {
        between(&html, "<li><a href=\"", mark)
            .into_iter()
            .next_back()
            .map(|p| p.rsplit("<li><a href=\"").next().unwrap().to_string())
            .unwrap()
    };
    assert!(to("\" lang=\"en\"").starts_with("/en/odiah?brand="), "{}", to("\" lang=\"en\""));
    let r = shop.get(&format!("/odiah?{chosen}&currency=EUR")).await;
    assert_eq!(r.location(), "/odiah?brand=%D0%A2%D0%B5%D0%BF%D0%BB%D0%BE+%26+Co&o.size=s&sort=price");
    let html = shop.get("/odiah?o.size=s&price.from=700").await.text();
    assert!(html.contains("З такими фільтрами нічого нема") && html.contains("class=\"clear\""));
    assert_eq!(shop.get("/odiah?o.size=s&page=2").await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_has_a_page_and_suggestions() {
    let shop = Shop::new().await;
    let found = shop.get("/search?q=%D1%84%D1%83%D1%82%D0%B1%D0%BE%D0%BB%D0%BE%D0%BA").await;
    let html = found.text();
    assert!(
        found.status == 200
            && html.contains("«футболок»")
            && html.contains("1 товар<")
            && html.contains("href=\"/futbolka-zirka-b\"") | html.contains("futbolka-zirka-b")
    );
    assert!(html.contains("content=\"noindex\"") && !html.contains("rel=\"canonical\""), "anybody can make any number of such pages");
    assert!(html.contains("name=\"q\" value=\"футболок\""), "the field keeps what has been typed");
    let en = shop.get("/en/search?q=t-shirts").await.text();
    assert!(en.contains("T-shirt") && en.contains("1 product<"), "{en}");
    assert!(
        shop.get("/en/search?q=%D1%84%D1%83%D1%82%D0%B1%D0%BE%D0%BB%D0%BA%D0%B0").await.text().contains("1 product<"),
        "in the main language too"
    );
    for (q, says) in [
        ("", "Напишіть, що шукаєте"),
        ("qwzx", "Нічого не знайшлося"),
        ("%3Cscript%3Ealert(1)%3C/script%3E", "Нічого не знайшлося"),
        ("%00%27%7C%26%21:*", "Нічого не знайшлося"),
    ] {
        let r = shop.get(&format!("/search?q={q}")).await;
        assert!(r.status == 200 && r.text().contains(says), "{q}: {} {}", r.status, r.text());
        assert!(!r.text().contains("<script>alert"));
    }
    let hints = shop.get("/search/suggest?q=%D1%84%D1%83%D1%82").await.text();
    assert!(hints.contains("Футболка") && !hints.contains("<html"), "{hints}");
    assert!(hints.contains("/search?q=%D1%84%D1%83%D1%82") || hints.contains("&#x2f;search?q=%D1%84%D1%83%D1%82"), "{hints}");
    assert_eq!(shop.get("/search/suggest?q=").await.text().trim(), "");
    assert_eq!(shop.get("/search/other").await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strange_address_is_not_an_error() {
    let shop = Shop::new().await;
    for query in [
        "brand=%00",
        "o.a%00=x",
        "o.=x",
        "o.a.b.c=x",
        "price.from=%00",
        "price.=1",
        "a.x.from=1",
        "sku=%00",
        "q=%00",
        "page=-1",
        "sort=%00",
        "%00=%00",
        "price.from=1e400",
        "price.to=-0",
    ] {
        for path in ["odiah", "search", "search/suggest", "futbolka-zirka-b"] {
            let r = shop.get(&format!("/{path}?{query}")).await;
            assert!(matches!(r.status.as_u16(), 200 | 404), "{path} {query}: {} {}", r.status, r.text());
        }
    }
    // As the field itself shows it in English, and what follows from it is the same in any language.
    let html = shop.get("/en/clothes?price.to=1,500&sort=name").await.text();
    assert!(html.contains("T-shirt") && html.contains("name=\"price.to\" value=\"1,500\""), "{html}");
    assert!(html.contains("clothes?price.to=1500&amp;sort=name\" lang=\"uk\""), "{html}");
    let r = shop.get("/en/clothes?price.to=1,500&sort=name&page=3&currency=EUR").await;
    assert_eq!(r.location(), "/en/clothes?sort=name&page=3");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_arranges_the_shop() {
    let shop = Shop::new().await;
    let store = shop.store.clone();
    let put = async |path: &str, body: Value| shop.s.call(&shop.me, "PUT", &format!("/stores/{store}{path}"), body).await;
    let evil = "\"><script>alert(1)</script>";
    let page = json!({ "status": "published", "translations": { "uk": { "title": evil, "body_html": "<p>Текст<script>x</script></p>" } } });
    let page = shop.post("/pages", page).await;
    let r = shop.get("/script-alert-1-script").await;
    assert_eq!(r.status, 200);
    let html = r.text();
    assert!(html.contains("<p>Текст</p>") && !html.contains("<script>alert") && html.contains("rel=\"canonical\""), "{html}");

    let line = json!({ "target": { "kind": "page", "id": page } });
    let phone = json!({ "target": { "kind": "url", "url": "tel:+380441234567" }, "label": { "uk": evil } });
    let menu = json!({ "items": [{ "target": { "kind": "categories" } }, { "target": { "kind": "heading" }, "label": { "uk": "Інфо" }, "children": [line, phone] }], "version": 0 });
    assert_eq!(put("/menus/header", menu.clone()).await.status, 204);
    assert_eq!(put("/menus/header", menu).await.code(), "stale");
    let html = shop.get("/").await.text();
    assert!(html.contains("<summary>Інфо</summary>") && html.contains("href=\"tel:+380441234567\""), "{html}");
    assert!(!html.contains("<script>alert"), "{html}");
    let bad = json!({ "items": [{ "target": { "kind": "url", "url": "javascript:x" }, "label": { "uk": "x" } }] });
    assert_eq!(put("/menus/header", bad).await.code(), "bad_link");

    // Blocks: a draft is for those who have the link, and never for search engines.
    let block = |words: &str| {
        let id = uuid::Uuid::now_v7();
        json!({ "slots": { "top": [{ "id": id, "content": { "kind": "text", "html": { "uk": format!("<p>{words}</p>") } } }] } })
    };
    assert_eq!(put("/layouts/category", block("Знижки")).await.status, 204);
    let layout = shop.s.call(&shop.me, "GET", &format!("/stores/{store}/layouts/category"), Value::Null).await.json();
    let seen = async |path: String| {
        let r = shop.get(&path).await;
        assert_eq!(r.status, 200, "{path}");
        let html = r.text();
        (html.contains("<p>Знижки</p>"), html.contains("content=\"noindex\""))
    };
    let with_draft = format!("/odiah?draft={}", layout["preview"].as_str().unwrap());
    assert_eq!((seen("/odiah".into()).await, seen(with_draft).await), ((false, false), (true, true)));
    assert_eq!(seen("/odiah?draft=1.ff".into()).await, (false, false));
    let publish = format!("/stores/{store}/layouts/category/publish");
    assert_eq!(shop.s.call(&shop.me, "POST", &publish, json!({ "version": layout["version"] })).await.status, 204);
    assert_eq!(seen("/odiah".into()).await, (true, false));
    assert_eq!(put("/layouts/home", block("x")).await.code(), "unknown_place", "there is no such place on the first page");

    // Words: a mistake in them must not reach the shop, and tags are only letters.
    let words = async |words: Value| shop.s.call(&shop.me, "PATCH", &format!("/stores/{store}/words/uk"), json!({ "words": words })).await;
    assert_eq!(words(json!({ "catalog": "<b>Товари</b>", "products-found": "Усього: { $count_text }" })).await.status, 204);
    let html = shop.get("/odiah").await.text();
    assert!(html.contains("&lt;b&gt;Товари&lt;/b&gt;") && html.contains("Усього: 1"), "{html}");
    for (key, value, why) in [("catalog", "{ $x", "broken_words"), ("catalog", "{ $x }", "strange_text"), ("nema", "x", "unknown_text")] {
        assert_eq!(words(json!({ key: value })).await.code(), why);
    }
    assert!(shop.get("/en/clothes").await.text().contains("Catalogue"), "other languages stay as they were");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_friend_with_a_link_sees_what_is_not_open_yet() {
    let shop = Shop::new().await;
    let store = shop.store.clone();
    let page = shop.post("/pages", json!({ "translations": { "uk": { "title": "Таємниця" } } })).await;
    let text = |words: &str| json!([{ "id": uuid::Uuid::now_v7(), "content": { "kind": "text", "html": { "uk": words } } }]);
    let prepare = async |path: &str, slots: Value| {
        let path = format!("/stores/{store}/layouts/{path}");
        assert_eq!(shop.s.call(&shop.me, "PUT", &path, json!({ "slots": slots })).await.status, 204);
        shop.s.call(&shop.me, "GET", &path, Value::Null).await.json()["preview"].as_str().unwrap().to_string()
    };
    let home = prepare("home", json!({ "main": text("<p>Скоро</p>") })).await;
    let of_page = prepare(&format!("page?entity={page}"), json!({ "bottom": text("<p>Унизу</p>") })).await;
    let of_pages = prepare("page", json!({ "bottom": text("<p>Усюди</p>") })).await;
    let status = async |path: String| shop.get(&path).await.status.as_u16();

    // A draft of a page is shown by the link to its own blocks, and not by the one to blocks of all pages.
    assert_eq!(status("/taiemnytsia".into()).await, 404);
    let r = shop.get(&format!("/taiemnytsia?draft={of_page}")).await;
    assert_eq!(r.status, 200);
    let html = r.text();
    assert!(html.contains("Таємниця") && html.contains("<p>Унизу</p>") && html.contains("content=\"noindex\""), "{html}");
    assert_eq!(status(format!("/taiemnytsia?draft={of_pages}")).await, 404);

    shop.store(json!({ "status": "draft" })).await;
    assert_eq!((status("/".into()).await, status("/?draft=1.ff".into()).await), (503, 503));
    let html = shop.get(&format!("/?draft={home}")).await.text();
    assert!(html.contains("<p>Скоро</p>") && html.contains("чернетка блоків"), "{html}");
    for other in [
        format!("/odiah?draft={home}"),
        format!("/search?draft={home}"),
        format!("/nema?draft={home}"),
        format!("/search/suggest?q=x&draft={home}"),
    ] {
        assert_eq!(status(other.clone()).await, 503, "{other}: the link is for one page");
    }

    let publish = format!("/stores/{store}/layouts/home/publish");
    assert_eq!(shop.s.call(&shop.me, "POST", &publish, json!({})).await.status, 204);
    let html = shop.get(&format!("/?draft={home}")).await.text();
    assert!(html.contains("<p>Скоро</p>") && !html.contains("чернетка блоків"), "everybody is going to see it: {html}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_footer_shows_the_whole_menu() {
    let shop = Shop::new().await;
    let line = |n: usize| json!({ "target": { "kind": "url", "url": format!("/x{n}") }, "label": { "uk": format!("Рядок {n}") } });
    let mut inside: Vec<_> = (1..=15).map(line).collect();
    inside[14]["children"] = json!([line(16)]);
    let menu = json!({ "items": [{ "target": { "kind": "heading" }, "label": { "uk": "Інфо" }, "children": inside }] });
    let path = format!("/stores/{}/menus/footer", shop.store);
    assert_eq!(shop.s.call(&shop.me, "PUT", &path, menu).await.status, 204);
    let html = shop.get("/").await.text();
    let missing: Vec<_> = (1..=16).filter(|n| !html.contains(&format!("href=\"/x{n}\""))).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_without_a_bottom_does_not_end_the_program() {
    let shop = Shop::new().await;
    let path = format!("/stores/{}/words/uk", shop.store);
    let words = json!({ "words": { "find": "{".repeat(200_000) } });
    assert_eq!(shop.s.call("", "PATCH", &path, words.clone()).await.status, 401, "strangers are stopped before anything is read");
    assert_eq!(shop.s.call(&shop.me, "PATCH", &path, words).await.code(), "broken_words");
    assert_eq!(shop.get("/").await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn brands_have_pages_and_products_stand_side_by_side() {
    let shop = Shop::new().await;
    assert!(shop.get("/brands").await.text().contains("noindex"), "there are none yet");
    let brand = shop.post("/brands", json!({ "name": "Тепло & <Co>" })).await;
    let texts = json!({ "uk": { "description_html": "<p>Гріємо з 1990</p>", "meta_title": "Тепло" } });
    let body = json!({ "version": 1, "changes": { "translations": texts, "address": "teplo" } });
    let path = format!("/brands/{brand}");
    assert_eq!(shop.s.call(&shop.me, "PATCH", &path, body.clone()).await.status, 204);
    assert_eq!(shop.s.call(&shop.me, "PATCH", &path, body).await.code(), "stale");
    assert_eq!(shop.s.call(&shop.me, "GET", &path, Value::Null).await.json()["address"], "teplo");
    let first = shop.product().await["id"].as_str().unwrap().to_string();
    let other = json!({ "status": "active", "brand_id": brand, "translations": { "uk": { "name": "Плед" } }, "tags": { "uk": ["затишок & тепло"] },
                        "relations": { "related": [first] }, "variants": [{ "prices": { "UAH": { "amount": "900" } } }] });
    let other = shop.post("/products", other).await;

    let html = shop.get("/teplo").await.text();
    assert!(html.contains("<title>Тепло</title>") && html.contains("Гріємо з 1990") && html.contains("Плед"), "{html}");
    assert_eq!(between(&html, "rel=\"canonical\" href=\"", "\""), ["https://shop.example.com/teplo"]);
    assert!(html.contains("hreflang=\"en\" href=\"https://shop.example.com/en/teplo\"") && !html.contains("noindex"));
    assert_eq!(shop.get("/teplo-i-co").await.status, 404);
    assert_eq!(shop.get("/brand").await.status, 404);
    let html = shop.get("/en/brands").await.text();
    assert!(html.contains("/en/teplo") && html.contains("Тепло &amp; &lt;Co&gt;") && !html.contains("noindex"), "{html}");

    let html = shop.get("/pled").await.text();
    assert!(html.contains("href=\"/teplo\"") || html.contains("href=\"&#x2f;teplo\""), "{html}");
    assert!(html.contains("Схожі товари") && html.contains("Футболка") && html.contains("затишок &amp; тепло"), "{html}");

    let both = format!("/compare?p={first}&p={other}&p=nonsense&p={other}");
    let html = shop.get(&both).await.text();
    assert!(html.contains("noindex") && html.contains("Футболка") && html.contains("Плед") && html.contains("не вказано"), "{html}");
    // The choice goes along to another language and to another currency.
    assert!(html.contains(&format!("p={first}&amp;p={other}")), "{html}");
    let r = shop.get(&format!("{both}&currency=EUR")).await;
    assert_eq!(r.location(), format!("/compare?p={first}&p={other}"));
    assert!(shop.get("/compare").await.text().contains("Тут поки порожньо"));
}

/// Code from the guide for designers, exactly as it is written there: one that does not work is worse than none.
#[tokio::test(flavor = "multi_thread")]
async fn the_guide_for_designers_tells_the_truth() {
    let guide = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/theme-guide.md")).unwrap();
    let code = |mark: &str| {
        let mut all = guide.split("```").skip(1).step_by(2).map(|b| b.split_once('\n').unwrap().1);
        all.find(|b| b.contains(mark)).unwrap_or_else(|| panic!("the guide has no {mark}")).to_string()
    };
    let shop = Shop::new().await;
    let theme = |path: &str, text: String| {
        let path = shop.s.t.dir().join("themes/sea").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let motto = "[[settings]]\nname = \"motto\"\nkind = \"text\"\ndefault = \"До моря\"\nlabel = { en = \"x\" }\n";
    let settings = [code("default = \"#f6efe1\""), code("name = \"accent\""), motto.into()].join("\n");
    theme("theme.toml", code("description = \"Calm and blue.\"\nstyles") + &settings);
    theme("assets/sea.css", code("letter-spacing: 0") + &code("color-scheme: dark"));
    theme("partials/header.html", code("{# partials/header.html"));
    theme("pages/missing.html", code("{# pages/missing.html"));
    theme("pages/product.html", code("{# pages/product.html"));
    theme("locales/en.ftl", code("sea-similar ="));
    theme("locales/uk.ftl", code("days-left ="));

    let attribute = shop.post("/attributes", json!({ "kind": "text", "label": { "uk": "Догляд" } })).await;
    let first = shop.product().await["id"].as_str().unwrap().to_string();
    let plaid = json!({ "status": "active", "translations": { "uk": { "name": "Плед", "description_html": "<p>Теплий</p>" } },
                        "attributes": { attribute: { "kind": "text", "value": { "uk": "Прати окремо" } } },
                        "relations": { "related": [first] }, "variants": [{ "prices": { "UAH": { "amount": "900" } } }] });
    shop.post("/products", plaid).await;
    let place = |html: &str, what: &str| html.find(what).unwrap_or_else(|| panic!("{what}: {html}"));
    let html = shop.get("/pled").await.text();
    assert!(place(&html, "Прати окремо") < place(&html, "Теплий"), "as the standard theme has it");

    let r = shop.s.call(&shop.me, "PUT", &format!("/stores/{}/theme", shop.store), json!({ "theme": "sea" })).await;
    assert_eq!(r.status, 204, "{}", r.text());
    let html = shop.get("/pled").await.text();
    assert!(html.contains("<p class=\"motto\">До моря</p>") && html.contains("<p>1 similar product</p>"), "{html}");
    assert!(place(&html, "Теплий") < place(&html, "Прати окремо"), "the description goes first");
    assert!(place(&html, "Прати окремо") < place(&html, "Схожі товари"));
    assert!(shop.get("/nema").await.text().contains("<title>Oops</title>"));
}

/// Every cookie that the answer sets, as the browser sends them back.
fn cookies(r: &Reply) -> String {
    let all = r.headers.get_all(header::SET_COOKIE).iter().map(|c| c.to_str().unwrap().split(';').next().unwrap());
    all.collect::<Vec<_>>().join("; ")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cart_works_by_plain_forms() {
    let shop = Shop::new().await;
    let html = shop.get("/futbolka-zirka-b").await.text();
    let variant = between(&html, "name=\"variant\" value=\"", "\"").remove(0);
    assert!(html.contains("Є в наявності") && html.contains("InStock") && html.contains("Кошик порожній"), "{html}");
    assert!(shop.get("/cart").await.text().contains("У кошику поки нічого нема"));
    let post = async |cookie: &str, form: String| shop.s.post(ORIGIN, "/cart", cookie, &form).await;
    let add = format!("do=add&variant={variant}&qty=2");
    let r = post("", add.clone()).await;
    assert_eq!((r.status.as_u16(), r.location()), (303, "/cart"));
    let all: Vec<&str> = r.headers.get_all(header::SET_COOKIE).iter().map(|c| c.to_str().unwrap()).collect();
    assert!(
        all[0].starts_with("__Host-cart=")
            && all[0].contains("HttpOnly")
            && all.iter().all(|c| c.contains("SameSite=Lax") && c.contains("Secure")),
        "{all:?}"
    );
    let mine = cookies(&r);
    let page = async |path: &str| shop.s.get("shop.example.com", path, &mine).await.text();
    let r = shop.s.get("shop.example.com", "/cart", &mine).await;
    assert_eq!(r.headers[header::CACHE_CONTROL], "no-store", "going back shows what is there now");
    let html = page("/cart").await;
    assert!(html.contains("Футболка &quot;Зірка&quot; &lt;b&gt;") && html.contains("2\u{a0}599,80") && html.contains("noindex"), "{html}");
    assert!(html.contains("Кошик: 2 товари") && page("/").await.contains("Кошик: 2 товари"), "the sign is on every page");
    assert!(page("/en/cart").await.contains("T-shirt"), "and the cart speaks every language");

    // The owner has five of them and a discount for those who know the word.
    let of = format!("/variants/{variant}/stock");
    assert_eq!(shop.s.call(&shop.me, "PUT", &of, json!({ "on_hand": "5" })).await.json()["available"], "5");
    let promotion = json!({ "name": "x", "label": { "uk": "Для своїх" }, "status": "active", "requires_code": true, "code": "СВОЇ", "effect": { "kind": "percent", "percent": "10" } });
    shop.post("/promotions", promotion).await;
    assert!(shop.get("/futbolka-zirka-b").await.text().contains("Лишилося 5"));
    let r = post(&mine, "do=code&code=%D1%81%D0%B2%D0%BE%D1%97".into()).await;
    assert_eq!(r.location(), "/cart");
    let html = page("/cart").await;
    assert!(html.contains("Для своїх") && html.contains("259,98") && html.contains("2\u{a0}339,82"), "{html}");
    assert_eq!(post(&mine, "do=code&code=nema".into()).await.location(), "/cart?note=unknown_code");
    assert!(page("/cart?note=unknown_code").await.contains("Такого промокоду нема"));
    assert!(!page("/cart?note=%3Cb%3Efree").await.contains("free"), "only our own words are shown");
    let line = between(&html, "name=\"line\" value=\"", "\"").remove(0);
    assert_eq!(post(&mine, format!("do=code&code={}", "x".repeat(101))).await.location(), "/cart?note=unknown_code");
    let r = post(&mine, format!("do=set&line={line}&qty=9")).await;
    assert_eq!(r.location(), "/cart?note=fewer");
    let token = mine.split("; ").find(|c| c.starts_with("__Host-cart=")).unwrap();
    assert!(cookies(&r).contains(token), "the browser keeps it from the last change, as the shop does");
    assert!(page("/cart").await.contains("5 ×"));
    let r = post(&mine, format!("do=remove&line={line}")).await;
    assert!(cookies(&r).contains("cart_items=0") && page("/cart").await.contains("поки нічого нема"));
    assert_eq!(post(&mine, "do=add&variant=x".into()).await.location(), "/cart?note=not_found");
    assert_eq!(post(&mine, format!("do=add&variant={variant}&qty=abc")).await.location(), "/cart?note=bad_number");

    // Nobody else's page may put things into somebody's cart, and there is nothing else to send forms to.
    assert_eq!(shop.s.post("https://evil.example", "/cart", &mine, &add).await.status, 404, "a store that is not ours");
    let forged = axum::http::Request::builder()
        .method("POST")
        .uri("/cart")
        .header(header::HOST, "shop.example.com")
        .header(header::ORIGIN, "https://evil.example");
    assert_eq!(shop.s.send(forged.body(axum::body::Body::from(add.clone())).unwrap()).await.code(), "bad_origin");
    assert_eq!(post(&mine, add.clone()).await.status, 303);
    for path in ["/", "/futbolka-zirka-b", "/compare"] {
        assert_eq!(shop.s.post(ORIGIN, path, &mine, &add).await.status, 404, "{path}");
    }
    // A store on a domain of its own has forms of its own, and the admin panel does not live there.
    shop.store(json!({ "domains": ["my.example"] })).await;
    let r = shop.s.post("https://my.example", "/cart", &mine, &add).await;
    assert_eq!((r.status.as_u16(), r.location()), (303, "/cart"));
    shop.store(json!({ "status": "maintenance" })).await;
    assert_eq!(shop.s.post("https://my.example", "/cart", "", &add).await.status, 503, "the shop is closed");
}
