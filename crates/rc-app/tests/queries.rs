//! How many times one page asks the database. In a file of its own: `tracing` remembers for the whole process that
//! nobody listens, and other tests would get in the way.

#![allow(clippy::unwrap_used)]

mod shop;

use rc_app::App;
use rc_app::storefront::{self, SortBy, Target, Visit};
use shop::Shop;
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
    let loud = s.t.db.options.clone().log_statements(log::LevelFilter::Debug);
    let pool = sqlx::postgres::PgPoolOptions::new().max_connections(1).connect_with(loud).await.unwrap();
    let files = rc_infra::Files::local(s.t.dir()).unwrap();
    let app = App::new(pool, s.t.clock.clone(), rc_infra::Keyring::generate(), files);
    let mut counted = Vec::new();
    // The first one is for warming up: a new connection asks about types of the database.
    for path in ["malo", "malo", "bahato", "tovar-23", ""] {
        count.store(0, Ordering::Relaxed);
        let front = storefront::find(&app, "shop.example", true).await.unwrap().unwrap();
        let v = Visit::new(&app, front, "uk", None).unwrap();
        match storefront::resolve(&app, v.front.id, path).await.unwrap() {
            Some(Target::Category(c)) => assert!(storefront::category(&app, &v, c, SortBy::Cheapest, 1).await.unwrap().is_some()),
            Some(Target::Product(p)) => assert!(p == last && storefront::product(&app, &v, p, None, false).await.unwrap().is_some()),
            None => _ = storefront::home(&app, &v).await.unwrap(),
        }
        counted.push(count.load(Ordering::Relaxed));
    }
    assert_eq!(counted[1], counted[2], "one product and twenty-four: {counted:?}");
    assert!(counted.iter().all(|n| (3..=12).contains(n)), "{counted:?}");
}
