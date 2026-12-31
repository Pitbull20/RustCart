//! How fast the storefront is in a shop with a hundred thousand products: whole pages, from the request to the last
//! byte of HTML, without a cache. The shop is made as for `big_catalog` of `rc-app`.
//!
//! dev/d env BENCH_DB=bench cargo run --profile measure -p rc-web --example big_storefront
#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use rc_app::catalog::ready;
use rc_app::testing::Stopwatch;
use rc_app::{App, Who};
use rc_infra::{Files, Keyring};
use rc_modules::testing::over;
use rc_web::{Options, Web};
use std::sync::Arc;
use std::time::Instant;
use tower::ServiceExt;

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
    sqlx::query("vacuum analyze").execute(&db).await.unwrap();

    let config = Arc::new(Options { public_url: "https://shop.example/".parse().unwrap(), trusted_proxies: vec![], version: "0" });
    let theme = rc_theme::Theme::load().unwrap();
    let router = rc_web::router(Web { app: app.clone(), modules: over(app.clone(), options.clone()).await, config, theme });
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
    for (what, query) in
        [("own order", ""), ("newest", "?sort=new"), ("cheapest", "?sort=price"), ("dearest", "?sort=-price"), ("by name", "?sort=name")]
    {
        b.time(&format!("big category, {what}"), 80, async |n| _ = get(&format!("/{}{query}", roots[n % roots.len()])).await).await;
    }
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
