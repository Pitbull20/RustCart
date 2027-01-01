//! Themes as an owner, a designer and a visitor see them.

#![allow(clippy::unwrap_used)]

mod site;

use axum::http::header;
use rc_app::testing::PASSWORD;
use serde_json::{Value, json};
use site::{Reply, Site, cookie};

struct Shop {
    s: Site,
    me: String,
    store: String,
}
impl Shop {
    async fn new() -> Self {
        let s = Site::new().await;
        let me = s.owner().await;
        let store = json!({ "code": "main", "name": "Дім", "locale": "uk", "currency": "UAH", "timezone": "UTC", "country": "UA" });
        let store = s.call(&me, "POST", "/stores", store).await.id();
        let shop = Shop { s, me, store };
        assert_eq!(shop.call("PATCH", &format!("/stores/{}", shop.store), json!({ "status": "live" })).await.status, 204);
        shop.call("POST", "/categories", json!({ "changes": { "translations": { "uk": { "name": "Одяг" } } } })).await.id();
        shop
    }
    async fn call(&self, method: &str, path: &str, body: Value) -> Reply {
        self.s.call(&self.me, method, path, body).await
    }
    async fn get(&self, path: &str) -> Reply {
        self.s.get("shop.example.com", path, "").await
    }
    async fn home(&self) -> String {
        let r = self.get("/").await;
        assert_eq!(r.status, 200, "{}", r.text());
        r.text()
    }
    /// A file in the folder of themes, as a designer would put it there.
    fn put(&self, path: &str, text: &str) {
        let path = self.s.t.dir().join("themes").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    async fn wear(&self, theme: &str) -> Reply {
        self.call("PUT", &format!("/stores/{}/theme", self.store), json!({ "theme": theme })).await
    }
    async fn tune(&self, theme: &str, values: Value) -> Reply {
        self.call("PUT", &format!("/stores/{}/theme/{theme}/settings", self.store), json!({ "values": values })).await
    }
    async fn edit(&self, theme: &str, changes: Value) -> Reply {
        self.call("PATCH", &format!("/themes/{theme}/files"), json!({ "changes": changes })).await
    }
    async fn files(&self, theme: &str) -> Value {
        self.call("GET", &format!("/themes/{theme}/files"), Value::Null).await.json()
    }
    async fn publish(&self, theme: &str) -> Reply {
        let version = self.files(theme).await["version"].clone();
        self.call("POST", &format!("/themes/{theme}/publish"), json!({ "version": version })).await
    }
}
/// Address of a file on the page: `/theme/mine-0123.css`.
fn link(html: &str, name: &str) -> String {
    let at = html.find(&format!("/theme/{name}-")).unwrap_or_else(|| panic!("no {name} in {html}"));
    html[at..].split('"').next().unwrap().into()
}
const MANIFEST: &str = "name = \"Mine\"\nversion = \"1\"\nstyles = [\"mine.css\"]\n[[settings]]\nname = \"ink\"\nkind = \"color\"\ndefault = \"#112233\"\nlabel = { en = \"Text\" }\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_becomes_the_look_of_the_store() {
    let shop = Shop::new().await;
    assert!(!shop.home().await.contains("/theme/settings-"), "the standard theme has its own colours in its styles");
    assert_eq!(shop.wear("mine").await.code(), "broken_theme", "there is no such folder");
    shop.put("mine/theme.toml", MANIFEST);
    shop.put("mine/assets/mine.css", "a { color: red }");
    shop.put("mine/partials/footer.html", "<footer>Мій підвал</footer>");
    let all = shop.call("GET", "/themes", Value::Null).await.json();
    assert_eq!((all[0]["code"].as_str(), all[1]["name"].as_str(), all.as_array().unwrap().len()), (Some("default"), Some("Mine"), 2));
    assert_eq!(shop.wear("mine").await.status, 204);
    let html = shop.home().await;
    assert!(html.contains("Мій підвал") && html.contains("/theme/shop-") && html.contains("Одяг"), "{html}");
    let r = shop.get(&link(&html, "mine")).await;
    assert_eq!(
        (r.text().as_str(), r.headers[header::CACHE_CONTROL].to_str().unwrap()),
        ("a { color: red }", "public, max-age=31536000, immutable")
    );
    let settings = link(&html, "settings");
    assert!(shop.get(&settings).await.text().contains("--ink: #112233;"), "defaults of the child");

    // Colours are a file of their own: the policy of the shop does not let styles into the page.
    assert_eq!(shop.tune("mine", json!({ "ink": "#445566", "corner": 0.5 })).await.status, 204);
    let new = link(&shop.home().await, "settings");
    assert_ne!(new, settings);
    let css = shop.get(&new).await.text();
    assert!(css.contains("--ink: #445566;") && css.contains("--corner: 0.5rem;"), "{css}");
    // Another process has not made this file and makes it out of the store.
    let r = shop.get("/theme/settings-000000000000.css").await;
    assert_eq!((r.text(), r.headers[header::CACHE_CONTROL].to_str().unwrap()), (css, "no-cache"));
    for (values, field) in [
        (json!({ "ink": "red" }), "values.ink"),
        (json!({ "ink": "#112233;}" }), "values.ink"),
        (json!({ "corner": 9 }), "values.corner"),
        (json!({ "nema": 1 }), "values.nema"),
        (json!({ "logo": "01890a5d-ac96-774b-bcce-b302099a8057" }), "values.logo"),
    ] {
        let r = shop.tune("mine", values).await;
        assert_eq!((r.status.as_u16(), r.json()["field"].as_str()), (422, Some(field)), "{}", r.text());
    }

    // A theme that has disappeared does not take the shop with it.
    std::fs::remove_dir_all(shop.s.t.dir().join("themes/mine")).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert!(shop.home().await.contains("Одяг"));
    let state = shop.call("GET", &format!("/stores/{}/theme", shop.store), Value::Null).await.json();
    assert!(state["problem"].as_str().unwrap().contains("mine"), "{state}");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_edited_as_a_draft_and_published_whole() {
    let shop = Shop::new().await;
    let old = shop.home().await;
    let footer = "partials/footer.html";
    assert_eq!(shop.edit("default", json!({ footer: "<footer>Новий</footer>" })).await.status, 204);
    assert_eq!(shop.home().await, old, "nobody sees a draft");
    let f = shop.files("default").await;
    let of = |f: &Value, path: &str| f["files"].as_array().unwrap().iter().find(|x| x["path"] == path).unwrap().clone();
    assert_eq!((of(&f, footer)["drafted"].clone(), of(&f, "pages/home.html")["drafted"].clone()), (json!(true), json!(false)));
    assert_eq!(f["stores"], json!([shop.store]));

    // By the link everybody sees it, on every page, until they have had enough.
    let trial = shop.call("GET", &format!("/stores/{}/theme", shop.store), Value::Null).await.json()["trial"].as_str().unwrap().to_string();
    let r = shop.get(&format!("/odiah?theme={trial}")).await;
    assert_eq!((r.status.as_u16(), r.location()), (303, "/odiah"));
    let worn = cookie(&r);
    let html = shop.s.get("shop.example.com", "/", &worn).await.text();
    assert!(html.contains("<footer>Новий</footer>") && html.contains("приміряєте тему"), "{html}");
    assert_eq!(cookie(&shop.get("/?theme=").await), "theme=");
    let forged = shop.get(&format!("/?theme={}", trial.replace("default", "night"))).await;
    assert_eq!(cookie(&forged), "theme=", "a signature is for one theme");

    // What cannot be built is not published, and says where the mistake is.
    assert_eq!(shop.edit("default", json!({ "pages/home.html": "{% if %}" })).await.status, 204);
    let r = shop.publish("default").await;
    assert_eq!(r.code(), "broken_theme");
    assert!(r.text().contains("pages/home.html:1"), "{}", r.text());
    assert_eq!(shop.edit("default", json!({ "pages/home.html": null })).await.status, 204);
    assert_eq!(shop.publish("default").await.status, 204);
    assert!(shop.home().await.contains("<footer>Новий</footer>"));

    let r = shop.call("GET", &format!("/themes/default/file?path={footer}"), Value::Null).await.json();
    assert!(r["text"] == "<footer>Новий</footer>" && r["original"].as_str().unwrap().contains("class=\"bottom\""), "{r}");
    let back = json!({ "revision": null });
    assert_eq!(shop.call("POST", "/themes/default/revert", back).await.status, 204);
    assert_eq!(shop.home().await, old);
    assert_eq!(shop.call("POST", "/themes/default/revert", json!({ "revision": 1 })).await.status, 204);
    assert!(shop.home().await.contains("<footer>Новий</footer>"));

    for bad in ["../../master.key", "pages/x.php", "assets/font.woff2", "/etc/passwd", "pages/../../x.html"] {
        assert_eq!(shop.edit("default", json!({ bad: "x" })).await.code(), "bad_path", "{bad}");
    }
    assert_eq!(shop.edit("nema", json!({ footer: "x" })).await.code(), "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_a_theme_cannot_show_is_still_there() {
    let shop = Shop::new().await;
    shop.put("mine/theme.toml", MANIFEST);
    shop.put("mine/assets/mine.css", "a{}");
    // It is built well, and fails only when somebody comes.
    shop.put("mine/pages/category.html", "{{ page.nothing.like.that }}");
    assert_eq!(shop.wear("mine").await.status, 204);
    let r = shop.get("/odiah").await;
    assert_eq!(r.status, 200, "customers get it from the standard theme");
    assert!(r.text().contains("Одяг") && r.text().contains("class=\"heading\""), "{}", r.text());
    let trial = shop.call("GET", &format!("/stores/{}/theme", shop.store), Value::Null).await.json()["trial"].as_str().unwrap().to_string();
    let worn = cookie(&shop.get(&format!("/?theme={trial}")).await);
    let r = shop.s.get("shop.example.com", "/odiah", &worn).await;
    assert_eq!(r.status, 500);
    assert!(r.text().contains("pages/category.html:1"), "whoever tries it on sees the mistake: {}", r.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn files_of_a_theme_are_for_the_trusted() {
    let shop = Shop::new().await;
    let role = json!({ "name": "Редактор", "permissions": ["content.write", "content.read", "store.read"] });
    let role = shop.call("POST", "/roles", role).await.id();
    let invite = json!({ "email": "e@example.com", "name": "E", "grants": [{ "role_id": role, "store_id": null, "vendor_id": null }] });
    let r = shop.call("POST", "/staff", invite).await;
    let link = r.json()["link"].as_str().unwrap_or_else(|| panic!("{}", r.text())).to_string();
    let token = link.split('#').next_back().unwrap();
    let editor = cookie(&shop.s.call("", "POST", "/auth/link/use", json!({ "token": token, "password": PASSWORD })).await);
    let call = async |method: &str, path: &str, body: Value| shop.s.call(&editor, method, path, body).await;
    let path = format!("/stores/{}/theme/default/settings", shop.store);
    assert_eq!(call("PUT", &path, json!({ "values": { "ink": "#000000" } })).await.status, 204, "colours are not code");
    for (method, path, body) in [
        ("GET", "/themes/default/files", Value::Null),
        ("GET", "/themes/default/file?path=theme.toml", Value::Null),
        ("PATCH", "/themes/default/files", json!({ "changes": { "assets/shop.js": "x" } })),
        ("POST", "/themes/default/publish", json!({ "version": 0 })),
        ("POST", "/themes/default/revert", json!({ "revision": null })),
    ] {
        assert_eq!(call(method, path, body).await.code(), "denied", "{method} {path}");
    }
    // The owner has entered the password long ago.
    shop.s.t.clock.advance(jiff::SignedDuration::from_mins(20));
    assert_eq!(shop.edit("default", json!({ "assets/shop.js": "x" })).await.code(), "confirm_required");
}
