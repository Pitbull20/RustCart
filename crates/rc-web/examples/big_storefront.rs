//! How fast the storefront is in a shop with a hundred thousand products: whole pages, from the request to the last
//! byte of HTML, without a cache. The shop is made as for `big_catalog` of `rc-app`.
//!
//! dev/d env BENCH_DB=bench RUSTCART_WASM=/t/wasm cargo run --profile measure -p rc-web --example big_storefront
#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use rc_app::cart::{AddToCart, Place};
use rc_app::catalog::ready;
use rc_app::content::layout::{PageKind, PublishLayout, SaveDraft, Whereabouts};
use rc_app::content::menu::SaveMenu;
use rc_app::order::payment::{TRIAL, Till, TrialAnswer};
use rc_app::order::{ListOrders, OrderFilter, PlaceOrder};
use rc_app::promotion::SavePromotion;
use rc_app::selling::SaveSelling;
use rc_app::storefront::{self, Checkout, Form, SaveForm, Visit, encode};
use rc_app::testing::Stopwatch;
use rc_app::{App, Who};
use rc_infra::{Files, Keyring};
use rc_modules::Modules;
use rc_modules::testing::{FAQ, over, package, trust};
use rc_web::{Options, Web};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;
use uuid::Uuid;

/// In megabytes.
fn resident() -> i64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap().trim_end_matches("kB").trim().parse::<i64>().unwrap() / 1024
}

/// As if nobody had touched the look yet.
async fn forget_look(db: &sqlx::PgPool) {
    let all =
        "delete from menu; update page_layout set live = null; delete from page_layout; update store set look_version = look_version + 1";
    sqlx::raw_sql(all).execute(db).await.unwrap();
}
/// The first page of a diligent owner: a menu of sixty lines and ten blocks, each with as much as it can hold.
async fn arrange(app: &App, roots: &[String], leaves: &[String], db: &sqlx::PgPool) {
    let store: Uuid = sqlx::query_scalar("select id from store order by id limit 1").fetch_one(db).await.unwrap();
    let ids = async |paths: &[String]| -> Vec<Uuid> {
        let sql = "select distinct entity_id from url_canonical where store_id = $1 and path = any($2)";
        sqlx::query_scalar(sql).bind(store).bind(paths).fetch_all(db).await.unwrap()
    };
    let (roots, leaves) = (ids(roots).await, ids(&leaves[..leaves.len().min(50)]).await);
    let chosen: Vec<Uuid> =
        sqlx::query_scalar("select id from product where status = 'active' order by md5(id::text) limit 24").fetch_all(db).await.unwrap();
    let inside: Vec<_> = leaves.iter().map(|id| json!({ "target": { "kind": "category", "id": id } })).collect();
    let mut menu: Vec<_> = roots.iter().take(10).map(|id| json!({ "target": { "kind": "category", "id": id } })).collect();
    menu.push(json!({ "target": { "kind": "categories" } }));
    menu.push(json!({ "label": { "uk": "Ще" }, "target": { "kind": "heading" }, "children": inside }));
    let menu = SaveMenu { store, slot: "header".into(), items: serde_json::from_value(menu.into()).unwrap(), version: None };
    app.execute(&Who::system(), &menu).await.unwrap();
    let products = |source: Value| json!({ "kind": "products", "limit": 24, "source": source });
    let mut blocks = vec![
        json!({ "kind": "categories" }),
        json!({ "kind": "text", "html": { "uk": "<p>Вітаємо</p>" } }),
        products(json!({ "kind": "newest" })),
        products(json!({ "kind": "discounted" })),
        products(json!({ "kind": "chosen", "ids": chosen })),
    ];
    blocks.extend(roots.iter().take(5).map(|id| products(json!({ "kind": "category", "id": id }))));
    let blocks: Vec<_> = blocks.into_iter().map(|c| json!({ "id": Uuid::now_v7(), "content": c })).collect();
    let at = Whereabouts { store, kind: PageKind::Home, entity: None };
    let slots = serde_json::from_value(json!({ "main": blocks })).unwrap();
    app.execute(&Who::system(), &SaveDraft { at, slots: Some(slots), version: None }).await.unwrap();
    app.execute(&Who::system(), &PublishLayout { at, version: None }).await.unwrap();
}

/// Fifty different things, and twenty discounts of all kinds.
async fn full_cart(app: &App, db: &sqlx::PgPool) -> String {
    sqlx::query("delete from promotion").execute(db).await.unwrap();
    sqlx::query("delete from cart").execute(db).await.unwrap();
    let categories: Vec<Uuid> = sqlx::query_scalar("select id from category order by id limit 20").fetch_all(db).await.unwrap();
    for (n, category) in categories.into_iter().enumerate() {
        let effect = [json!({ "kind": "percent", "percent": "5" }), json!({ "kind": "free", "take": 3, "free": 1 })][n % 2].clone();
        let goods = if n % 4 == 0 { json!({}) } else { json!({ "categories": [category] }) };
        let input =
            json!({ "name": "x", "label": { "uk": "Знижка" }, "status": "active", "effect": effect, "conditions": { "goods": goods } });
        app.execute(&Who::system(), &SavePromotion { id: None, version: None, input: serde_json::from_value(input).unwrap() })
            .await
            .unwrap();
    }
    let (store, locale, currency): (Uuid, String, String) =
        sqlx::query_as("select id, default_locale::text, default_currency::text from store order by id limit 1")
            .fetch_one(db)
            .await
            .unwrap();
    let place = Place { store, locale, currency };
    let variants = "select v.id from variant v join product p on p.id = v.product_id and p.status = 'active' join price r on r.variant_id = v.id
                    join price_list l on l.id = r.price_list_id and l.currency::text = $1 where v.status = 'active' order by md5(v.id::text) limit 50";
    let variants: Vec<Uuid> = sqlx::query_scalar(variants).bind(&place.currency).fetch_all(db).await.unwrap();
    let mut token = None;
    for variant in variants {
        let add = AddToCart { place: place.clone(), token: token.clone(), variant, qty: 2.into() };
        token = app.execute(&Who::system(), &add).await.unwrap().token.or(token);
    }
    token.unwrap()
}

/// Ten ways of delivery, each with fifty areas, three ways to pay and ten charges.
async fn sell(app: &App, db: &sqlx::PgPool) -> Uuid {
    let (store, class): (Uuid, Uuid) =
        sqlx::query_as("select s.id, c.id from store s, tax_class c order by s.id, c.id limit 1").fetch_one(db).await.unwrap();
    let currency: String =
        sqlx::query_scalar("select default_currency::text from store where id = $1").bind(store).fetch_one(db).await.unwrap();
    let amounts = |a: usize| json!({ &currency: a.to_string() });
    let area = |n: usize| {
        let steps: Vec<_> = (0..10).map(|k| json!({ "from": k.to_string(), "amounts": amounts(50 + k), "per_unit": amounts(k) })).collect();
        let codes: Vec<_> = (0..20).map(|k| format!("{:02}{k:03}*", n)).collect();
        if n == 0 { json!({ "steps": steps }) } else { json!({ "countries": ["UA"], "postcodes": codes, "steps": steps }) }
    };
    let id = |n: usize| Uuid::from_u128(n as u128 + 1);
    let label = json!({ "uk": "Пошта" });
    let shippings: Vec<_> = (0..10)
        .map(|n| {
            let tariff = json!({ "by": "weight", "areas": (0..50).map(area).collect::<Vec<_>>() });
            json!({ "id": id(n), "kind": "address", "label": label, "tax_class": class, "tariff": tariff, "enabled": true })
        })
        .collect();
    let mut payments: Vec<_> = (100..102).map(|n| json!({ "id": id(n), "kind": "cod", "label": label, "enabled": true })).collect();
    payments.push(json!({ "id": CARD, "kind": "module", "provider": TRIAL, "method": "card", "label": label, "enabled": true }));
    let extras: Vec<_> = (200..210)
        .map(|n| json!({ "id": id(n), "label": label, "tax_class": class, "rule": { "kind": "handling", "amounts": amounts(1) }, "enabled": true }))
        .collect();
    let all = json!({ "ask_phone": "optional", "terms_page": null, "order_prefix": "", "tax_abroad": "home", "price_abroad": "price",
                      "shippings": shippings, "payments": payments, "extras": extras });
    let save = SaveSelling { store, version: None, input: serde_json::from_value(all).unwrap() };
    app.execute(&Who::system(), &save).await.unwrap();
    store
}
const NOTHING_SOLD: &str = "delete from stock_reservation; delete from promotion_redemption; delete from cart; delete from sales_order";
const CARD: Uuid = Uuid::from_u128(1000);
fn buyer() -> Form {
    Form {
        name: "Олена".into(),
        email: "olena@example.com".into(),
        country: "UA".into(),
        city: "Київ".into(),
        line1: "Садова, 1".into(),
        postcode: "49019".into(),
        ..Default::default()
    }
}
/// Making an order of ten things, and finding one of two hundred thousand.
async fn orders(app: &App, db: &sqlx::PgPool, till: &Till, b: &mut Stopwatch) {
    sell(app, db).await;
    // Another run may have been stopped halfway.
    sqlx::raw_sql(NOTHING_SOLD).execute(db).await.unwrap();
    let (store, locale, currency): (Uuid, String, String) =
        sqlx::query_as("select id, default_locale::text, default_currency::text from store order by id limit 1")
            .fetch_one(db)
            .await
            .unwrap();
    // `import`: nobody adds them up.
    sqlx::query(
        "insert into sales_order (id, number, store_id, source, email, locale, currency, state, payment_status, fulfillment_status, address, prices_include_tax,
            net_minor, tax_minor, total_minor, search_text, placed_at)
         select gen_random_uuid(), 'X' || n, $1, 'import', 'c' || n % 50000 || '@example.com', $2, $3, case when n % 100 = 0 then 'open' when n % 5000 = 1 then 'cancelled' else 'completed' end,
            case when n % 200 = 0 then 'unpaid' else 'paid' end, case when n % 100 = 0 then 'unfulfilled' else 'fulfilled' end, '{\"name\": \"x\"}', true,
            100, 0, 100, 'x' || n || ' олена коваль c' || n % 50000 || '@example.com 38067' || n, now() - n * interval '1 minute' from generate_series(1, 200000) n",
    )
    .bind(store)
    .bind(&locale)
    .bind(&currency)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("analyze sales_order").execute(db).await.unwrap();
    for (name, q, only) in [
        ("the last of 200 000 orders", "", OrderFilter::All),
        ("orders to be sent", "", OrderFilter::ToShip),
        ("orders whose money is to be decided about", "", OrderFilter::MoneyLeft),
        ("an order by a phone", "067199999", OrderFilter::All),
        ("orders by a name that everybody has", "коваль", OrderFilter::All),
    ] {
        let list = ListOrders { q: q.into(), only, store: None, page: 1, limit: 50 };
        b.time(name, 300, async |_| assert!(app.query(&Who::system(), &list).await.unwrap().total > 0)).await;
    }
    let place = Place { store, locale: locale.clone(), currency: currency.clone() };
    let variants = "select v.id from variant v join product p on p.id = v.product_id and p.status = 'active' join price r on r.variant_id = v.id
                    join price_list l on l.id = r.price_list_id and l.currency::text = $1 where v.status = 'active' order by md5(v.id::text) limit 10";
    let variants: Vec<Uuid> = sqlx::query_scalar(variants).bind(&currency).fetch_all(db).await.unwrap();
    let mut ready = Vec::new();
    for _ in 0..418 {
        let mut token = None;
        for variant in &variants {
            let add = AddToCart { place: place.clone(), token: token.clone(), variant: *variant, qty: 1.into() };
            token = app.execute(&Who::system(), &add).await.unwrap().token.or(token);
        }
        let token = token.unwrap();
        app.execute(&Who::system(), &SaveForm { store, token: token.clone(), form: buyer() }).await.unwrap();
        ready.push(token);
    }
    let front = storefront::find(app, "shop.example", true).await.unwrap().unwrap();
    let v = Visit::new(app, front, &locale, Some(&currency)).unwrap();
    let Checkout::Page(page) = storefront::checkout(app, &v, Some(&ready[0]), true, &Default::default()).await.unwrap() else {
        panic!("no checkout")
    };
    assert!(page.problems.is_empty(), "{:?}", page.problems);
    let offers = till.offers(&v).await.unwrap();
    let order = async |n: usize, payment: Option<Uuid>, seen: &str| {
        // The address of mail is another one every time: nobody orders so much at once.
        let form = Form { email: format!("o{n}@example.com"), payment, ..buyer() };
        let order = PlaceOrder { v: v.clone(), token: ready[n].clone(), form, seen: seen.into(), offers: offers.clone() };
        app.execute(&Who::system(), &order).await.unwrap().order
    };
    let make = async |n: usize| {
        order(n, None, &page.seen).await;
    };
    b.time("making an order of ten things", 150, &make).await;
    // Of the same ten things, so they wait for each other: the worst that a sale can be.
    let began = Instant::now();
    futures::future::join_all((301..401).map(&make)).await;
    println!("     a hundred orders of the same things at once in {:.1?}", began.elapsed());
    // The bank is not counted: it is somebody else's, and here there is none.
    app.execute(&Who::system(), &SaveForm { store, token: ready[401].clone(), form: Form { payment: Some(CARD), ..buyer() } })
        .await
        .unwrap();
    let Checkout::Page(by_card) = storefront::checkout(app, &v, Some(&ready[401]), true, &offers).await.unwrap() else {
        panic!("no checkout")
    };
    let mut cards = Vec::new();
    for n in 401..418 {
        cards.push(order(n, Some(CARD), &by_card.seen).await);
    }
    // A bank that refuses lets them try again, so a few orders are enough for many payments.
    b.time("going to pay, and the news from the bank", 100, async |n| {
        let id = cards[n / 18];
        till.begin(&Who::system(), id, "https://shop.example/back").await.unwrap();
        till.trial(id, TrialAnswer::Decline).await.unwrap();
    })
    .await;
    sqlx::raw_sql(NOTHING_SOLD).execute(db).await.unwrap();
}

/// The first page has one block, and it is made by a module.
async fn block_of_module(app: &App, modules: &Modules, db: &sqlx::PgPool) {
    let p = package(FAQ, |_| {});
    if modules.get("acme.faq").is_none() {
        modules.install(&Who::system(), p.clone(), trust(&p)).await.unwrap();
    }
    let store: Uuid = sqlx::query_scalar("select id from store order by id limit 1").fetch_one(db).await.unwrap();
    let items: Vec<_> = (0..20).map(|n| json!({ "question": format!("Питання {n}?"), "answer": "Так.\nЗвісно." })).collect();
    let block = json!({ "kind": "module", "module": "acme.faq", "block": "faq", "settings": { "items": items } });
    let slots = json!({ "main": [{ "id": Uuid::now_v7(), "content": block }] });
    let at = Whereabouts { store, kind: PageKind::Home, entity: None };
    app.execute(&Who::system(), &SaveDraft { at, slots: Some(serde_json::from_value(slots).unwrap()), version: None }).await.unwrap();
    app.execute(&Who::system(), &PublishLayout { at, version: None }).await.unwrap();
}

#[tokio::main]
async fn main() {
    let name = std::env::var("BENCH_DB").expect("BENCH_DB");
    let options = rc_db::testing::server().database(&name);
    rc_db::migrate(&options).await.unwrap();
    let db = rc_db::connect(options.clone(), 10).await.unwrap();
    let files = Files::local(&std::env::temp_dir().join("bench")).unwrap();
    let app = App::new(db.clone(), Arc::new(rc_kernel::SystemClock), Keyring::generate(), files);

    // What happens at every start of the program, and takes long only if an older version has worked with the shop.
    let began = Instant::now();
    let mended = ready::mend(&app, &Who::system()).await.unwrap();
    println!("     {mended} things brought in line in {:.1?}", began.elapsed());
    sqlx::query("update store set status = 'live'").execute(&db).await.unwrap();
    forget_look(&db).await;
    // The worst case: everything can be filtered by.
    sqlx::query("update attribute set filterable = true").execute(&db).await.unwrap();
    sqlx::query("vacuum analyze").execute(&db).await.unwrap();
    let (began, before) = (Instant::now(), resident());
    rc_app::storefront::warm(&app).await.unwrap();
    println!("     what is on sale has been read in {:.1?} and takes {} MB", began.elapsed(), resident() - before);

    if std::env::var("BENCH_ONLY").is_ok_and(|what| what == "orders") {
        let modules = Arc::new(over(app.clone(), options.clone()).await);
        let till = Till::new(app.clone(), modules, &"https://shop.example/".parse().unwrap());
        return orders(&app, &db, &till, &mut Stopwatch::default()).await;
    }
    let config = Arc::new(Options { public_url: "https://shop.example/".parse().unwrap(), trusted_proxies: vec![], version: "0" });
    let themes = rc_theme::Themes::new(None).unwrap();
    let modules = over(app.clone(), options.clone()).await;
    let till = Till::new(app.clone(), Arc::new(modules.clone()), &config.public_url);
    let router = rc_web::router(Web {
        app: app.clone(),
        modules: modules.clone(),
        config,
        themes,
        wardrobe: Default::default(),
        till: till.clone(),
    });
    let get = async |path: &str| {
        let r = Request::builder().uri(path).header(header::HOST, "shop.example").body(Body::empty()).unwrap();
        let r = router.clone().oneshot(r).await.unwrap();
        let status = r.status();
        let body = r.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(status, 200, "{path}: {}", String::from_utf8_lossy(&body[..body.len().min(300)]));
        body
    };
    let paths =
        "select c.path from url_canonical c join {} x on x.id = c.entity_id join store s on s.id = c.store_id and s.default_locale = c.locale
                 where c.store_id = (select id from store order by id limit 1)";
    let list = async |table: &str, rest: &str| -> Vec<String> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(paths.replace("{}", table) + rest)).fetch_all(&db).await.unwrap()
    };
    let roots = list("category", " and x.parent_id is null order by x.position").await;
    let leaves = list("category", " and cardinality(x.path) = 3 order by x.position").await;
    let simple = list("product", " and x.status = 'active' and not exists (select from product_option o where o.product_id = x.id) order by md5(x.id::text) limit 200").await;
    let many = list(
        "product",
        " and x.status = 'active' and exists (select from product_option o where o.product_id = x.id) order by md5(x.id::text) limit 200",
    )
    .await;
    println!("{} root categories, {} leaves", roots.len(), leaves.len());

    let mut b = Stopwatch::default();
    b.time("first page", 80, async |_| _ = get("/").await).await;
    arrange(&app, &roots, &leaves, &db).await;
    b.time("first page, a long menu and all kinds of blocks", 80, async |_| _ = get("/").await).await;
    for (what, query) in
        [("own order", ""), ("newest", "?sort=new"), ("cheapest", "?sort=price"), ("dearest", "?sort=-price"), ("by name", "?sort=name")]
    {
        b.time(&format!("big category, {what}"), 80, async |n| _ = get(&format!("/{}{query}", roots[n % roots.len()])).await).await;
    }
    let filters = String::from_utf8(get(&format!("/{}", roots[0])).await.to_vec()).unwrap();
    let mut all = String::from("?price.from=10");
    for (key, values) in ["brand", "o.color", "o.size", "a.material"].map(|k| {
        let mark = format!("type=\"checkbox\" name=\"{k}\" value=\"");
        (k, filters.split(&mark).skip(1).take(2).map(|p| encode(p.split('"').next().unwrap())).collect::<Vec<_>>())
    }) {
        assert!(!values.is_empty(), "there is nothing to filter by in {key}");
        let query: Vec<String> = values.iter().map(|v| format!("{key}={v}")).collect();
        all += &format!("&{}", query.join("&"));
        b.time(&format!("big category, filter {key}"), 80, async |n| {
            _ = get(&format!("/{}?{}", roots[n % roots.len()], query.join("&"))).await
        })
        .await;
    }
    b.time("big category, all filters", 80, async |n| _ = get(&format!("/{}{all}", roots[n % roots.len()])).await).await;
    for (what, prefix, q) in [
        ("a common word", "", "футболка"),
        ("two words", "", "чорна футболка"),
        ("a beginning", "", "навуш"),
        ("a mistake", "", "футблка"),
        ("a model", "", "лампа 9999"),
        ("SKU", "", "SKU-77777"),
        ("nothing", "", "щосьтакечогонемає"),
        ("words that are never together", "", "чайник рюкзак"),
        ("wrong layout", "", "aen,jkrf"),
        ("in English", "/en", "shirt"),
        ("in another language", "/en", "футболка"),
    ] {
        b.time(&format!("search, {what}"), 80, async |_| _ = get(&format!("{prefix}/search?q={}", encode(q))).await).await;
    }
    // A fifth of the shop has these words. It says almost nothing, and still has to be answered.
    b.time("search, words that everything has", 150, async |_| _ = get(&format!("/search?q={}", encode("категорія 7"))).await).await;
    b.time("suggestions", 50, async |n| _ = get(&format!("/search/suggest?q={}", encode(["фу", "футб", "футболка"][n % 3]))).await).await;
    // The most expensive thing that can be asked for, by forty people at once. Others must not notice.
    let nasty = format!("/search/suggest?q={}", encode("пок кам мат нав лам сум тор рюк"));
    b.time("suggestions, the most expensive ones", 1000, async |_| _ = get(&nasty).await).await;
    let crowd: Vec<_> = (0..40)
        .map(|_| {
            let (router, nasty) = (router.clone(), nasty.clone());
            tokio::spawn(async move {
                loop {
                    let r = Request::builder().uri(&nasty).header(header::HOST, "shop.example").body(Body::empty()).unwrap();
                    let _ = router.clone().oneshot(r).await;
                }
            })
        })
        .collect();
    b.time("first page with all kinds of blocks beside them", 150, async |_| _ = get("/").await).await;
    forget_look(&db).await;
    b.time("first page beside them", 80, async |_| _ = get("/").await).await;
    b.time("big category beside them", 150, async |n| _ = get(&format!("/{}", roots[n % roots.len()])).await).await;
    crowd.iter().for_each(|c| c.abort());
    // Somebody is saving products all the time.
    let touch = "insert into product_change select id, pg_current_xact_id() from product order by md5(id::text) limit 50
                 on conflict (product_id) do update set changed = excluded.changed";
    let work = async |n: usize| {
        sqlx::query(touch).execute(&db).await.unwrap();
        get(&format!("/{}", roots[n % roots.len()])).await;
    };
    b.time("big category, 50 products have just changed", 160, work).await;
    let english: Vec<String> = roots.iter().map(|r| r.replace("katehoriia", "kategoriia").replace("-uk", "-en")).collect();
    b.time("big category, by name, another language", 80, async |n| _ = get(&format!("/en/{}?sort=name", english[n % roots.len()])).await)
        .await;
    // The worst case for prices: they are written with the tax and shown without it.
    let tax = "with z as (insert into zone values (gen_random_uuid(), 'UA') returning id), r as (insert into zone_rule (id, zone_id, country) select gen_random_uuid(), id, 'UA' from z),
                    t as (insert into tax_rate select gen_random_uuid(), id, 'bench', 20 from z returning id)
               insert into tax_rule select c.id, t.id from tax_class c, t";
    sqlx::query(tax).execute(&db).await.unwrap();
    sqlx::query("update store set country = 'UA', show_prices_with_tax = false").execute(&db).await.unwrap();
    b.time("big category, cheapest without tax", 80, async |n| _ = get(&format!("/{}?sort=price", roots[n % roots.len()])).await).await;
    sqlx::query("update store set country = null, show_prices_with_tax = true").execute(&db).await.unwrap();
    sqlx::query("delete from tax_rate where name = 'bench'").execute(&db).await.unwrap();
    b.time("big category, page 50", 80, async |n| _ = get(&format!("/{}?page=50", roots[n % roots.len()])).await).await;
    b.time("small category", 80, async |n| _ = get(&format!("/{}", leaves[n % leaves.len()])).await).await;
    b.time("product", 40, async |n| _ = get(&format!("/{}", simple[n % simple.len()])).await).await;
    b.time("product with six variants", 40, async |n| _ = get(&format!("/{}", many[n % many.len()])).await).await;
    // Every product leads to two dozen others.
    let related = "with those as (select entity_id as id, path from url_canonical where path = any($1)),
                        others as (select id, row_number() over (order by md5(id::text)) as n from product where status = 'active' limit 24)
                   insert into product_relation (product_id, kind, related_id, position)
                   select s.id, case when o.n <= 12 then 'related' else 'accessory' end, o.id, o.n from those s join others o on o.id <> s.id on conflict do nothing";
    sqlx::query(related).bind(&simple).execute(&db).await.unwrap();
    b.time("product that leads to 24 others", 50, async |n| _ = get(&format!("/{}", simple[n % simple.len()])).await).await;
    sqlx::query("delete from product_relation").execute(&db).await.unwrap();
    let brands = list("brand", " order by 1").await;
    b.time("brand", 80, async |n| _ = get(&format!("/{}", brands[n % brands.len()])).await).await;
    b.time("all brands", 80, async |_| _ = get("/brands").await).await;
    let four = "select string_agg('p=' || id, '&') from (select id from product where status = 'active' order by md5(id::text) limit 4) x";
    let four: String = sqlx::query_scalar(four).fetch_one(&db).await.unwrap();
    b.time("four products side by side", 50, async |_| _ = get(&format!("/compare?{four}")).await).await;
    let token = full_cart(&app, &db).await;
    let with_cart = async |path: &str| {
        let r = Request::builder().uri(path).header(header::HOST, "shop.example").header(header::COOKIE, format!("__Host-cart={token}"));
        let r = router.clone().oneshot(r.body(Body::empty()).unwrap()).await.unwrap();
        r.into_body().collect().await.unwrap().to_bytes()
    };
    assert_eq!(String::from_utf8_lossy(&with_cart("/cart").await).matches("name=\"qty\"").count(), 50, "the cart is not full");
    b.time("cart with 50 lines and 20 promotions", 80, async |_| _ = with_cart("/cart").await).await;
    // And somebody who is about to order.
    let store = sell(&app, &db).await;
    app.execute(&Who::system(), &SaveForm { store, token: token.clone(), form: buyer() }).await.unwrap();
    let html = String::from_utf8_lossy(&with_cart("/checkout").await).into_owned();
    assert!(html.contains("name=\"seen\"") && html.matches("type=\"radio\"").count() == 12, "{html}");
    b.time("checkout with 50 lines, 10 ways of delivery", 100, async |_| _ = with_cart("/checkout").await).await;
    orders(&app, &db, &till, &mut b).await;
    sqlx::query("delete from promotion").execute(&db).await.unwrap();
    block_of_module(&app, &modules, &db).await;
    get("/").await;
    assert!(String::from_utf8_lossy(&get("/").await).contains("Питання 19?"), "the module has said nothing");
    b.time("first page with a block of a module", 80, async |_| _ = get("/").await).await;
    forget_look(&db).await;
    b.time("sitemap", 300, async |_| _ = get("/sitemap.xml").await).await;
    let map = String::from_utf8(get("/sitemap.xml").await.to_vec()).unwrap();
    let parts: Vec<&str> = map.split("<loc>https://shop.example").skip(1).map(|p| p.split('<').next().unwrap()).collect();
    b.time(&format!("one of {} parts of it", parts.len()), 300, async |n| _ = get(parts[n % parts.len()]).await).await;
    println!(
        "     HTML of a category: {} KB, of a product: {} KB",
        get(&format!("/{}", roots[0])).await.len() >> 10,
        get(&format!("/{}", many[0])).await.len() >> 10
    );
    b.finish();
}
