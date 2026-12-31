//! How the admin UI feels in a shop with a hundred thousand products.
//!
//! dev/d bash -c 'psql … -f dev/big-catalog.sql'     makes the shop
//! dev/d env BENCH_DB=bench cargo run --release -p rc-app --features testing --example big_catalog
#![allow(clippy::unwrap_used)]

use rc_app::catalog::category::{ListCategories, MoveCategory};
use rc_app::catalog::product::*;
use rc_app::catalog::transfer::{self, Export, GetImport, ImportPortion, StartImport};
use rc_app::{App, Who};
use rc_infra::{Files, Keyring};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Bench {
    app: App,
    who: Who,
    slow: Vec<String>,
}
impl Bench {
    /// Runs the work many times and compares the 95th percentile with what a person does not notice.
    async fn time(&mut self, name: &str, limit_ms: u128, mut work: impl AsyncFnMut(&App, &Who, usize)) {
        work(&self.app, &self.who, 0).await;
        let (began, mut all) = (Instant::now(), Vec::new());
        while all.len() < 5 || (all.len() < 60 && began.elapsed() < Duration::from_secs(3)) {
            let one = Instant::now();
            work(&self.app, &self.who, all.len() + 1).await;
            all.push(one.elapsed());
        }
        all.sort_unstable();
        let (middle, p95) = (all[all.len() / 2], all[all.len() * 95 / 100]);
        let ok = p95.as_millis() <= limit_ms;
        println!("{} {name:44} {middle:>9.1?}  p95 {p95:>9.1?}  limit {limit_ms} ms", if ok { "ok  " } else { "SLOW" });
        if !ok {
            self.slow.push(name.into());
        }
    }
}
async fn list(app: &App, who: &Who, filter: Value, sort: Sort, cursor: Option<String>) -> ProductPage {
    app.query(who, &ListProducts { filter: serde_json::from_value(filter).unwrap(), sort, cursor, limit: 50 }).await.unwrap()
}

#[tokio::main]
async fn main() {
    let name = std::env::var("BENCH_DB").expect("BENCH_DB");
    let db = rc_db::connect(rc_db::testing::server().database(&name), 10).await.unwrap();
    let files = Files::local(&std::env::temp_dir().join("bench")).unwrap();
    let app = App::new(db.clone(), Arc::new(rc_kernel::SystemClock), Keyring::generate(), files);
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from product order by id").fetch_all(&db).await.unwrap();
    let categories = app.query(&Who::system(), &ListCategories).await.unwrap();
    let root = categories[0].id;
    let leaf = categories.last().unwrap().id;
    println!("{} products, {} categories", ids.len(), categories.len());
    let mut b = Bench { app, who: Who::system(), slow: vec![] };
    let pick = |n: usize| ids[n * 7919 % ids.len()];

    b.time("first page, newest", 80, async |a, w, _| assert_eq!(list(a, w, json!({}), Sort::Newest, None).await.items.len(), 50)).await;
    b.time("first page, by name", 80, async |a, w, _| _ = list(a, w, json!({}), Sort::Name, None).await).await;
    b.time("first page, recently changed", 80, async |a, w, _| _ = list(a, w, json!({}), Sort::Updated, None).await).await;
    let mut deep = None;
    for _ in 0..40 {
        deep = list(&b.app, &b.who, json!({}), Sort::Name, deep).await.next;
    }
    b.time("page 40, by name", 80, async |a, w, _| _ = list(a, w, json!({}), Sort::Name, deep.clone()).await).await;
    for (what, limit, filter) in [
        ("big category with everything inside", 80, json!({ "category": root })),
        ("small category", 80, json!({ "category": leaf })),
        ("without a category: nothing", 120, json!({ "uncategorized": true })),
        ("SKU", 80, json!({ "q": "SKU-77777" })),
        ("barcode", 80, json!({ "q": "4820000777770" })),
        ("two words, a few found", 80, json!({ "q": "лампа 9999" })),
        ("one common word, thousands found", 120, json!({ "q": "футболка" })),
        ("nothing found", 80, json!({ "q": "щосьтакечогонемає" })),
        ("two letters", 200, json!({ "q": "ла" })),
        ("everything together", 120, json!({ "q": "чорна", "category": root, "status": "active" })),
    ] {
        for sort in [Sort::Newest, Sort::Name] {
            b.time(&format!("{what}, {sort:?}"), limit, async |a, w, _| _ = list(a, w, filter.clone(), sort, None).await).await;
        }
    }
    b.time("tree of categories with counters", 100, async |a, w, _| _ = a.query(w, &ListCategories).await.unwrap()).await;
    b.time("ids of all products", 500, async |a, w, _| _ = a.query(w, &ProductIds { filter: ProductFilter::default() }).await.unwrap())
        .await;
    b.time("open a product", 40, async |a, w, n| _ = a.query(w, &GetProduct { id: pick(n) }).await.unwrap()).await;
    b.time("save a product", 60, async |a, w, n| {
        let changes = serde_json::from_value(json!({ "min_qty": (n % 50 + 2).to_string() })).unwrap();
        a.execute(w, &UpdateProduct { id: pick(n), version: None, changes }).await.unwrap();
    })
    .await;
    b.time("create a product", 60, async |a, w, n| {
        let changes = serde_json::from_value(json!({ "translations": { "uk": { "name": format!("Новий {n}") } } })).unwrap();
        a.execute(w, &CreateProduct { changes }).await.unwrap();
    })
    .await;
    b.time("prices of 500 products", 3000, async |a, w, n| {
        let some = ids[n * 500 % 90_000..][..500].to_vec();
        let action = json!({ "do": "change_prices", "currency": "UAH", "percent": "3", "round_to": "0.01" });
        let r = a.execute(w, &BulkEdit { ids: some, action: serde_json::from_value(action).unwrap() }).await.unwrap();
        assert!(r.failed.is_empty());
    })
    .await;
    b.time("move a branch of categories", 60, async |a, w, n| {
        let parent_id = Some(categories[n % 2 + 1].id);
        a.execute(w, &MoveCategory { id: categories[10].id, parent_id, before: None }).await.unwrap();
    })
    .await;

    // Files: speed matters here, not a delay. The previous run may have been stopped half-way.
    sqlx::query("update import_run set state = 'cancelled' where state = 'running'").execute(&db).await.unwrap();
    let began = Instant::now();
    let mut export = Export::new(&b.app, &b.who, ProductFilter::default(), false, true).await.unwrap();
    let mut bytes = 0;
    while let Some(p) = export.next().await.unwrap() {
        bytes += p.len();
    }
    println!("     export of everything: {:.1?}, {} MB", began.elapsed(), bytes >> 20);
    let mut file = String::from("sku,price\n");
    let salt = rc_app::Time::now().unix() % 1000;
    for n in 1..=5000 {
        file += &format!("SKU-{}{},{}\n", n * 7, if n * 7 % 3 == 0 { "-0" } else { "" }, n + salt);
    }
    let began = Instant::now();
    let id = transfer::upload(&b.app, &b.who, "prices.csv", file.into()).await.unwrap();
    let checked = began.elapsed();
    b.app.execute(&b.who, &StartImport { id }).await.unwrap();
    let began = Instant::now();
    while b.app.query(&b.who, &GetImport { id }).await.unwrap().state == "running" {
        b.app.execute(&b.who, &ImportPortion { run: id }).await.unwrap();
    }
    let v = b.app.query(&b.who, &GetImport { id }).await.unwrap();
    println!(
        "     5000 prices from a file: checked in {checked:.1?}, applied in {:.1?}, {} updated, {} failed",
        began.elapsed(),
        v.updated,
        v.failed
    );
    let left = sqlx::query("delete from job where kind = 'catalog.import'").execute(&db).await.unwrap().rows_affected();
    assert!(left <= 1);
    assert!(b.slow.is_empty(), "too slow: {:?}", b.slow);
}
