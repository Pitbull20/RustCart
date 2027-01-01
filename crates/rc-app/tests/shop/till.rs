//! A shop that takes cards at a pretend bank, for tests of what happens to the money.

#![allow(dead_code)]

use crate::sales::*;
use crate::shop::bank::{Account, BANK_ID, message};
use crate::shop::{Shop, from};
use jiff::SignedDuration;
use rc_app::order::OrderView;
use rc_app::order::payment::*;
use rc_app::{Result, Who};
use serde_json::{Value, json};
use uuid::Uuid;

pub const CARD: Uuid = Uuid::from_u128(13);
pub const TRY: Uuid = Uuid::from_u128(14);

pub fn card() -> rc_app::storefront::Form {
    with(|f| f.payment = Some(CARD))
}
/// The usual shop that also takes cards.
pub async fn open() -> Shop {
    let s = Shop::open().await;
    let mut all = usual(s.class().await);
    all["payments"].as_array_mut().unwrap().extend([
        json!({ "id": CARD, "kind": "module", "provider": BANK_ID, "method": "card", "label": { "uk": "Карткою" }, "hold_minutes": 60, "enabled": true }),
        json!({ "id": TRY, "kind": "module", "provider": TRIAL, "method": "card", "label": { "uk": "Пробна" }, "enabled": true }),
    ]);
    s.sell(all).await.unwrap();
    let installed = "with p as (insert into module_package (module_id, version, sha256, storage_key, manifest) values ($1, '1.0.0', '', '', '{}') returning module_id, version)
        insert into module (id, version, api_version, state, manifest) select module_id, version, '0.2', 'active', '{}' from p";
    sqlx::query(installed).bind(BANK_ID).execute(&s.t.db.pool).await.unwrap();
    s
}
impl Shop {
    /// Presses «Pay», and says which payment that is.
    pub async fn goes(&self, order: Uuid) -> Result<Uuid> {
        self.till().begin(&self.t.anyone(), order, "https://shop.example/back").await?;
        Ok(self.order(order).await.payments.last().unwrap().id)
    }
    /// The whole way: the order, the bank, and its message.
    pub async fn bought(&self, goods: &[(Uuid, &str)]) -> (Uuid, Uuid) {
        let id = self.buy(goods, &card()).await;
        let payment = self.goes(id).await.unwrap();
        assert!(self.bank.pays(payment));
        self.hears(payment).await;
        (id, payment)
    }
    pub async fn says(&self, hook: Hook) -> Result<()> {
        self.t.app.execute(&self.t.anyone(), &SaveHook { provider: BANK_ID.into(), store: self.store, hook }).await
    }
    pub async fn hears(&self, payment: Uuid) {
        self.says(message(payment)).await.unwrap();
        self.settle().await;
    }
    /// As if it was told by the bank itself.
    pub async fn take(&self, r: &Report) {
        *self.bank.saying.lock().unwrap() = Some(r.clone());
        self.hears(r.payment).await;
        *self.bank.saying.lock().unwrap() = None;
    }

    /// An order whose money is held.
    pub async fn held(&self, v: Uuid) -> (Uuid, Uuid) {
        let id = self.buy(&[(v, "1")], &card()).await;
        let payment = self.goes(id).await.unwrap();
        self.bank.holds(payment);
        self.hears(payment).await;
        (id, payment)
    }
    pub async fn refund(&self, id: Uuid, c: Value) -> Result<()> {
        self.t.app.execute(&self.owner, &RefundOrder { id, ..from(c) }).await
    }
    pub async fn expire(&self) -> usize {
        self.till().expire(&Who::system()).await.unwrap()
    }
    /// A minute of the clock: whoever has been silent for too long is asked.
    pub async fn tick(&self) {
        let job = "insert into job (id, kind, payload, run_at) values (gen_random_uuid(), $1, '{}', now())";
        sqlx::query(job).bind(CHECKS).execute(&self.t.db.pool).await.unwrap();
        self.settle().await;
        // A job that is put by a job may be later than the first look.
        self.settle().await;
    }
    pub fn later(&self, minutes: i64) {
        self.t.clock.advance(SignedDuration::from_mins(minutes));
    }
    pub async fn states(&self, id: Uuid) -> (String, String) {
        let o = self.order(id).await;
        (o.state, o.payment_status)
    }
    pub fn account(&self, payment: Uuid) -> Account {
        self.bank.with(payment, |a| a.clone())
    }
    pub async fn told(&self, id: Uuid) -> Vec<String> {
        self.order(id).await.events.into_iter().rev().map(|e| e.kind).collect()
    }
}
pub fn is(state: &str, money: &str) -> (String, String) {
    (state.into(), money.into())
}
pub fn captured(o: &OrderView) -> i64 {
    o.payments.iter().map(|p| p.captured_minor - p.refunded_minor - p.charged_back_minor).sum()
}
