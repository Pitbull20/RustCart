//! How many times one page asks the database. In a file of its own: `tracing` remembers for the whole process that
//! nobody listens, and other tests would get in the way.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::App;
use rc_app::cart::{AddToCart, Place, UseCode};
use rc_app::catalog::brand::{BrandChanges, SaveBrand};
use rc_app::content::layout::{PageKind, PublishLayout, SaveDraft, Whereabouts};
use rc_app::content::menu::SaveMenu;
use rc_app::content::page::CreatePage;
use rc_app::promotion::SavePromotion;
use rc_app::selling::SaveSelling;
use rc_app::storefront::{self, Checkout, Form, Found, Look, SaveForm, SortBy, Target, Visit, Wanted};
use serde_json::{Value, json};
use shop::{Shop, from};
use sqlx::ConnectOptions;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

/// Counts queries that go to the database.
struct Counter(Arc<AtomicUsize>);
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Counter {
    fn on_event(&self, e: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if e.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[tokio::test]
async fn the_number_of_queries_does_not_depend_on_the_number_of_products() {
    use tracing_subscriber::layer::SubscriberExt;
    let count = Arc::new(AtomicUsize::new(0));
    // Before the first query: sqlx remembers that nobody listens.
    let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(Counter(count.clone())));
    let s = Shop::new().await;
    s.tax("20").await;
    let (few, many) = (s.category("Мало", None).await, s.category("Багато", None).await);
    s.goods("Один", few, "1").await;
    let mut last = Uuid::nil();
    for n in 0..24 {
        last = s.goods(&format!("Товар {n}"), many, "1").await;
    }
    // The last one has everything that a page of a product may show.
    let changes = BrandChanges { name: Some("Хата".into()), ..Default::default() };
    let brand = s.t.app.execute(&s.owner, &SaveBrand { changes, ..Default::default() }).await.unwrap();
    let others: Vec<Uuid> =
        sqlx::query_scalar("select id from product where id <> $1 order by id limit 12").bind(last).fetch_all(&s.t.db.pool).await.unwrap();
    let relations = json!({ "related": others[..6], "accessory": others[6..] });
    s.update(last, json!({ "brand_id": brand, "relations": relations, "tags": { "uk": ["дім"] } })).await.unwrap();
    let loud = s.t.db.options.clone().log_statements(log::LevelFilter::Debug);
    let pool = sqlx::postgres::PgPoolOptions::new().max_connections(1).connect_with(loud).await.unwrap();
    let files = rc_infra::Files::local(s.t.dir()).unwrap();
    let app = App::new(pool, s.t.clock.clone(), rc_infra::Keyring::generate(), files);
    arrange(&s, few, last).await;
    let (small, large) = (cart(&s, 1).await, cart(&s, 20).await);
    let mut counted = Vec::new();
    // The first one is for warming up: a new connection asks about types of the database, and lists are read into memory.
    for path in ["malo", "malo", "bahato", "tovar-23", "dostavka", "search", "khata", "brands", "compare", ""] {
        count.store(0, Ordering::Relaxed);
        page(&app, path, last).await;
        counted.push((path, count.load(Ordering::Relaxed)));
    }
    for (path, token, lines) in [("small cart", &small, 1), ("large cart", &large, 20)] {
        count.store(0, Ordering::Relaxed);
        let front = storefront::find(&app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&app, front, "uk", None).unwrap();
        let p = storefront::cart(&app, &v, Some(token)).await.unwrap();
        assert_eq!((p.lines.len(), p.sums.discounts.len(), p.sums.taxes.len()), (lines, 2, 1));
        counted.push((path, count.load(Ordering::Relaxed)));
    }
    let carts = &counted[counted.len() - 2..];
    assert_eq!(carts[0].1, carts[1].1, "one line and twenty: {counted:?}");
    let token_of = |lines: i64| if lines == 1 { &small } else { &large };
    for (path, lines, country) in [("small checkout", 1, "UA"), ("large checkout", 20, "UA"), ("checkout abroad", 20, "PL")] {
        let form = Form { country: country.into(), ..Default::default() };
        s.t.app.execute(&s.t.anyone(), &SaveForm { store: s.store, token: token_of(lines).clone(), form }).await.unwrap();
        count.store(0, Ordering::Relaxed);
        let front = storefront::find(&app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&app, front, "uk", None).unwrap();
        let Checkout::Page(p) = storefront::checkout(&app, &v, Some(token_of(lines)), true, &Default::default()).await.unwrap() else {
            panic!("{path}")
        };
        assert_eq!((p.lines.len(), p.shippings.len(), p.payments.len(), p.terms.is_some()), (lines as usize, 1, 1, true));
        counted.push((path, count.load(Ordering::Relaxed)));
    }
    assert_eq!(counted[1].1, counted[2].1, "one product and twenty-four: {counted:?}");
    assert!(counted[1..].iter().all(|n| (3..=12).contains(&n.1)), "{counted:?}");
}

/// With a discount by itself and another one by a code.
async fn cart(s: &Shop, lines: i64) -> String {
    let place = Place { store: s.store, locale: "uk".into(), currency: "UAH".into() };
    let variants: Vec<Uuid> =
        sqlx::query_scalar("select id from variant order by id limit $1").bind(lines).fetch_all(&s.t.db.pool).await.unwrap();
    let mut token = None;
    for variant in variants {
        let add = AddToCart { place: place.clone(), token: token.clone(), variant, qty: 3.into() };
        token = s.t.app.execute(&s.t.anyone(), &add).await.unwrap().token.or(token);
    }
    let token = token.unwrap();
    if lines == 1 {
        for (requires_code, code) in [(false, None), (true, Some("CODE"))] {
            let input = json!({ "name": "x", "label": { "uk": "x" }, "status": "active", "requires_code": requires_code, "code": code,
                                "effect": { "kind": "percent", "percent": "50" } });
            s.t.app.execute(&s.owner, &SavePromotion { id: None, version: None, input: from(input) }).await.unwrap();
        }
    }
    s.t.app.execute(&s.t.anyone(), &UseCode { place, token: token.clone(), code: "CODE".into(), on: true }).await.unwrap();
    token
}
/// One way of delivery, one way to pay, a charge and conditions that everybody has to agree with.
async fn sell(s: &Shop, terms: Uuid) {
    let class: Uuid = sqlx::query_scalar("select id from tax_class limit 1").fetch_one(&s.t.db.pool).await.unwrap();
    let post = json!({ "areas": [{ "steps": [{ "from": "0", "amounts": { "UAH": "50" } }] }] });
    let input = json!({
        "ask_phone": "needed", "terms_page": terms, "order_prefix": "", "tax_abroad": "home", "price_abroad": "price",
        "shippings": [{ "id": Uuid::from_u128(1), "kind": "address", "label": { "uk": "x" }, "tax_class": class, "tariff": post, "enabled": true }],
        "payments": [{ "id": Uuid::from_u128(2), "kind": "cod", "label": { "uk": "x" }, "enabled": true }],
        "extras": [{ "id": Uuid::from_u128(3), "label": { "uk": "x" }, "tax_class": class, "rule": { "kind": "handling", "percent": "1" }, "enabled": true }],
    });
    s.t.app.execute(&s.owner, &SaveSelling { store: s.store, version: None, input: from(input) }).await.unwrap();
}
/// Every kind of pages gets a menu of the owner and every kind of blocks.
async fn arrange(s: &Shop, category: Uuid, product: Uuid) {
    let run = async |v: Value| s.t.app.execute(&s.owner, &CreatePage { changes: from(v) }).await.unwrap();
    let text = run(json!({ "status": "published", "translations": { "uk": { "title": "Доставка" } } })).await;
    sell(s, text).await;
    let items = json!([
        { "target": { "kind": "categories" } }, { "target": { "kind": "page", "id": text } }, { "target": { "kind": "product", "id": product } },
        { "target": { "kind": "heading" }, "label": { "uk": "Ще" }, "children": [{ "target": { "kind": "category", "id": category } }] },
    ]);
    s.t.app.execute(&s.owner, &SaveMenu { store: s.store, slot: "header".into(), items: from(items), version: None }).await.unwrap();
    let picture = s.picture().await;
    for kind in [PageKind::Home, PageKind::Category, PageKind::Product, PageKind::Page, PageKind::Search] {
        let products = |source: Value| json!({ "kind": "products", "limit": 24, "source": source });
        let all = [
            products(json!({ "kind": "newest" })),
            products(json!({ "kind": "category", "id": category })),
            products(json!({ "kind": "chosen", "ids": [product] })),
            json!({ "kind": "categories", "ids": [category] }),
            json!({ "kind": "slides", "slides": [{ "media_id": picture, "title": { "uk": "x" }, "link": { "kind": "page", "id": text } }] }),
            json!({ "kind": "text", "html": { "uk": "<p>x</p>" } }),
        ];
        let all = all.map(|content| json!({ "id": Uuid::now_v7(), "content": content }));
        let at = Whereabouts { store: s.store, kind, entity: None };
        let slots = from(json!({ kind.slots()[0]: all }));
        s.t.app.execute(&s.owner, &SaveDraft { at, slots: Some(slots), version: None }).await.unwrap();
        s.t.app.execute(&s.owner, &PublishLayout { at, version: None }).await.unwrap();
    }
}
/// Everything that is read for one page, the same way as the web does it.
async fn page(app: &App, path: &str, last: Uuid) {
    let front = storefront::find(app, "shop.example", true).await.unwrap().unwrap();
    let mut v = Visit::new(app, front, "uk", None).unwrap();
    let target =
        if path.is_empty() || path == storefront::SEARCH { None } else { storefront::resolve(app, v.front.id, path).await.unwrap() };
    match (path, target) {
        (_, Some(Target::Brand(id))) => {
            let look = Look { page: 1, ..Default::default() };
            return assert_eq!(storefront::brand(app, &v, id, &look).await.unwrap().unwrap().shelf.paging.total, 1);
        }
        (storefront::BRANDS, _) => return assert_eq!(storefront::brands(app, &v).await.unwrap().total, 1),
        (storefront::COMPARE, _) => return assert_eq!(storefront::compare(app, &v, &[last]).await.unwrap().products.len(), 1),
        _ => {}
    }
    let tree = match target {
        Some(Target::Category(id)) => {
            v.arrange(PageKind::Category, Some(id), None);
            let mut look = Look { sort: SortBy::Cheapest, page: 1, wanted: Wanted::default() };
            look.wanted.add("price.from", "1");
            look.wanted.add("brand", "nobody");
            let p = storefront::category(app, &v, id, &look).await.unwrap().unwrap();
            assert_ne!(p.shelf.paging.total, 0);
            p.tree
        }
        Some(Target::Product(id)) => {
            assert_eq!(id, last);
            v.arrange(PageKind::Product, Some(id), None);
            match storefront::product(app, &v, id, None, false).await.unwrap() {
                Some(Found::Page(p)) => {
                    assert_eq!((p.related.len(), p.accessories.len()), (6, 6));
                    p.tree
                }
                _ => panic!("it is on sale"),
            }
        }
        Some(Target::Page(id)) => {
            v.arrange(PageKind::Page, Some(id), None);
            storefront::text_page(app, &v, id, false).await.unwrap().unwrap().tree
        }
        None if path == storefront::SEARCH => {
            v.arrange(PageKind::Search, None, None);
            let look = Look { page: 1, ..Default::default() };
            let p = storefront::results(app, &v, "тавар", &look).await.unwrap().unwrap();
            assert_eq!(p.shelf.paging.total, 24, "with a mistake");
            p.tree
        }
        None => {
            v.arrange(PageKind::Home, None, None);
            storefront::menu(app, &v).await.unwrap()
        }
        Some(Target::Brand(_)) => unreachable!("see above"),
    };
    assert_eq!(tree.menus["header"].len(), 4);
    let blocks = storefront::blocks(app, &v, &tree).await.unwrap();
    assert_eq!(blocks.values().map(Vec::len).sum::<usize>(), 6, "{path}");
}
