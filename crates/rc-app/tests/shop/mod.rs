//! A shop with an owner, two languages and two currencies, for tests of the catalogue and of the storefront.

#![allow(dead_code)]

pub mod bank;

use rc_app::catalog::category::{CreateCategory, UpdateCategory};
use rc_app::catalog::option::{ListOptions, OptionInput, OptionValueInput, SaveOption};
use rc_app::catalog::product::*;
use rc_app::catalog::transfer::{self, Export, GetImport, ListImportRows, StartImport};
use rc_app::staff::{InviteStaff, RoleGrant, SaveRole};
use rc_app::store::{CreateStore, UpdateStore};
use rc_app::testing::{PASSWORD, TestApp};
use rc_app::worker::Worker;
use rc_app::{AppError, Result, Who, auth, media, system, tax};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub struct Shop {
    pub t: TestApp,
    pub owner: Who,
    pub store: Uuid,
    /// Takes cards.
    pub bank: std::sync::Arc<bank::Bank>,
}
pub fn code<T>(r: Result<T>) -> &'static str {
    r.map(|_| ()).unwrap_err().code()
}
pub fn field<T>(r: Result<T>) -> (&'static str, String) {
    match r.map(|_| ()).unwrap_err() {
        AppError::Invalid { code, field, .. } => (code, field.unwrap()),
        e => panic!("{e}"),
    }
}
pub fn from<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

impl Shop {
    pub async fn new() -> Self {
        let t = TestApp::new().await;
        let owner = t.owner().await;
        let new = CreateStore {
            code: "main".into(),
            name: "Main".into(),
            locale: "uk".into(),
            currency: "UAH".into(),
            timezone: "UTC".into(),
            country: None,
        };
        let store = t.app.execute(&owner, &new).await.unwrap();
        let more = UpdateStore {
            id: store,
            locales: Some(vec!["uk".into(), "en".into()]),
            currencies: Some(vec!["UAH".into(), "USD".into()]),
            ..Default::default()
        };
        t.app.execute(&owner, &more).await.unwrap();
        Shop { t, owner, store, bank: Default::default() }
    }
    pub async fn category(&self, name: &str, parent: Option<Uuid>) -> Uuid {
        let changes = from(json!({ "translations": { "uk": { "name": name } } }));
        self.t.app.execute(&self.owner, &CreateCategory { parent_id: parent, changes }).await.unwrap()
    }
    pub async fn create(&self, v: Value) -> Result<Uuid> {
        self.t.app.execute(&self.owner, &CreateProduct { changes: from(v) }).await
    }
    pub async fn update(&self, id: Uuid, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &UpdateProduct { id, version: None, changes: from(v) }).await
    }
    pub async fn get(&self, id: Uuid) -> Product {
        self.t.app.query(&self.owner, &GetProduct { id }).await.unwrap()
    }
    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.t.db.pool).await.unwrap()
    }
    pub async fn picture(&self) -> Uuid {
        let png = [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &rand::random::<[u8; 8]>()].concat();
        media::upload(&self.t.app, &self.owner, "x.png", false, png.into()).await.unwrap()
    }
    /// An option with the values S, M, L.
    pub async fn sizes(&self) -> (Uuid, Vec<Uuid>) {
        let value = |v: &str| OptionValueInput { label: [("uk".to_string(), v.to_string())].into(), ..Default::default() };
        let input = OptionInput {
            code: Some("size".into()),
            label: [("uk".into(), "Розмір".into())].into(),
            values: ["S", "M", "L"].map(value).into(),
            ..Default::default()
        };
        let id = self.t.app.execute(&self.owner, &SaveOption { id: None, input }).await.unwrap();
        let all = self.t.app.query(&self.owner, &ListOptions).await.unwrap();
        (id, all.iter().find(|o| o.id == id).unwrap().values.iter().map(|v| v.id).collect())
    }
    pub async fn person(&self, email: &str, rights: &[&str]) -> Who {
        let permissions = rights.iter().map(|s| s.to_string()).collect();
        let role_id = self.t.app.execute(&self.owner, &SaveRole { id: None, name: email.into(), permissions }).await.unwrap();
        let grants = vec![RoleGrant { role_id, store_id: None, vendor_id: None }];
        let (_, link) = self.t.app.execute(&self.owner, &InviteStaff { email: email.into(), name: "P".into(), grants }).await.unwrap();
        let s = auth::use_link(&self.t.app, &self.t.anyone(), &link, PASSWORD.into(), None, None).await.unwrap();
        self.t.who(&s.token).await
    }
    /// A checked file of somebody else, so that the next one does not replace it.
    pub async fn person_free(&self, file: &str) -> Uuid {
        transfer::upload(&self.t.app, &Who::system(), "x.csv", file.to_string().into()).await.unwrap()
    }
    /// Reads the file, applies it with a real worker and returns the result.
    pub async fn import(&self, file: &str) -> transfer::ImportView {
        let id = transfer::upload(&self.t.app, &self.owner, "x.csv", file.to_string().into()).await.unwrap();
        self.t.app.execute(&self.owner, &StartImport { id }).await.unwrap();
        self.finish(id).await
    }
    pub async fn finish(&self, id: Uuid) -> transfer::ImportView {
        let stop = CancellationToken::new();
        let w = system::register(Worker::new(self.t.app.clone(), 4, Duration::from_secs(30)));
        let run = tokio::spawn(w.first_pause(Duration::from_millis(5)).run(stop.clone()));
        let began = Instant::now();
        let v = loop {
            let v = self.t.app.query(&self.owner, &GetImport { id }).await.unwrap();
            if v.state != "running" {
                break v;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "the import is stuck at {}", v.processed);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        stop.cancel();
        run.await.unwrap();
        v
    }
    /// Lets the background work until there is nothing left.
    pub async fn work(&self) {
        let stop = CancellationToken::new();
        let w = system::register(Worker::new(self.t.app.clone(), 4, Duration::from_secs(30)));
        let run = tokio::spawn(w.first_pause(Duration::from_millis(5)).run(stop.clone()));
        let began = Instant::now();
        while self.count("select count(*) from job where status in ('queued', 'running') and run_at <= now()").await > 0 {
            assert!(began.elapsed() < Duration::from_secs(60), "there is no end of work");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        stop.cancel();
        run.await.unwrap();
    }
    pub async fn export(&self) -> String {
        let mut e = Export::new(&self.t.app, &self.owner, ProductFilter::default(), false, true).await.unwrap();
        let mut out = Vec::new();
        while let Some(part) = e.next().await.unwrap() {
            out.extend_from_slice(&part);
        }
        String::from_utf8(out).unwrap()
    }
    pub async fn errors(&self, id: Uuid) -> Vec<(i32, String, String)> {
        let rows = self.t.app.query(&self.owner, &ListImportRows { id, only_errors: true, after: 0 }).await.unwrap();
        let text = |e: &Value, k: &str| e[k].as_str().unwrap().to_string();
        rows.into_iter().map(|r| (r.line, text(r.error.as_ref().unwrap(), "code"), text(r.error.as_ref().unwrap(), "column"))).collect()
    }
    pub async fn update_category(&self, id: Uuid, v: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &UpdateCategory { id, version: None, changes: from(v) }).await
    }
    /// One more store in the same languages.
    pub async fn another_store(&self, code: &str) -> Uuid {
        let (locale, currency, timezone) = ("uk".into(), "UAH".into(), "UTC".into());
        let new = CreateStore { code: code.into(), name: code.into(), locale, currency, timezone, country: None };
        self.t.app.execute(&self.owner, &new).await.unwrap()
    }
    /// On sale in the category, with one price in hryvnias.
    pub async fn goods(&self, name: &str, category: Uuid, price: &str) -> Uuid {
        let v = json!({ "status": "active", "categories": [category], "translations": { "uk": { "name": name } },
                        "variants": [{ "prices": { "UAH": { "amount": price } } }] });
        self.create(v).await.unwrap()
    }
    pub async fn set(&self, change: impl FnOnce(&mut UpdateStore)) {
        let mut c = UpdateStore { id: self.store, ..Default::default() };
        change(&mut c);
        self.t.app.execute(&self.owner, &c).await.unwrap();
    }
    pub async fn tax(&self, percent: &str) {
        let class = self.t.app.query(&self.owner, &tax::GetTaxes).await.unwrap().classes[0].id;
        let input = from(json!({ "name": "ПДВ", "country": "UA", "percent": percent, "classes": [class] }));
        self.t.app.execute(&self.owner, &tax::SaveTaxRate { id: None, input }).await.unwrap();
        self.set(|s| s.country = Some(Some("UA".into()))).await;
    }
}
