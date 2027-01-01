//! Pages, menus, blocks and own words: what a visitor sees of them, and what they must not see.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::content::layout::{
    self, GetLayout, LayoutView, ListLayouts, PageKind, PublishLayout, SaveDraft, ShowRevision, Slots, Whereabouts,
};
use rc_app::content::menu::{ListMenus, SaveMenu};
use rc_app::content::page::{CreatePage, DeletePage, GetPage, UpdatePage};
use rc_app::content::words::{GetWords, SaveWords};
use rc_app::storefront::{self, BlockShown, Blocks, MenuLink, SitemapPart, Target, Visit};
use rc_app::{Result, media};
use serde_json::{Value, json};
use shop::{Shop, code, field, from};
use uuid::Uuid;

impl Shop {
    async fn visit(&self, locale: &str) -> Visit {
        let front = storefront::find(&self.t.app, "shop.example", true).await.unwrap().unwrap();
        Visit::new(&self.t.app, front, locale, None).unwrap()
    }
    async fn page(&self, v: Value) -> Result<Uuid> {
        self.t.app.execute(&self.owner, &CreatePage { changes: from(v) }).await
    }
    async fn titled(&self, title: &str) -> Uuid {
        self.page(json!({ "status": "published", "translations": { "uk": { "title": title } } })).await.unwrap()
    }
    async fn change_page(&self, id: Uuid, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &UpdatePage { id, version: None, changes: from(v) }).await
    }
    async fn menu(&self, slot: &str, items: Value) -> Result<()> {
        let c = SaveMenu { store: self.store, slot: slot.into(), items: from(items), version: None };
        self.t.app.execute(&self.owner, &c).await
    }
    async fn header(&self, locale: &str) -> Vec<MenuLink> {
        storefront::menu(&self.t.app, &self.visit(locale).await).await.unwrap().menus["header"].clone()
    }
    fn home(&self) -> Whereabouts {
        Whereabouts { store: self.store, kind: PageKind::Home, entity: None }
    }
    async fn draft(&self, at: Whereabouts, slots: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &SaveDraft { at, slots: from(slots), version: None }).await
    }
    async fn publish(&self, at: Whereabouts) -> Result<i32> {
        self.t.app.execute(&self.owner, &PublishLayout { at, version: None }).await
    }
    async fn put(&self, at: Whereabouts, slots: Value) {
        self.draft(at, slots).await.unwrap();
        self.publish(at).await.unwrap();
    }
    async fn layout(&self, at: Whereabouts) -> LayoutView {
        self.t.app.query(&self.owner, &GetLayout(at)).await.unwrap()
    }
    async fn blocks_for(&self, locale: &str, at: Whereabouts, draft: Option<&Slots>) -> Blocks {
        let mut v = self.visit(locale).await;
        v.arrange(at.kind, at.entity, draft);
        let tree = storefront::menu(&self.t.app, &v).await.unwrap();
        storefront::blocks(&self.t.app, &v, &tree).await.unwrap()
    }
    async fn shown(&self, at: Whereabouts) -> Vec<String> {
        said(&self.blocks_for("uk", at, None).await)
    }
}
/// Every block in a few words.
fn said(blocks: &Blocks) -> Vec<String> {
    let names = |all: Vec<&str>| all.join(", ");
    let one = |b: &BlockShown| match b {
        BlockShown::Text { html, .. } => html.clone(),
        BlockShown::Slides { slides } => names(slides.iter().map(|s| s.url.as_deref().unwrap_or("—")).collect()),
        BlockShown::Products { products, .. } => names(products.iter().map(|p| p.name.as_str()).collect()),
        BlockShown::Categories { tiles, .. } => names(tiles.iter().map(|t| t.name.as_str()).collect()),
        BlockShown::Module { module, block, .. } => format!("{module}/{block}"),
    };
    blocks.values().flatten().map(|b| one(&b.content)).collect()
}
fn block(content: Value) -> Value {
    json!({ "id": Uuid::now_v7(), "content": content })
}
fn text(words: &str) -> Value {
    block(json!({ "kind": "text", "html": { "uk": words } }))
}
fn products(source: Value, limit: usize) -> Value {
    block(json!({ "kind": "products", "source": source, "limit": limit }))
}
/// `Одяг(Футболки, Штани)`
fn lines(menu: &[MenuLink]) -> String {
    let one = |m: &MenuLink| {
        let inside = if m.children.is_empty() { String::new() } else { format!("({})", lines(&m.children)) };
        format!("{}{inside}", if m.text.is_empty() { m.kind } else { &m.text })
    };
    menu.iter().map(one).collect::<Vec<_>>().join(", ")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_lives_by_the_same_rules_as_a_category() {
    let s = Shop::new().await;
    let id = s
        .page(json!({ "translations": { "uk": { "title": "Доставка", "body_html": "<p onclick=\"x()\">Поштою<script>x</script></p>" },
                                        "en": { "title": "Delivery" } } }))
        .await
        .unwrap();
    let v = s.visit("uk").await;
    let look = async |drafts| storefront::text_page(&s.t.app, &v, id, drafts).await.unwrap();
    assert!(look(false).await.is_none(), "a draft");
    assert!(look(true).await.unwrap().draft);
    s.change_page(id, json!({ "status": "published" })).await.unwrap();
    let p = look(false).await.unwrap();
    assert_eq!((p.name.as_str(), p.body_html.as_str(), p.url.as_str()), ("Доставка", "<p>Поштою</p>", "/dostavka"));
    assert_eq!(p.languages["en"], "/en/delivery");
    assert_eq!(storefront::resolve(&s.t.app, s.store, "dostavka").await.unwrap(), Some(Target::Page(id)));
    let map = async || {
        let all = storefront::sitemap_part(&s.t.app, &s.visit("uk").await, SitemapPart::Sections).await.unwrap();
        all.into_iter().map(|e| e.url).collect::<Vec<_>>()
    };
    assert_eq!(map().await, ["/", "/en/", "/en/delivery", "/dostavka"]);

    // One address, one page: a category cannot take it, and the old one leads to the new one.
    s.category("Доставка", None).await;
    assert!(matches!(storefront::resolve(&s.t.app, s.store, "dostavka-2").await.unwrap(), Some(Target::Category(_))));
    assert_eq!(field(s.change_page(id, json!({ "addresses": { "uk": "cart" } })).await).0, "address_reserved");
    s.change_page(id, json!({ "addresses": { "uk": "dostavka/ukraina" } })).await.unwrap();
    assert_eq!(storefront::resolve(&s.t.app, s.store, "dostavka").await.unwrap(), Some(Target::Page(id)));

    // In another store it is not there.
    s.change_page(id, json!({ "stores": [] })).await.unwrap();
    assert!(look(true).await.is_none());
    let before = s.t.app.query(&s.owner, &GetPage { id }).await.unwrap().version;
    s.change_page(id, json!({ "stores": [] })).await.unwrap();
    assert_eq!(s.t.app.query(&s.owner, &GetPage { id }).await.unwrap().version, before, "nothing has changed");
    assert_eq!(field(s.change_page(id, json!({ "translations": { "uk": null, "en": null } })).await).0, "required");
    s.t.app.execute(&s.owner, &DeletePage { id }).await.unwrap();
    assert_eq!(storefront::resolve(&s.t.app, s.store, "dostavka/ukraina").await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_menu_shows_things_as_they_are_now() {
    let s = Shop::new().await;
    let clothes = s.category("Одяг", None).await;
    let shirts = s.category("Футболки", Some(clothes)).await;
    let page = s.titled("Про нас").await;
    let thing = s.goods("Біла", shirts, "1").await;
    assert_eq!(lines(&s.header("uk").await), "categories(Одяг(Футболки))", "until the owner has touched it");
    let category = |id: Uuid| json!({ "kind": "category", "id": id });
    s.menu(
        "header",
        json!([
            { "target": { "kind": "home" } },
            { "target": category(clothes), "children": [{ "target": category(shirts), "label": { "uk": "Майки" } }, { "target": { "kind": "product", "id": thing } }] },
            { "target": { "kind": "heading" }, "label": { "uk": "Інфо", "en": "Info" }, "children": [{ "target": { "kind": "page", "id": page } }] },
            { "target": { "kind": "url", "url": "tel:+380441234567" }, "label": { "uk": "Телефон" } },
        ]),
    )
    .await
    .unwrap();
    assert_eq!(lines(&s.header("uk").await), "home, Одяг(Майки, Біла), Інфо(Про нас), Телефон");
    let english = s.header("en").await;
    assert_eq!((english[2].text.as_str(), english[2].lang.as_deref(), english[3].lang.as_deref()), ("Info", None, Some("uk")));

    // A new name is a new name in the menu too, and what a visitor may not see is not there.
    s.update_category(clothes, json!({ "translations": { "uk": { "name": "Вбрання" } } })).await.unwrap();
    s.change_page(page, json!({ "status": "draft" })).await.unwrap();
    s.update(thing, json!({ "status": "archived" })).await.unwrap();
    assert_eq!(lines(&s.header("uk").await), "home, Вбрання(Майки), Телефон", "a heading over nothing goes as well");
    s.update_category(clothes, json!({ "status": "hidden" })).await.unwrap();
    assert_eq!(lines(&s.header("uk").await), "home, Телефон", "with everything below it");

    for (bad, why) in [
        (json!([{ "target": { "kind": "url", "url": "javascript:x" }, "label": { "uk": "x" } }]), ("bad_link", "items.0.target.url")),
        (json!([{ "target": { "kind": "url", "url": "/x" } }]), ("required", "items.0.label.uk")),
        (json!([{ "target": { "kind": "home" }, "label": { "xx": "x" } }]), ("unknown_language", "items.0.label.xx")),
        (json!(vec![json!({ "target": { "kind": "home" } }); 201]), ("too_many", "items")),
    ] {
        let e = field(s.menu("header", bad).await);
        assert_eq!((e.0, e.1.as_str()), why);
    }
    let deep = |inside: Value| json!([{ "target": { "kind": "home" }, "children": inside }]);
    assert_eq!(field(s.menu("header", deep(deep(deep(deep(json!([])))))).await).0, "too_deep");
    assert_eq!(field(s.menu("nowhere", json!([])).await).0, "unknown_place");
    // Two people, one menu.
    let version = s.t.app.query(&s.owner, &ListMenus { store: s.store }).await.unwrap()[0].version;
    let save = |v| SaveMenu { store: s.store, slot: "header".into(), items: Some(vec![]), version: Some(v) };
    assert_eq!(code(s.t.app.execute(&s.owner, &save(version - 1)).await), "stale");
    s.t.app.execute(&s.owner, &save(version)).await.unwrap();
    assert!(s.header("uk").await.is_empty(), "an empty menu is what has been asked for");
    s.menu("header", json!(null)).await.unwrap();
    s.update_category(clothes, json!({ "status": "active" })).await.unwrap();
    assert_eq!(lines(&s.header("uk").await), "categories(Вбрання(Футболки))", "as the theme has it");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_show_only_what_is_on_sale_here() {
    let s = Shop::new().await;
    let (a, b) = (s.category("А", None).await, s.category("Б", None).await);
    let inside = s.category("Глибше", Some(a)).await;
    let (one, two) = (s.goods("Один", a, "10").await, s.goods("Два", inside, "20").await);
    let three = s.goods("Три", b, "30").await;
    assert_eq!(s.shown(s.home()).await, ["А, Б", "Три, Два, Один"], "until the owner has touched it");

    let variant = s.get(two).await.variants[0].id;
    s.update(two, json!({ "variants": [{ "id": variant, "prices": { "UAH": { "amount": "20", "compare_at": "25" } } }] })).await.unwrap();
    let slots = json!({ "main": [
        products(json!({ "kind": "newest" }), 2),
        products(json!({ "kind": "discounted" }), 5),
        products(json!({ "kind": "category", "id": a }), 5),
        products(json!({ "kind": "chosen", "ids": [three, one] }), 5),
        block(json!({ "kind": "categories", "ids": [b, a] })),
    ] });
    s.put(s.home(), slots).await;
    assert_eq!(s.shown(s.home()).await, ["Три, Два", "Два", "Два, Один", "Три, Один", "Б, А"]);
    s.update(three, json!({ "status": "archived" })).await.unwrap();
    s.update_category(a, json!({ "status": "hidden" })).await.unwrap();
    assert_eq!(s.shown(s.home()).await, ["Два, Один", "Два", "Один", "Б"], "a block with nothing in it is not there");
    let second = s.another_store("second").await;
    s.update(two, json!({ "stores": [second] })).await.unwrap();
    assert_eq!(s.shown(s.home()).await, ["Один", "Один", "Б"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_seen_only_by_a_signed_link() {
    let s = Shop::new().await;
    let home = s.home();
    s.put(home, json!({ "main": [text("<p>Перше</p>")] })).await;
    s.draft(home, json!({ "main": [text("<p>Друге</p>")] })).await.unwrap();
    assert_eq!(s.shown(home).await, ["<p>Перше</p>"]);
    let signature = layout::sign_preview(&s.t.app, home);
    let look = async |at, signature: &str| {
        let draft = layout::preview(&s.t.app, at, signature).await.unwrap();
        match draft {
            Some(p) => Some((p.draft, said(&s.blocks_for("uk", at, p.slots.as_ref()).await))),
            None => None,
        }
    };
    assert_eq!(look(home, &signature).await.unwrap(), (true, vec!["<p>Друге</p>".to_string()]));
    let search = Whereabouts { kind: PageKind::Search, ..home };
    assert!(look(search, &signature).await.is_none(), "for this page only");
    let (until, sign) = signature.split_once('.').unwrap();
    for forged in [format!("{}.{sign}", until.parse::<i64>().unwrap() + 1), format!("{until}.00"), "x".into(), String::new(), ".".into()] {
        assert!(look(home, &forged).await.is_none(), "{forged}");
    }
    s.publish(home).await.unwrap();
    assert_eq!(look(home, &signature).await.unwrap(), (false, vec!["<p>Друге</p>".to_string()]), "not a draft any more");
    s.t.clock.advance(jiff::SignedDuration::from_hours(8 * 24));
    assert!(look(home, &signature).await.is_none(), "for a week only");
}

#[tokio::test(flavor = "multi_thread")]
async fn publishing_can_be_undone() {
    let s = Shop::new().await;
    let home = s.home();
    assert_eq!(code(s.publish(home).await), "nothing_to_publish");
    for n in 1..=3 {
        s.put(home, json!({ "main": [text(&format!("<p>{n}</p>"))] })).await;
    }
    let show = async |number| s.t.app.execute(&s.owner, &ShowRevision { at: home, number, version: None }).await;
    show(Some(1)).await.unwrap();
    assert_eq!(s.shown(home).await, ["<p>1</p>"]);
    assert_eq!(code(show(Some(9)).await), "not_found");
    s.draft(home, json!({ "main": [text("<p>4</p>")] })).await.unwrap();
    assert_eq!(s.publish(home).await.unwrap(), 4, "numbers are not used twice");
    show(None).await.unwrap();
    assert!(s.shown(home).await.is_empty(), "as the theme has it, and there is nothing to sell yet");
    let l = s.layout(home).await;
    assert_eq!((l.live, l.published, l.revisions.iter().map(|r| r.number).collect::<Vec<_>>()), (None, None, vec![4, 3, 2, 1]));
    let stale = SaveDraft { at: home, slots: None, version: Some(l.version - 1) };
    assert_eq!(code(s.t.app.execute(&s.owner, &stale).await), "stale");
    // A draft that is the same as what is on show is not a draft.
    show(Some(4)).await.unwrap();
    let live = serde_json::to_value(s.layout(home).await.published).unwrap();
    s.draft(home, live).await.unwrap();
    assert!(s.layout(home).await.draft.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_page_may_have_blocks_of_its_own() {
    let s = Shop::new().await;
    let (a, b) = (s.category("А", None).await, s.category("Б", None).await);
    let all = Whereabouts { store: s.store, kind: PageKind::Category, entity: None };
    let only = Whereabouts { entity: Some(a), ..all };
    s.put(all, json!({ "top": [text("<p>усі</p>")] })).await;
    s.put(only, json!({ "top": [text("<p>лише А</p>")] })).await;
    assert_eq!(s.shown(only).await, ["<p>лише А</p>"]);
    assert_eq!(s.shown(Whereabouts { entity: Some(b), ..all }).await, ["<p>усі</p>"]);
    let e = field(s.draft(Whereabouts { entity: Some(Uuid::now_v7()), ..all }, json!({})).await);
    assert_eq!(e.0, "unknown_page");
    assert_eq!(field(s.draft(Whereabouts { entity: Some(a), ..s.home() }, json!({})).await).0, "unknown_page");
    s.t.app.execute(&s.owner, &rc_app::catalog::category::DeleteCategory { id: a }).await.unwrap();
    let lines = s.t.app.query(&s.owner, &ListLayouts { store: s.store }).await.unwrap();
    assert_eq!(lines.iter().map(|l| l.entity_id).collect::<Vec<_>>(), [None], "it goes together with its category");

    // An older version deletes only the category itself.
    s.put(Whereabouts { entity: Some(b), ..all }, json!({ "top": [text("<p>лише Б</p>")] })).await;
    for table in ["url_canonical", "url_path"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("delete from {table} where entity_id = $1"))).bind(b).execute(&s.t.db.pool).await.unwrap();
    }
    sqlx::query("delete from category where id = $1").bind(b).execute(&s.t.db.pool).await.unwrap();
    rc_app::catalog::ready::mend(&s.t.app, &rc_app::Who::system()).await.unwrap();
    assert_eq!(s.count("select count(*) from page_layout").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_know_their_time_and_language() {
    let s = Shop::new().await;
    let now = s.t.app.now();
    let hours = |n| now + jiff::SignedDuration::from_hours(n);
    let with = |words: &str, more: Value| {
        let mut b = text(words);
        b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        b
    };
    let slots = json!({ "main": [
        with("<p>завжди</p>", json!({})),
        with("<p>згодом</p>", json!({ "from": hours(1) })),
        with("<p>досі</p>", json!({ "until": hours(1) })),
        with("<p>англійцям</p>", json!({ "locales": ["en"] })),
    ] });
    s.put(s.home(), slots).await;
    assert_eq!(s.shown(s.home()).await, ["<p>завжди</p>", "<p>досі</p>"]);
    assert_eq!(said(&s.blocks_for("en", s.home(), None).await), ["<p>завжди</p>", "<p>досі</p>", "<p>англійцям</p>"]);
    s.t.clock.advance(jiff::SignedDuration::from_hours(2));
    assert_eq!(s.shown(s.home()).await, ["<p>завжди</p>", "<p>згодом</p>"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_banner_holds_its_picture() {
    let s = Shop::new().await;
    let (first, second) = (s.picture().await, s.picture().await);
    let page = s.titled("Акція").await;
    let banner = |id: Uuid, more: Value| {
        let mut slide = json!({ "media_id": id, "alt": { "uk": "Знижки" } });
        slide.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({ "main": [block(json!({ "kind": "slides", "slides": [slide] }))] })
    };
    s.put(s.home(), banner(first, json!({ "link": { "kind": "page", "id": page } }))).await;
    assert_eq!(s.shown(s.home()).await, ["/aktsiia"]);
    let delete = async |id| s.t.app.execute(&s.owner, &media::DeleteMedia { id }).await;
    assert_eq!(code(delete(first).await), "media_in_use");
    s.put(s.home(), banner(second, json!({}))).await;
    delete(first).await.unwrap();
    // The first revision is still there, and has nothing to show.
    s.t.app.execute(&s.owner, &ShowRevision { at: s.home(), number: Some(1), version: None }).await.unwrap();
    assert!(s.shown(s.home()).await.is_empty());

    let wrong = [
        (banner(Uuid::now_v7(), json!({})), "bad_picture"),
        (banner(second, json!({ "alt": {}, "link": { "kind": "home" } })), "required"),
        (banner(second, json!({ "link": { "kind": "url", "url": "javascript:x" } })), "bad_link"),
        (json!({ "main": [block(json!({ "kind": "slides", "slides": [] }))] }), "required"),
        (json!({ "main": [products(json!({ "kind": "newest" }), 25)] }), "bad_number"),
        (json!({ "main": [products(json!({ "kind": "chosen", "ids": [] }), 5)] }), "required"),
        (json!({ "main": [text("<script>x</script>")] }), "required"),
        (json!({ "main": vec![text("<p>x</p>"); 2] }), "repeated"),
        (json!({ "main": (0..41).map(|_| text("<p>x</p>")).collect::<Vec<_>>() }), "too_many"),
    ];
    for (slots, why) in wrong {
        assert_eq!(field(s.draft(s.home(), slots.clone()).await).0, why, "{slots}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn own_words_are_kept_by_store_and_language() {
    let s = Shop::new().await;
    let save = async |locale: &str, words: Value| {
        s.t.app.execute(&s.owner, &SaveWords { store: s.store, locale: locale.into(), words: from(words) }).await
    };
    save("uk", json!({ "find": " Шукати ", "home": "Дім" })).await.unwrap();
    let words = async |locale: &str| s.visit(locale).await.front.look.words(locale).map(|w| w.len());
    assert_eq!((words("uk").await, words("en").await), (Some(2), None));
    save("uk", json!({ "home": null, "find": "" })).await.unwrap();
    assert_eq!(words("uk").await, None, "an empty one is the one of the theme");
    save("pl", json!({ "find": "Szukaj" })).await.unwrap();
    let get = GetWords { store: s.store, locale: "pl".into() };
    assert_eq!(s.t.app.query(&s.owner, &get).await.unwrap()["find"], "Szukaj", "before the store begins to speak it");
    assert_eq!(field(save("no such", json!({})).await).0, "bad_locale");
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_the_look_needs_the_right_for_it() {
    let s = Shop::new().await;
    let reader = s.person("r@example.com", &["content.read", "catalog.write"]).await;
    let c = SaveMenu { store: s.store, slot: "header".into(), items: Some(vec![]), version: None };
    assert_eq!(code(s.t.app.execute(&reader, &c).await), "denied");
    assert!(s.t.app.query(&reader, &ListMenus { store: s.store }).await.is_ok());
    let stranger = s.person("c@example.com", &["catalog.write", "catalog.read"]).await;
    assert_eq!(code(s.t.app.query(&stranger, &GetLayout(s.home())).await), "denied");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shop_survives_what_a_newer_version_has_made() {
    let s = Shop::new().await;
    s.category("Одяг", None).await;
    let home = s.home();
    s.put(home, json!({ "main": [text("<p>Вітання</p>")] })).await;
    s.menu("header", json!([{ "target": { "kind": "home" } }])).await.unwrap();
    // The owner has worked with a newer version and has gone back to this one.
    let picture = s.picture().await;
    let video = json!([{ "id": Uuid::now_v7(), "content": { "kind": "video", "poster_media_id": picture } }]);
    for sql in [
        "update page_layout_revision set blocks = jsonb_set(blocks, '{main}', $1 || (blocks -> 'main'))",
        "update menu set items = items || '[{\"target\": {\"kind\": \"brand\"}}]' where $1::jsonb is not null",
        "update store set look_version = look_version + 1 where $1::jsonb is not null",
    ] {
        sqlx::query(sql).bind(&video).execute(&s.t.db.pool).await.unwrap();
    }
    assert_eq!(s.shown(home).await, ["<p>Вітання</p>"], "everything else goes on");
    assert_eq!(lines(&s.header("uk").await), "home");
    assert_eq!(s.t.app.query(&s.owner, &ListMenus { store: s.store }).await.unwrap()[0].unread, 1);
    let l = s.layout(home).await;
    assert_eq!((l.unread, l.published.unwrap()["main"].len()), (1, 1), "and the owner is told");
    s.draft(home, json!({ "main": [text("<p>Нове</p>")] })).await.unwrap();
    let delete = async || s.t.app.execute(&s.owner, &media::DeleteMedia { id: picture }).await;
    assert_eq!(code(delete().await), "media_in_use", "it will be needed when the newer version is back");
    s.publish(home).await.unwrap();
    assert_eq!(s.shown(home).await, ["<p>Нове</p>"]);
    delete().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn texts_of_a_removed_language_stay() {
    let s = Shop::new().await;
    let menu = |words: &str| json!([{ "target": { "kind": "home" }, "label": { "uk": words, "en": "House" } }]);
    let id = Uuid::now_v7();
    let slots = |uk: &str, en: &str| {
        let content = json!({ "kind": "text", "html": { "uk": uk, "en": en } });
        json!({ "main": [{ "id": id, "content": content, "locales": ["uk", "en"] }] })
    };
    s.menu("header", menu("Дім")).await.unwrap();
    s.draft(s.home(), slots("<p>1</p>", "<p>one</p>")).await.unwrap();
    s.set(|x| x.locales = Some(vec!["uk".into()])).await;
    s.menu("header", menu("Домівка")).await.unwrap();
    s.draft(s.home(), slots("<p>2</p>", "<p>one</p>")).await.unwrap();
    let e = field(s.draft(s.home(), slots("<p>2</p>", "<p>two</p>")).await);
    assert_eq!((e.0, e.1.as_str()), ("unknown_language", "slots.main.0.html.en"), "nothing new can be written in it");
    s.publish(s.home()).await.unwrap();
    s.set(|x| x.locales = Some(vec!["uk".into(), "en".into()])).await;
    assert_eq!(lines(&s.header("en").await), "House", "it is back");
    assert_eq!(said(&s.blocks_for("en", s.home(), None).await), ["<p>one</p>"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_name_does_not_push_out_the_right_one() {
    let s = Shop::new().await;
    let clothes = s.category("Одяг", None).await;
    s.update_category(clothes, json!({ "translations": { "en": { "name": "Clothes" } } })).await.unwrap();
    s.goods("Біла", clothes, "1").await;
    let label = json!({ "en": "Apparel" });
    let items = json!([
        { "target": { "kind": "category", "id": clothes }, "label": label },
        { "target": { "kind": "categories" }, "label": label },
        { "target": { "kind": "url", "url": "/x" }, "label": label },
    ]);
    s.menu("header", items).await.unwrap();
    assert_eq!(lines(&s.header("uk").await), "Одяг, categories(Одяг), Apparel", "only an address has no name of its own");
    assert_eq!(lines(&s.header("en").await), "Apparel, Apparel(Clothes), Apparel");
    let mut fresh = products(json!({ "kind": "newest" }), 3);
    fresh["content"]["title"] = json!({ "en": "Fresh" });
    s.put(s.home(), json!({ "main": [fresh] })).await;
    let title = async |locale| match &s.blocks_for(locale, s.home(), None).await["main"][0].content {
        BlockShown::Products { title, .. } => title.text.clone(),
        _ => panic!("products"),
    };
    assert_eq!((title("uk").await.as_str(), title("en").await.as_str()), ("", "Fresh"), "the theme has a word for it");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mistake_is_named_by_its_place() {
    let s = Shop::new().await;
    let good = s.picture().await;
    let slides = |ids: &[Uuid]| {
        let slides: Vec<_> = ids.iter().map(|id| json!({ "media_id": id })).collect();
        block(json!({ "kind": "slides", "slides": slides }))
    };
    let e = field(s.draft(s.home(), json!({ "main": [text("<p>x</p>"), slides(&[good, Uuid::now_v7()])] })).await);
    assert_eq!((e.0, e.1.as_str()), ("bad_picture", "slots.main.1.slides.1.media_id"));
    let mut long = products(json!({ "kind": "newest" }), 3);
    long["content"]["title"] = json!({ "uk": "x".repeat(201) });
    assert_eq!(field(s.draft(s.home(), json!({ "main": [long] })).await).1, "slots.main.0.title.uk");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forgotten_menu_does_not_begin_its_numbers_anew() {
    let s = Shop::new().await;
    let save = async |items: Value, version| {
        let c = SaveMenu { store: s.store, slot: "header".into(), items: from(items), version: Some(version) };
        s.t.app.execute(&s.owner, &c).await
    };
    let version = async || s.t.app.query(&s.owner, &ListMenus { store: s.store }).await.unwrap().first().map_or(0, |m| m.version);
    save(json!([{ "target": { "kind": "home" } }]), 0).await.unwrap();
    let seen = version().await;
    save(json!(null), seen).await.unwrap();
    save(json!([]), 0).await.unwrap();
    assert_ne!(version().await, seen);
    assert_eq!(code(save(json!([{ "target": { "kind": "home" } }]), seen).await), "stale", "that was another menu");
}

#[tokio::test(flavor = "multi_thread")]
async fn blocks_of_one_page_begin_with_the_common_ones() {
    let s = Shop::new().await;
    let id = s.category("А", None).await;
    let all = Whereabouts { store: s.store, kind: PageKind::Category, entity: None };
    let only = Whereabouts { entity: Some(id), ..all };
    assert!(!s.layout(only).await.common);
    s.put(all, json!({ "top": [text("<p>усі</p>")] })).await;
    let l = s.layout(only).await;
    assert!(l.common && l.standard["top"].len() == 1 && l.published.is_none());
    // Without its category a draft can still be thrown away.
    s.draft(only, json!({ "top": [text("<p>x</p>")] })).await.unwrap();
    for sql in [
        "delete from url_canonical where entity_id = $1",
        "delete from url_path where entity_id = $1",
        "delete from category where id = $1",
    ] {
        sqlx::query(sql).bind(id).execute(&s.t.db.pool).await.unwrap();
    }
    s.t.app.execute(&s.owner, &SaveDraft { at: only, slots: None, version: None }).await.unwrap();
    assert!(s.layout(only).await.draft.is_none());
}
