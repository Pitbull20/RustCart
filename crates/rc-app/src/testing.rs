//! A ready application on a real database for tests.

use crate::access::{Actor, Who};
use crate::auth;
use crate::exec::App;
use rc_db::testing::TestDb;
use rc_infra::{Files, Keyring};
use rc_kernel::ManualClock;
use std::sync::Arc;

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
