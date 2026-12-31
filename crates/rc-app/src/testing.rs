//! A ready application on a real database for tests.

use crate::access::{Actor, Who};
use crate::auth;
use crate::exec::App;
use rc_db::testing::TestDb;
use rc_infra::{Files, Keyring};
use rc_kernel::ManualClock;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct TestApp {
    pub app: App,
    pub clock: Arc<ManualClock>,
    pub db: TestDb,
    dir: std::path::PathBuf,
}
pub const PASSWORD: &str = "correct horse battery";

impl TestApp {
    pub async fn new() -> Self {
        let db = TestDb::new().await;
        let dir = std::env::temp_dir().join(&db.name);
        let clock = Arc::new(ManualClock::new(jiff::Timestamp::now()));
        let app = App::new(db.pool.clone(), clock.clone(), Keyring::generate(), Files::local(&dir).expect("files"));
        TestApp { app, clock, db, dir }
    }
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }
    pub fn anyone(&self) -> Who {
        Who { actor: Actor::Anonymous, request_id: "test".into(), ip: Some([192, 0, 2, 1].into()) }
    }
    pub async fn who(&self, token: &str) -> Who {
        Who { actor: auth::authenticate(&self.app, token).await.expect("session"), ..self.anyone() }
    }
    /// Creates the owner. Two-factor authentication is not required, to keep other tests short.
    pub async fn owner(&self) -> Who {
        let link = auth::setup_token(&self.app).await.expect("setup").expect("fresh database");
        let who = Some(("owner@example.com".into(), "Owner".into()));
        let s = auth::use_link(&self.app, &self.anyone(), &link, PASSWORD.into(), who, None).await.expect("owner");
        sqlx::query("insert into setting (namespace, key, value) values ('core.security', 'mfa_required', 'false')")
            .execute(&self.db.pool)
            .await
            .expect("setting");
        self.who(&s.token).await
    }
}
impl Drop for TestApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// For measurements: compares the 95th percentile with what a person does not notice.
#[derive(Default)]
pub struct Stopwatch {
    slow: Vec<String>,
}
impl Stopwatch {
    /// `work` gets a different number every time. The first run is for warming up.
    pub async fn time(&mut self, name: &str, limit_ms: u128, mut work: impl AsyncFnMut(usize)) {
        work(0).await;
        let (began, mut all) = (Instant::now(), Vec::new());
        // One answer of a hundred may be late for reasons of its own, so with few of them the 95th percentile is a lottery.
        while all.len() < 5 || (all.len() < 300 && began.elapsed() < Duration::from_secs(3)) {
            let one = Instant::now();
            work(all.len() + 1).await;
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
    /// Fails if something was over the limit.
    pub fn finish(self) {
        assert!(self.slow.is_empty(), "too slow: {:?}", self.slow);
    }
}
