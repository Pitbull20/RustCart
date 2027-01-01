//! Blocks of modules on pages: from the package to the visitor.

#![allow(clippy::unwrap_used)]

mod site;

use rc_modules::testing::{FAQ, HOSTILE, edit, package, trust};
use serde_json::{Value, json};
use site::{Reply, Site};
use uuid::Uuid;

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
        let open = json!({ "status": "live", "locales": ["uk", "en"] });
        assert_eq!(shop.call("PATCH", &format!("/stores/{}", shop.store), open).await.status, 204);
        shop
    }
    async fn call(&self, method: &str, path: &str, body: Value) -> Reply {
        self.s.call(&self.me, method, path, body).await
    }
    async fn of_store(&self, method: &str, path: &str, body: Value) -> Reply {
        self.call(method, &format!("/stores/{}{path}", self.store), body).await
    }
    async fn install(&self, dir: &str) {
        let p = package(dir, |_| {});
        self.s.modules.install(&rc_app::Who::system(), p.clone(), trust(&p)).await.unwrap();
    }
    async fn draft(&self, blocks: &[Value]) -> Reply {
        let block = |c: &Value| json!({ "id": Uuid::now_v7(), "content": c });
        let slots = json!({ "main": blocks.iter().map(block).collect::<Vec<_>>() });
        self.of_store("PUT", "/layouts/home", json!({ "slots": slots })).await
    }
    async fn arrange(&self, blocks: &[Value]) {
        let r = self.draft(blocks).await;
        assert_eq!(r.status, 204, "{}", r.text());
        assert_eq!(self.of_store("POST", "/layouts/home/publish", json!({})).await.status, 204);
    }
    async fn page(&self, path: &str) -> String {
        let r = self.s.get("shop.example.com", path, "").await;
        assert_eq!(r.status, 200, "{}", r.text());
        r.text()
    }
}
fn faq(settings: Value) -> Value {
    json!({ "kind": "module", "module": "acme.faq", "block": "faq", "settings": settings })
}
fn trap(what: &str) -> Value {
    json!({ "kind": "module", "module": "evil.hostile", "block": "trap", "settings": { "do": what } })
}
fn text(words: &str) -> Value {
    json!({ "kind": "text", "html": { "uk": words } })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_puts_a_block_on_the_page() {
    let shop = Shop::new().await;
    assert_eq!(shop.of_store("GET", "/module-blocks", Value::Null).await.json(), json!([]));
    shop.install(FAQ).await;
    let offered = shop.of_store("GET", "/module-blocks", Value::Null).await.json();
    assert_eq!((offered[0]["module"].as_str(), offered[0]["title"]["en"].as_str()), (Some("acme.faq"), Some("Questions and answers")));

    let r = shop.draft(&[text("x"), faq(json!({ "items": [{ "question": "Є?" }] }))]).await;
    assert_eq!((r.code().as_str(), r.json()["field"].as_str()), ("required", Some("slots.main.1.settings.items.0.answer")));
    let items = json!([{ "question": "Є <доставка>?", "answer": "Так.\nЩодня." }]);
    shop.arrange(&[text("<p>Вище</p>"), faq(json!({ "items": items })), text("<p>Нижче</p>")]).await;
    let html = shop.page("/").await;
    let block =
        "<h2>Питання й відповіді</h2>\n<details open=\"\">\n  <summary>Є &lt;доставка&gt;?</summary>\n<p>Так.</p><p>Щодня.</p></details>";
    assert!(html.contains(block), "{html}");
    let place = |what: &str| html.find(what).unwrap();
    assert!(place("Вище") < place("block guest") && place("block guest") < place("Нижче"), "in its own place");

    // The owner calls it in another way, and only in one language.
    let words = shop.of_store("GET", "/words/uk", Value::Null).await.json();
    let of_module: Vec<&Value> = words.as_array().unwrap().iter().filter(|w| w["module"] == "acme.faq").collect();
    assert_eq!((of_module.len(), of_module[0]["key"].as_str()), (1, Some("acme.faq/title")));
    let write = async |words: Value| shop.of_store("PATCH", "/words/uk", json!({ "words": words })).await;
    assert_eq!(write(json!({ "acme.faq/title": "Часто питають", "find": "Розшукати" })).await.status, 204);
    for (key, value, why) in
        [("acme.faq/nema", "x", "unknown_text"), ("acme.nema/title", "x", "unknown_text"), ("acme.faq/title", "{ $x }", "strange_text")]
    {
        assert_eq!(write(json!({ key: value })).await.code(), why, "{key}");
    }
    let html = shop.page("/").await;
    assert!(html.contains("<h2>Часто питають</h2>") && html.contains("Розшукати"), "{html}");
    assert!(shop.page("/en/").await.contains("<h2>Questions and answers</h2>"));

    // A theme shows it in its own way, and has texts of the module at hand.
    let theme = |path: &str, text: &str| {
        let path = shop.s.t.dir().join("themes/mine").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    theme("modules/acme.faq/faq.html", "<form id=\"ask\">{{ t(\"title\") }}: {{ data.items[0].question }}, {{ t(\"home\") }}</form>");
    theme("theme.toml", "name = \"Mine\"\nversion = \"1\"");
    assert_eq!(shop.of_store("PUT", "/theme", json!({ "theme": "mine" })).await.status, 204);
    let html = shop.page("/").await;
    assert!(html.contains("<form id=\"ask\">Часто питають: Є &lt;доставка&gt;?, Головна</form>"), "{html}");
    theme("modules/acme.faq/faq.html", "<pre>{{ data|tojson(indent=2) }}</pre>");
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let html = shop.page("/").await;
    assert!(html.contains("\"question\": \"Є "), "this is how the guide advises to look at the data: {html}");
    theme("modules/acme.faq/faq.html", "<form id=\"ask\"></form>");

    // Without the module there is no block, and the rest of the page is as it was. Its place is kept.
    shop.s.modules.disable(&rc_app::Who::system(), "acme.faq").await.unwrap();
    let html = shop.page("/").await;
    assert!(html.contains("Вище") && html.contains("Нижче") && !html.contains("<form id=\"ask\">") && !html.contains("block guest"));
    let kept = shop.of_store("GET", "/layouts/home", Value::Null).await.json();
    assert_eq!(kept["published"]["main"][1]["content"]["module"], "acme.faq");
    let same: Vec<Value> = kept["published"]["main"].as_array().unwrap().iter().map(|b| b["content"].clone()).collect();
    assert_eq!(shop.draft(&same).await.status, 204, "everything else can still be changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_module_does_not_spoil_the_page() {
    let shop = Shop::new().await;
    shop.install(HOSTILE).await;
    let all = ["", "loop", "big", "json", "nowhere", "panic"].map(trap);
    shop.arrange(&[&all[..], &[text("<p>Нижче</p>")]].concat()).await;
    // The theme is built for the first visitor, and that is another story.
    shop.page("/search").await;
    let began = std::time::Instant::now();
    let html = shop.page("/").await;
    assert!(began.elapsed().as_millis() < 600, "{:?}", began.elapsed());
    assert!(html.contains("Нижче"));
    assert_eq!(html.matches("block guest").count(), 1, "one of them has something to show: {html}");
    let at = html.find("<div class=\"trap\">").unwrap_or_else(|| panic!("{html}"));
    let block = &html[at..at + html[at..].find("</div>").unwrap()];
    assert!(block.contains("Called ") && block.contains("&lt;script&gt;alert(1)&lt;/script&gt;"), "{block}");
    for evil in ["onclick", "style=", "id=", "data-swap", "javascript:", "iframe"] {
        assert!(!block.contains(evil), "{evil}: {block}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_shown_is_not_tried_for_every_visitor() {
    let shop = Shop::new().await;
    shop.install(HOSTILE).await;
    shop.arrange(&[trap("broken"), trap("tags")]).await;
    for _ in 0..4 {
        let html = shop.page("/").await;
        assert_eq!(html.matches("block guest").count(), 1, "the good one does not suffer: {html}");
        assert!(html.contains("Called "));
    }
    let complaints = "select count(*) from module_log where module_id = 'evil.hostile' and message like 'the block has not been shown%'";
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let n: i64 = sqlx::query_scalar(complaints).fetch_one(&shop.s.t.app.db).await.unwrap();
        if n > 0 {
            return assert_eq!(n, 1);
        }
    }
    panic!("the author will never know");
}

/// A small template can make a huge page: every paragraph opens again all tags that nobody has closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_grows_does_not_take_the_page_along() {
    let shop = Shop::new().await;
    let open: String = (0..90).map(|n| format!("<b class=\"{n}{}\">", "x".repeat(100))).collect();
    let p = package(FAQ, |f| _ = f.insert("templates/faq.html".into(), format!("<p>{open}{}", "<p>x".repeat(4000)).into_bytes()));
    assert!(rc_web::check_package(&p).is_ok(), "nobody can see it in the template");
    shop.s.modules.install(&rc_app::Who::system(), p.clone(), trust(&p)).await.unwrap();
    shop.arrange(&[faq(json!({ "items": [{ "question": "Є?", "answer": "Так." }] })), text("<p>Нижче</p>")]).await;
    let html = shop.page("/").await;
    assert!(html.contains("Нижче") && !html.contains("block guest") && html.len() < 100_000, "{} KB", html.len() >> 10);
}

#[test]
fn a_package_with_a_bomb_is_refused() {
    let bomb = package(FAQ, |f| edit(f, "templates/faq.html", "<h2>", "{% set a = data.title ~ data.title %}<h2>"));
    assert!(rc_web::check_package(&bomb).unwrap_err().contains("templates/faq.html"));
    let deep = package(FAQ, |f| _ = f.insert("locales/pl.ftl".into(), format!("title = {}", "{".repeat(200)).into_bytes()));
    assert!(rc_web::check_package(&deep).unwrap_err().contains("too many braces"));
    let long = package(FAQ, |f| edit(f, "templates/faq.html", "<h2>", &format!("{{{{ a{} }}}}<h2>", "-a".repeat(30_000))));
    assert!(rc_web::check_package(&long).unwrap_err().contains("longer than 500"));
    assert!(rc_web::check_package(&package(FAQ, |_| {})).is_ok());
}
