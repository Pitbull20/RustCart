//! Modules that take money, against stand-ins for Stripe and LiqPay. The stand-ins remember what has been done to them, so a
//! test can see how much money has really moved and compare it with what the shop believes.

#![allow(clippy::unwrap_used, clippy::panic)]

use axum::body::{Body, Bytes};
use axum::extract::State as Shared;
use axum::http::{HeaderMap, Method, Uri};
use axum::response::{IntoResponse, Response};
use rc_app::order::payment::{Ask, At, Gateways, Hook, Kind, Known, Operation, Report, Start, State, Step, Trouble};
use rc_app::settings::Place;
use rc_app::testing::TestApp;
use rc_app::{Who, store};
use rc_modules::net::Upstream;
use rc_modules::testing::*;
use rc_modules::{Modules, NoCommerce};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use uuid::Uuid;

// ---------- The shop ----------

struct Shop {
    t: TestApp,
    owner: Who,
    m: Modules,
    id: &'static str,
    store: Uuid,
}
impl Shop {
    /// With the module installed, and nothing else.
    async fn bare(dir: &str, id: &'static str, upstream: Upstream) -> Self {
        let t = TestApp::new().await;
        let owner = t.owner().await;
        let m = modules(&t, upstream, Arc::new(NoCommerce)).await;
        let p = package(dir, |_| {});
        assert_eq!(m.install(&owner, p.clone(), trust(&p)).await.unwrap().state, "installed", "it waits for its settings");
        let c = store::CreateStore {
            code: "a".into(),
            name: "a".into(),
            locale: "uk".into(),
            currency: "UAH".into(),
            timezone: "UTC".into(),
            country: None,
        };
        let store = t.app.execute(&owner, &c).await.unwrap();
        Shop { t, owner, m, id, store }
    }
    async fn set(&self, settings: Value) {
        self.m.put_settings(&self.owner, self.id, Place::default(), settings.as_object().unwrap().clone(), None).await.unwrap();
    }
    /// Switches it on, or says why it cannot be.
    async fn enable(&self) -> Result<(), String> {
        self.m.enable(&self.owner, self.id).await.map(|_| ()).map_err(|e| e.to_string())
    }
    fn at(&self, currency: &str) -> At {
        At { store: self.store, locale: "uk".into(), currency: currency.into() }
    }
    async fn offers(&self, currency: &str) -> Result<Option<Option<i64>>, Trouble> {
        Ok(self.m.offers(self.id, &self.at(currency)).await?.remove("card").map(|r| r.min))
    }
    async fn receive(&self, hook: &Hook) -> Result<Vec<Report>, Trouble> {
        self.m.receive(self.id, &self.at(""), hook).await
    }
    fn order(&self, minor: i64, currency: &str) -> Payment<'_> {
        let id = Uuid::now_v7();
        let start = Start {
            payment: id,
            method: "card".into(),
            minor,
            title: "№ UA-1001, Крамниця".into(),
            expires_at: rc_app::Time(jiff::Timestamp::now() + jiff::SignedDuration::from_mins(45)),
            back: "https://shop.example/order/abc".into(),
            hook: format!("https://shop.example/hooks/{}/{}", self.id, self.store),
            key: id.to_string(),
        };
        let known = Known { id, reference: None, minor, currency: currency.into() };
        Payment { shop: self, at: self.at(currency), start, known, book: Book::default() }
    }
}

/// Counts money the way `rc_app::order::payment::take` does.
#[derive(Default, Debug)]
struct Book {
    rows: Vec<Row>,
    closed: bool,
    test: bool,
}
#[derive(Debug)]
struct Row {
    kind: Kind,
    state: State,
    minor: i64,
    reference: Option<String>,
    key: Option<String>,
    note: String,
}
impl Book {
    fn want(&mut self, kind: Kind, minor: i64, key: &str) {
        if !self.rows.iter().any(|r| r.key.as_deref() == Some(key)) {
            self.rows.push(Row { kind, state: State::Pending, minor, reference: None, key: Some(key.into()), note: String::new() });
        }
    }
    fn write(&mut self, x: &Operation) {
        assert!(x.minor > 0 && !x.reference.is_empty(), "the shop does not believe in this: {x:?}");
        let find = |f: &dyn Fn(&Row) -> bool| self.rows.iter().position(|r| r.kind == x.kind && f(r));
        // What has no key of ours is somebody else's, even if the sum is the same.
        let old = find(&|r| x.key.is_some() && r.key == x.key).or_else(|| find(&|r| r.reference.as_ref() == Some(&x.reference)));
        let Some(n) = old else {
            let (reference, key) = (Some(x.reference.clone()), None);
            return self.rows.push(Row { kind: x.kind, state: x.state, minor: x.minor, reference, key, note: x.note.clone() });
        };
        let taken = self.rows.iter().enumerate().any(|(k, r)| k != n && r.kind == x.kind && r.reference.as_ref() == Some(&x.reference));
        let old = &mut self.rows[n];
        assert!(old.reference.is_some() || !taken, "the database does not take one name for two operations: {x:?}");
        let same = old.state == x.state;
        let undone = old.state == State::Succeeded && x.state == State::Failed && matches!(x.kind, Kind::Refund | Kind::Void);
        if (!same && old.state != State::Pending && x.state == State::Pending) || (old.state == State::Succeeded && !same && !undone) {
            return;
        }
        old.reference.get_or_insert(x.reference.clone());
        if !same {
            (old.state, old.minor) = (x.state, x.minor);
        }
        old.note.clone_from(&x.note);
    }
    fn sum(&self, kind: Kind, state: State) -> i64 {
        self.rows.iter().filter(|r| r.kind == kind && r.state == state).map(|r| r.minor).sum()
    }
    /// Held, taken, given back.
    fn money(&self) -> (i64, i64, i64) {
        let sum = |k| self.sum(k, State::Succeeded);
        (sum(Kind::Authorize) - sum(Kind::Void), sum(Kind::Capture), sum(Kind::Refund))
    }
    /// A person has looked at the provider and says what has become of it, as with `SettleOperation`.
    fn settle(&mut self, key: &str, done: bool) {
        let r = self.rows.iter_mut().find(|r| r.key.as_deref() == Some(key) && r.state == State::Pending).unwrap();
        r.state = if done { State::Succeeded } else { State::Failed };
        r.reference.get_or_insert(format!("by-hand-{key}"));
    }
    fn wanted(&self, key: &str) -> bool {
        self.rows.iter().any(|r| r.key.as_deref() == Some(key))
    }
    fn of(&self, key: &str) -> &Row {
        self.rows.iter().find(|r| r.key.as_deref() == Some(key)).unwrap()
    }
}

struct Payment<'a> {
    shop: &'a Shop,
    at: At,
    start: Start,
    known: Known,
    book: Book,
}
impl Payment<'_> {
    fn take(&mut self, r: &Report) {
        assert_eq!(r.payment, self.known.id);
        for x in &r.operations {
            assert_eq!(x.currency, self.known.currency, "{x:?}");
            let twins = r.operations.iter().filter(|y| y.kind == x.kind && y.reference == x.reference).count();
            assert_eq!(twins, 1, "one name for two operations: {x:?}");
            self.book.write(x);
        }
        self.book.closed |= r.closed;
        self.book.test |= r.test;
        if self.known.reference.is_none() {
            self.known.reference.clone_from(&r.reference);
        }
    }
    async fn start(&mut self) -> Result<Step, Trouble> {
        let s = self.shop.m.start(self.shop.id, &self.at, &self.start).await?;
        self.take(&s.report);
        Ok(s.step)
    }
    async fn fetch(&mut self) -> Result<(), Trouble> {
        let r = self.shop.m.fetch(self.shop.id, &self.at, &self.known).await?;
        self.take(&r);
        Ok(())
    }
    async fn ask(&mut self, ask: Ask, key: &str) -> Result<(), Trouble> {
        let wanted = match ask {
            Ask::Capture { minor, .. } => Some((Kind::Capture, minor)),
            Ask::Refund { minor, .. } => Some((Kind::Refund, minor)),
            Ask::Void { .. } => None,
        };
        if let Some((kind, minor)) = wanted {
            self.book.want(kind, minor, key);
        }
        let said = self.shop.m.ask(self.shop.id, &self.at, &self.known, ask, key).await;
        if let (Err(Trouble::Refused(note)), Some((kind, minor))) = (&said, wanted) {
            let (currency, reference, key) = (self.at.currency.clone(), key.to_string(), Some(key.to_string()));
            self.book.write(&Operation { kind, state: State::Failed, minor, currency, reference, key, at: None, note: note.clone() });
        }
        self.take(&said?);
        Ok(())
    }
    async fn refund(&mut self, minor: i64, key: &str) -> Result<(), Trouble> {
        self.ask(Ask::Refund { minor, again: self.book.wanted(key) }, key).await
    }
    async fn capture(&mut self, minor: i64, key: &str) -> Result<(), Trouble> {
        self.ask(Ask::Capture { minor, again: self.book.wanted(key) }, key).await
    }
    /// Somebody may have paid a moment ago, and the shop does not know of it.
    async fn close(&mut self) -> Result<(), Trouble> {
        self.ask(Ask::Void { release: false }, "close").await
    }
    async fn void(&mut self) -> Result<(), Trouble> {
        self.ask(Ask::Void { release: true }, "close").await
    }
    /// A message about this payment.
    async fn hear(&mut self, hook: &Hook) {
        for r in self.shop.receive(hook).await.unwrap() {
            self.take(&r);
        }
    }
    /// Everything that can be told is told once more, and nothing changes.
    async fn settled(&mut self) {
        let before = format!("{:?}", self.book);
        for _ in 0..2 {
            self.fetch().await.unwrap();
        }
        assert_eq!(format!("{:?}", self.book), before);
    }
}

fn unclear(r: Result<(), Trouble>) {
    assert!(matches!(r, Err(Trouble::Unclear(_))), "{r:?}");
}
fn refused<T: std::fmt::Debug>(r: Result<T, Trouble>) -> String {
    match r {
        Err(Trouble::Refused(why)) => why,
        r => panic!("{r:?}"),
    }
}

// ---------- What the stand-ins have in common ----------

/// What may happen to a request on the way.
#[derive(Clone, Copy, Debug)]
enum Snag {
    /// It has never arrived.
    Before,
    /// It has arrived and everything has been done, but the answer is lost.
    After,
    /// Instead of doing anything it answers with this code.
    Says(u16),
    /// It does everything, and answers 500 all the same.
    Breaks,
}
type Params = Vec<(String, String)>;

fn params(text: &[u8]) -> Params {
    url::form_urlencoded::parse(text).into_owned().collect()
}
fn param<'a>(p: &'a Params, name: &str) -> Option<&'a str> {
    p.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}
/// The connection breaks before the answer has come.
fn cut() -> Response {
    let gone = std::io::Error::other("the cable has been pulled out");
    Body::from_stream(futures::stream::iter([Err::<Bytes, _>(gone)])).into_response()
}
fn answer(code: u16, v: &Value) -> Response {
    (axum::http::StatusCode::from_u16(code).unwrap(), v.to_string()).into_response()
}
async fn listen(app: axum::Router) -> Upstream {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Upstream::mock(base)
}

// ---------- Stripe ----------

mod stripe {
    use super::*;
    use sha2::{Digest, Sha256};

    const KEY: &str = "sk_test_right";
    /// It may do only what the owner has ticked.
    const RESTRICTED: &str = "rk_test_right";
    const SECRET: &str = "whsec_right";
    /// So that everything that comes in pages really does.
    const PAGE: usize = 2;
    const KNOWN: &[&str] = &[
        "mode",
        "line_items[0][quantity]",
        "line_items[0][price_data][currency]",
        "line_items[0][price_data][unit_amount]",
        "line_items[0][price_data][product_data][name]",
        "adaptive_pricing[enabled]",
        "success_url",
        "cancel_url",
        "client_reference_id",
        "metadata[rustcart_payment]",
        "payment_intent_data[metadata][rustcart_payment]",
        "payment_intent_data[description]",
        "payment_intent_data[capture_method]",
        "expires_at",
        "locale",
    ];

    #[derive(Default)]
    pub struct World {
        pub sessions: BTreeMap<String, Value>,
        pub intents: BTreeMap<String, Value>,
        pub refunds: Vec<Value>,
        pub disputes: Vec<Value>,
        /// What has been answered to an idempotency key, and to what.
        pub kept: HashMap<String, (Params, u16, Value)>,
        pub snags: VecDeque<(&'static str, Snag)>,
        pub asks_for: Option<i64>,
        /// What the restricted key may not see: the beginnings of paths.
        pub forbidden: Vec<&'static str>,
        /// The customer presses the button while the shop is closing the page.
        pub pays_while_closing: bool,
        pub last_start: Params,
        made: u32,
    }
    #[derive(Clone, Default)]
    pub struct Stripe(Arc<Mutex<World>>);

    fn no(code: u16, kind: &str, message: &str) -> (u16, Value) {
        (code, json!({ "error": { "type": kind, "message": message } }))
    }
    fn wrong(message: &str) -> (u16, Value) {
        no(400, "invalid_request_error", message)
    }
    /// Things inside of things are shown only to those who have asked for it.
    fn shown(mut intent: Value, charge_too: bool) -> Value {
        if !charge_too {
            intent["latest_charge"] = intent["latest_charge"]["id"].take();
        }
        intent
    }

    impl World {
        fn id(&mut self, prefix: &str) -> String {
            self.made += 1;
            format!("{prefix}_{:04}", self.made)
        }
        fn session(&self, id: &str, q: &Params, inside: &str) -> Value {
            let mut s = self.sessions[id].clone();
            if let Some(i) = s["payment_intent"].as_str().and_then(|i| self.intents.get(i)) {
                let asked = |what: &str| q.iter().any(|(k, v)| k == "expand[]" && v.starts_with(&format!("{inside}{what}")));
                if asked("payment_intent") {
                    s["payment_intent"] = shown(i.clone(), asked("payment_intent.latest_charge"));
                }
            }
            s
        }
        fn open(&mut self, q: &Params) -> (u16, Value) {
            if let Some((k, _)) = q.iter().find(|(k, _)| !KNOWN.contains(&k.as_str())) {
                return wrong(&format!("Received unknown parameter: {k}"));
            }
            let text = |k: &str| param(q, k).unwrap_or_default().to_string();
            let sum: i64 = text("line_items[0][price_data][unit_amount]").parse().unwrap();
            let left = text("expires_at").parse::<i64>().unwrap() - jiff::Timestamp::now().as_second();
            if !(1800..=86400).contains(&left) {
                return wrong("The `expires_at` timestamp must be less than 24 hours and more than 30 minutes from now");
            }
            self.last_start.clone_from(q);
            let id = self.id("cs_test");
            let s = json!({
                "id": id, "object": "checkout.session", "status": "open", "payment_status": "unpaid", "livemode": false,
                "amount_total": self.asks_for.unwrap_or(sum), "currency": text("line_items[0][price_data][currency]"),
                "metadata": { "rustcart_payment": text("metadata[rustcart_payment]") }, "payment_intent": null,
                "url": format!("https://checkout.stripe.com/c/pay/{id}"),
                "_intent": { "metadata": { "rustcart_payment": text("payment_intent_data[metadata][rustcart_payment]") },
                             "capture_method": param(q, "payment_intent_data[capture_method]").unwrap_or("automatic_async") },
            });
            self.sessions.insert(id, s.clone());
            (200, s)
        }
        /// The customer has done something on the page.
        fn attempt(&mut self, session: &str, status: &str, charge: &str) -> String {
            let s = self.sessions[session].clone();
            assert_eq!(s["status"], "open", "nobody can pay there any more");
            let id = match s["payment_intent"].as_str() {
                Some(id) => id.to_string(),
                None => self.id("pi"),
            };
            let (ch, sum) = (self.id("ch"), s["amount_total"].as_i64().unwrap());
            let manual = s["_intent"]["capture_method"] == "manual";
            let paid = status == "succeeded";
            let i = json!({
                "id": id, "object": "payment_intent", "status": if paid && manual { "requires_capture" } else { status }, "amount": sum,
                "amount_received": if paid && !manual { sum } else { 0 }, "amount_capturable": if paid && manual { sum } else { 0 },
                "currency": s["currency"], "capture_method": s["_intent"]["capture_method"], "metadata": s["_intent"]["metadata"],
                "cancellation_reason": null,
                "latest_charge": { "id": ch, "object": "charge", "status": charge, "created": 1_767_225_600, "captured": paid && !manual,
                                   "disputed": false, "failure_message": if charge == "failed" { json!("Your card was declined.") } else { Value::Null } },
            });
            self.intents.insert(id.clone(), i);
            let s = self.sessions.get_mut(session).unwrap();
            s["payment_intent"] = json!(id);
            if charge != "failed" {
                s["status"] = json!("complete");
                s["payment_status"] = json!(if paid { "paid" } else { "unpaid" });
            }
            id
        }
        pub fn pay(&mut self, session: &str) -> String {
            self.attempt(session, "succeeded", "succeeded")
        }
        pub fn decline(&mut self, session: &str) -> String {
            self.attempt(session, "requires_payment_method", "failed")
        }
        /// A transfer that takes days.
        pub fn promise(&mut self, session: &str) -> String {
            self.attempt(session, "processing", "pending")
        }
        pub fn keep_promise(&mut self, intent: &str, kept: bool) {
            let i = self.intents.get_mut(intent).unwrap();
            i["status"] = json!(if kept { "succeeded" } else { "requires_payment_method" });
            i["amount_received"] = if kept { i["amount"].clone() } else { json!(0) };
            i["latest_charge"]["status"] = json!(if kept { "succeeded" } else { "failed" });
        }
        pub fn expire(&mut self, session: &str) {
            self.sessions.get_mut(session).unwrap()["status"] = json!("expired");
        }
        pub fn capture(&mut self, intent: &str, sum: i64) -> (u16, Value) {
            let i = self.intents.get_mut(intent).unwrap();
            if i["status"] != "requires_capture" {
                return wrong("This PaymentIntent could not be captured because of its status");
            }
            if sum > i["amount_capturable"].as_i64().unwrap() {
                return wrong("The amount to capture is greater than the amount that can be captured");
            }
            (i["status"], i["amount_received"], i["amount_capturable"]) = (json!("succeeded"), json!(sum), json!(0));
            i["latest_charge"]["captured"] = json!(true);
            (200, i.clone())
        }
        fn cancel(&mut self, intent: &str) -> (u16, Value) {
            let i = self.intents.get_mut(intent).unwrap();
            if !["requires_capture", "requires_action"].contains(&i["status"].as_str().unwrap()) {
                return wrong("You cannot cancel this PaymentIntent because of its status");
            }
            (i["status"], i["amount_capturable"], i["cancellation_reason"]) = (json!("canceled"), json!(0), json!("requested_by_customer"));
            (200, i.clone())
        }
        pub fn refund(&mut self, intent: &str, sum: i64, marks: Value) -> (u16, Value) {
            if self.returned() + sum > self.intents[intent]["amount_received"].as_i64().unwrap() {
                return wrong("Refund amount is greater than unrefunded amount on charge");
            }
            let r = json!({
                "id": self.id("re"), "object": "refund", "amount": sum, "currency": self.intents[intent]["currency"], "status": "succeeded",
                "reason": null, "created": 1_767_225_700, "metadata": marks, "payment_intent": intent,
            });
            self.refunds.push(r.clone());
            (200, r)
        }
        /// How much has really gone back to the customer. Every test has one payment that is refunded.
        pub fn returned(&self) -> i64 {
            self.refunds.iter().filter(|r| r["status"] != "failed" && r["reason"].is_null()).map(|r| r["amount"].as_i64().unwrap()).sum()
        }

        fn serve(&mut self, method: &str, path: &str, q: &Params) -> (u16, Value) {
            let parts: Vec<&str> = path.split('/').collect();
            let list = |all: Vec<Value>| {
                let from = param(q, "starting_after").map_or(0, |id| all.iter().position(|x| x["id"] == id).unwrap() + 1);
                let limit = param(q, "limit").unwrap().parse::<usize>().unwrap().min(PAGE);
                let more = all.len() > from + limit;
                (200, json!({ "object": "list", "data": all.into_iter().skip(from).take(limit).collect::<Vec<_>>(), "has_more": more }))
            };
            let mine = |x: &&Value| param(q, "payment_intent").is_none_or(|i| x["payment_intent"] == i);
            match (method, &parts[..]) {
                ("POST", ["checkout", "sessions"]) => self.open(q),
                ("GET", ["checkout", "sessions"]) => {
                    let all = self.sessions.values().filter(mine).filter_map(|s| s["id"].as_str());
                    list(all.map(|id| self.session(id, q, "data.")).collect())
                }
                (_, ["checkout", "sessions", id, ..]) if !self.sessions.contains_key(*id) => {
                    no(404, "invalid_request_error", "No such checkout.session")
                }
                ("GET", ["checkout", "sessions", id]) => (200, self.session(id, q, "")),
                ("POST", ["checkout", "sessions", id, "expire"]) => {
                    if std::mem::take(&mut self.pays_while_closing) {
                        self.pay(id);
                    }
                    if self.sessions[*id]["status"] != "open" {
                        return wrong("Only Checkout Sessions with a status in [\"open\"] can be expired.");
                    }
                    self.expire(id);
                    (200, self.session(id, q, ""))
                }
                ("GET", ["payment_intents"]) => list(self.intents.values().cloned().collect()),
                ("POST", ["payment_intents", id]) => {
                    let i = self.intents.get_mut(*id).unwrap();
                    for (k, v) in q {
                        i["metadata"][k.strip_prefix("metadata[").unwrap().strip_suffix(']').unwrap()] = json!(v);
                    }
                    (200, shown(i.clone(), false))
                }
                ("POST", ["payment_intents", id, act]) => {
                    let sum = param(q, "amount_to_capture").map(|s| s.parse().unwrap());
                    let (code, v) = if *act == "capture" { self.capture(id, sum.unwrap()) } else { self.cancel(id) };
                    (code, if code == 200 { shown(v, param(q, "expand[]") == Some("latest_charge")) } else { v })
                }
                ("GET", ["refunds"]) => list(self.refunds.iter().filter(mine).cloned().collect()),
                ("POST", ["refunds"]) => {
                    let sum = param(q, "amount").unwrap().parse().unwrap();
                    self.refund(param(q, "payment_intent").unwrap(), sum, json!({ "rustcart_key": param(q, "metadata[rustcart_key]") }))
                }
                ("GET", ["disputes"]) => list(self.disputes.iter().filter(mine).cloned().collect()),
                _ => no(404, "invalid_request_error", "Unrecognized request URL"),
            }
        }
    }

    impl Stripe {
        pub fn world(&self) -> MutexGuard<'_, World> {
            self.0.lock().unwrap()
        }
        pub fn snag(&self, path: &'static str, snag: Snag) {
            self.world().snags.push_back((path, snag));
        }
        pub async fn upstream(&self) -> Upstream {
            listen(axum::Router::new().fallback(api).with_state(self.clone())).await
        }
        pub async fn shop(settings: Value) -> (Stripe, Shop) {
            let stripe = Stripe::default();
            let shop = Shop::bare(STRIPE, "rustcart.stripe", stripe.upstream().await).await;
            let mut all = json!({ "secret_key": KEY, "webhook_secret": SECRET });
            all.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
            shop.set(all).await;
            shop.enable().await.unwrap();
            (stripe, shop)
        }
    }
    async fn api(Shared(s): Shared<Stripe>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
        let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        assert_eq!(header("stripe-version"), "2026-12-16.endive");
        let path = uri.path().strip_prefix("/api.stripe.com/v1/").unwrap();
        let (code, v) = match header("authorization").strip_prefix("Bearer ") {
            Some(KEY) => (200, Value::Null),
            Some(RESTRICTED) if !s.world().forbidden.iter().any(|f| path.starts_with(f)) => (200, Value::Null),
            Some(RESTRICTED) => {
                no(403, "invalid_request_error", "The provided key does not have the required permissions for this endpoint")
            }
            _ => no(401, "invalid_request_error", "Invalid API Key provided"),
        };
        if code != 200 {
            return answer(code, &v);
        }
        let q = if method == Method::GET { params(uri.query().unwrap_or_default().as_bytes()) } else { params(&body) };
        let mut w = s.world();
        let snag = w.snags.front().filter(|(p, _)| path.ends_with(p) && method == Method::POST).map(|x| x.1);
        if snag.is_some() {
            w.snags.pop_front();
        }
        let key = header("idempotency-key");
        let trouble = |code| no(code, "api_error", "Something went wrong");
        match snag {
            Some(Snag::Before) => return cut(),
            Some(Snag::Says(code)) => {
                // It has begun to work, so this is the answer to the same key from now on. To 409 and 429 it has not.
                if code == 500 && !key.is_empty() {
                    w.kept.entry(key).or_insert((q, code, trouble(code).1));
                }
                return answer(code, &trouble(code).1);
            }
            _ => {}
        }
        let (code, v) = match w.kept.get(&key) {
            Some((was, ..)) if *was != q => {
                no(400, "idempotency_error", "Keys for idempotent requests can only be used with the same parameters")
            }
            Some((_, code, v)) => (*code, v.clone()),
            None => {
                let (code, v) = w.serve(method.as_str(), path, &q);
                let (code, v) = if matches!(snag, Some(Snag::Breaks)) { trouble(500) } else { (code, v) };
                // A refusal is remembered too, unless the request itself was wrong: that is what pages are refused for here.
                if !key.is_empty() && (code == 200 || !path.ends_with("sessions")) {
                    w.kept.insert(key, (q, code, v.clone()));
                }
                (code, v)
            }
        };
        if matches!(snag, Some(Snag::After)) { cut() } else { answer(code, &v) }
    }

    fn hash(parts: &[&[u8]]) -> [u8; 32] {
        parts.iter().fold(Sha256::new(), |h, p| h.chain_update(p)).finalize().into()
    }
    /// A message as Stripe signs it.
    pub fn message(kind: &str, object: &Value) -> Hook {
        let body = json!({ "id": "evt_1", "object": "event", "type": kind, "data": { "object": object } }).to_string().into_bytes();
        // Long ago: the module may have been switched off when it came.
        let time = b"1600000000.";
        let pad = |with: u8| -> Vec<u8> { (0..64).map(|n| SECRET.as_bytes().get(n).unwrap_or(&0) ^ with).collect() };
        let signature = hash(&[&pad(0x5c), &hash(&[&pad(0x36), time, &body])]);
        let header = format!("t=1600000000,v1={},v1={}", "0".repeat(64), hex::encode(signature));
        Hook { headers: vec![("stripe-signature".into(), header)], query: String::new(), body }
    }
    pub fn session(step: &Step) -> String {
        match step {
            Step::Go(url) => url.strip_prefix("https://checkout.stripe.com/c/pay/").unwrap().into(),
            s => panic!("{s:?}"),
        }
    }
}
use stripe::{Stripe, message, session};

#[tokio::test(flavor = "multi_thread")]
async fn stripe_takes_the_money_once() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(12_350, "UAH");

    // Somebody presses twice: it is the same page.
    let id = session(&p.start().await.unwrap());
    assert_eq!(session(&p.start().await.unwrap()), id);
    assert_eq!((stripe.world().sessions.len(), p.known.reference.as_deref()), (1, Some(id.as_str())));
    let sent = stripe.world().last_start.clone();
    assert_eq!(param(&sent, "line_items[0][price_data][product_data][name]"), Some("№ UA-1001, Крамниця"));
    assert_eq!((param(&sent, "locale"), param(&sent, "adaptive_pricing[enabled]")), (Some("auto"), Some("false")));

    // They come back without having paid.
    p.fetch().await.unwrap();
    assert!(p.book.rows.is_empty() && !p.book.closed && p.book.test);

    let intent = stripe.world().pay(&id);
    let s = stripe.world().sessions[&id].clone();
    let i = stripe.world().intents[&intent].clone();
    let paid = message("checkout.session.completed", &s);
    // Twice, and in the wrong order.
    for m in [&message("payment_intent.succeeded", &i), &paid, &paid, &message("payment_intent.created", &i)] {
        p.hear(m).await;
        assert_eq!((p.book.money(), p.book.closed), ((0, 12_350, 0), true));
    }
    p.settled().await;
    // The button «Pay» in an old tab leads to the page that has been paid, and not to a new one.
    assert_eq!(session(&p.start().await.unwrap()), id);
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_lost_answer_does_not_open_a_second_page() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(500, "UAH");
    for snag in [Snag::Before, Snag::After, Snag::Says(409), Snag::Says(429), Snag::Says(500)] {
        stripe.snag("sessions", snag);
        unclear(p.start().await.map(|_| ()));
    }
    // Nobody knows the page yet. Asking about it says nothing, and closing it is only a promise not to go there.
    p.fetch().await.unwrap();
    assert!(!p.book.closed);
    let id = session(&p.start().await.unwrap());
    assert_eq!(stripe.world().sessions.len(), 1);

    // The message is quicker than the answer.
    let mut q = shop.order(700, "UAH");
    stripe.snag("sessions", Snag::After);
    unclear(q.start().await.map(|_| ()));
    let other = stripe.world().sessions.keys().find(|k| **k != id).cloned().unwrap();
    stripe.world().pay(&other);
    let paid = message("checkout.session.completed", &stripe.world().sessions[&other]);
    q.hear(&paid).await;
    assert_eq!((q.book.money(), q.known.reference.as_deref()), ((0, 700, 0), Some(other.as_str())));
    q.start().await.unwrap();
    q.settled().await;

    // Stripe has broken down over this key and says so for a day. The shop begins anew, with a new one.
    let mut r = shop.order(800, "UAH");
    stripe.snag("sessions", Snag::Says(500));
    for _ in 0..3 {
        unclear(r.start().await.map(|_| ()));
    }
    shop.order(800, "UAH").start().await.unwrap();

    // Two presses at once, and the settings have changed between them. The page that the first one has opened is alive, so the
    // second one must not say that the payment is over.
    let mut r = shop.order(900, "UAH");
    let page = session(&r.start().await.unwrap());
    shop.set(json!({ "capture": "later" })).await;
    unclear(r.start().await.map(|_| ()));
    stripe.world().pay(&page);
    r.fetch().await.unwrap();
    assert_eq!((r.book.money(), r.book.rows.len()), ((0, 900, 0), 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_customer_who_does_not_pay() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(500, "UAH");
    let id = session(&p.start().await.unwrap());

    // The bank says no, and another card may still do it on the same page.
    let intent = stripe.world().decline(&id);
    let declined = message("payment_intent.payment_failed", &stripe.world().intents[&intent]);
    p.hear(&declined).await;
    assert_eq!((p.book.money(), p.book.closed), ((0, 0, 0), false));
    assert_eq!((p.book.rows[0].state, p.book.rows[0].note.as_str()), (State::Failed, "Your card was declined."));
    stripe.world().pay(&id);
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.rows.len()), ((0, 500, 0), 2));

    let mut q = shop.order(500, "UAH");
    let id = session(&q.start().await.unwrap());
    stripe.world().expire(&id);
    let expired = message("checkout.session.expired", &stripe.world().sessions[&id]);
    q.hear(&expired).await;
    assert!(q.book.closed && q.book.rows.is_empty());

    // A transfer that takes days: it is not paid until it is.
    for kept in [true, false] {
        let mut r = shop.order(500, "EUR");
        let id = session(&r.start().await.unwrap());
        let intent = stripe.world().promise(&id);
        r.fetch().await.unwrap();
        assert_eq!((r.book.money().1, r.book.sum(Kind::Capture, State::Pending), r.book.closed), (0, 500, false));
        // Too late to close the page, and the shop is told how it is.
        r.void().await.unwrap();
        assert_eq!((r.book.sum(Kind::Capture, State::Pending), r.book.closed), (500, false));
        stripe.world().keep_promise(&intent, kept);
        r.fetch().await.unwrap();
        assert_eq!((r.book.money().1, r.book.rows.len(), r.book.closed), (if kept { 500 } else { 0 }, 1, true));
        r.settled().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_gives_the_money_back_once() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(1_000, "UAH");
    let id = session(&p.start().await.unwrap());
    refused(p.refund(100, "early").await);
    let intent = stripe.world().pay(&id);
    p.fetch().await.unwrap();

    p.refund(100, "a").await.unwrap();
    // The answer is lost after the money has gone; then the same with a request that has never arrived, and with a busy server.
    for (key, snags) in [
        ("b", vec![Snag::After]),
        ("c", vec![Snag::Before, Snag::After]),
        ("d", vec![Snag::Says(409), Snag::Before, Snag::After]),
        // It has broken down after everything was done, and nobody knows that.
        ("h", vec![Snag::Breaks]),
    ] {
        for snag in snags {
            stripe.snag("refunds", snag);
            unclear(p.refund(100, key).await);
            assert_eq!(p.book.of(key).state, State::Pending);
        }
        p.refund(100, key).await.unwrap();
        p.refund(100, key).await.unwrap();
    }
    assert_eq!((stripe.world().returned(), p.book.money()), (500, (0, 1_000, 500)));
    // Before anything was done. It says the same for a day, and then the request goes through, once.
    stripe.snag("refunds", Snag::Says(500));
    for _ in 0..3 {
        unclear(p.refund(50, "i").await);
    }
    stripe.world().kept.clear();
    p.refund(50, "i").await.unwrap();
    assert_eq!((stripe.world().returned(), p.book.money()), (550, (0, 1_000, 550)));

    // Stripe forgets keys after a day, and the shop was down for two.
    stripe.snag("refunds", Snag::After);
    unclear(p.refund(50, "e").await);
    stripe.world().kept.clear();
    p.refund(50, "e").await.unwrap();
    assert_eq!((stripe.world().returned(), p.book.money()), (600, (0, 1_000, 600)));

    // The owner gives something back in the Dashboard, once just as much as the shop has asked for at that time.
    stripe.world().refund(&intent, 30, json!({}));
    let r = stripe.world().refunds.last().unwrap().clone();
    p.hear(&message("refund.created", &r)).await;
    assert_eq!(p.book.money(), (0, 1_000, 630));
    stripe.world().refund(&intent, 20, json!({}));
    p.refund(20, "f").await.unwrap();
    assert_eq!((stripe.world().returned(), p.book.money()), (670, (0, 1_000, 670)));

    // More than there is.
    assert!(refused(p.refund(600, "g").await).contains("greater than unrefunded"));
    assert_eq!((p.book.of("g").state, stripe.world().returned()), (State::Failed, 670));

    // Two workers have got the same job at once.
    p.book.want(Kind::Refund, 40, "twice");
    let one = || shop.m.ask(shop.id, &p.at, &p.known, Ask::Refund { minor: 40, again: false }, "twice");
    let (a, b, c) = tokio::join!(one(), one(), one());
    for r in [a, b, c] {
        p.take(&r.unwrap());
    }
    assert_eq!((stripe.world().returned(), p.book.money()), (710, (0, 1_000, 710)));

    // A week later the bank sends one of them back.
    let back = {
        let mut w = stripe.world();
        let r = w.refunds.iter_mut().find(|r| r["metadata"]["rustcart_key"] == "a").unwrap();
        (r["status"], r["failure_reason"]) = (json!("failed"), json!("expired_or_canceled_card"));
        r.clone()
    };
    p.hear(&message("refund.failed", &back)).await;
    assert_eq!((p.book.of("a").state, p.book.of("a").note.as_str()), (State::Failed, "expired_or_canceled_card"));
    assert_eq!((stripe.world().returned(), p.book.money()), (610, (0, 1_000, 610)));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_believes_only_what_is_signed_and_ours() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(1_000, "UAH");
    let id = session(&p.start().await.unwrap());
    let s = stripe.world().sessions[&id].clone();

    // A forged one, or a real one that was changed on the way.
    let mut lie = s.clone();
    lie["payment_status"] = json!("paid");
    let good = message("checkout.session.completed", &s);
    let forged = [
        Hook { headers: vec![], ..good.clone() },
        Hook { headers: vec![("stripe-signature".into(), "t=1600000000,v1=00".into())], ..good.clone() },
        Hook { body: message("checkout.session.completed", &lie).body, ..good.clone() },
    ];
    for hook in &forged {
        refused(shop.receive(hook).await);
    }
    // Signed, but it says more than is true: the truth is asked of Stripe.
    p.hear(&message("checkout.session.completed", &lie)).await;
    assert_eq!(p.book.money(), (0, 0, 0));

    // The same account sells something else too.
    let foreign = {
        let mut w = stripe.world();
        let other = json!({ "id": "cs_test_other", "object": "checkout.session", "status": "complete", "livemode": false, "metadata": {}, "payment_intent": "pi_other" });
        w.sessions.insert("cs_test_other".into(), other.clone());
        let intent = json!({ "id": "pi_other", "object": "payment_intent", "metadata": { "order_id": "6735" }, "status": "succeeded", "amount": 5,
                             "amount_received": 5, "currency": "uah", "latest_charge": null });
        w.intents.insert("pi_other".into(), intent.clone());
        let named = json!({ "id": "cs_test_named", "object": "checkout.session", "metadata": { "rustcart_payment": "1; drop table" } });
        w.sessions.insert(
            "cs_test_named".into(),
            json!({ "id": "cs_test_named", "status": "open", "livemode": false, "metadata": named["metadata"], "payment_intent": null }),
        );
        [
            other,
            intent,
            named,
            json!({ "id": "re_1", "object": "refund", "payment_intent": "pi_other", "metadata": {} }),
            json!({ "id": "ch_1", "object": "charge", "payment_intent": "pi_by_terminal", "metadata": {} }),
            json!({ "id": "ch_2", "object": "charge", "payment_intent": null }),
            json!({ "id": "cus_1", "object": "customer" }),
            Value::Null,
        ]
    };
    for object in &foreign {
        assert_eq!(shop.receive(&message("something", object)).await.unwrap(), [], "{object}");
    }
    // Nobody can count a page of somebody else's as their own.
    p.known.reference = Some("cs_test_other".into());
    assert!(refused(p.fetch().await).contains("another payment"));
    p.known.reference = Some("../balance".into());
    refused(p.fetch().await);

    // Without the secret nothing can be believed, and the message waits until the owner enters it.
    shop.m
        .put_settings(&shop.owner, shop.id, Place::default(), json!({ "webhook_secret": null }).as_object().unwrap().clone(), None)
        .await
        .unwrap();
    assert!(matches!(shop.receive(&good).await, Err(Trouble::NotConfigured(_))));
    shop.enable().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_disputes_move_money_both_ways() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(1_000, "UAH");
    let id = session(&p.start().await.unwrap());
    let intent = stripe.world().pay(&id);
    /// Movements of money: what Stripe calls them, and how much.
    type Moved = &'static [(&'static str, i64)];
    let dispute = |status: &str, moved: Moved| {
        // The account is in euros: these sums are not in the currency of the payment.
        let moved: Vec<_> =
            moved.iter().map(|(id, sum)| json!({ "id": id, "amount": sum, "currency": "eur", "created": 1_767_225_800 })).collect();
        json!({ "id": "du_1", "object": "dispute", "amount": 1_000, "currency": "uah", "status": status, "reason": "fraudulent",
                "payment_intent": intent, "balance_transactions": moved })
    };
    let steps: [(&str, Moved, i64, i64); 5] = [
        ("warning_needs_response", &[], 0, 0),
        ("needs_response", &[("txn_1", -21)], 1_000, 0),
        ("won", &[("txn_1", -21), ("txn_2", 21)], 1_000, 1_000),
        // The bank has appealed, and the money goes once more.
        ("appeal_under_review", &[("txn_1", -21), ("txn_2", 21), ("txn_3", -21)], 2_000, 1_000),
        ("lost", &[("txn_1", -21), ("txn_2", 21), ("txn_3", -21)], 2_000, 1_000),
    ];
    for (status, moved, gone, back) in steps {
        let d = dispute(status, moved);
        {
            let mut w = stripe.world();
            w.disputes = vec![d.clone()];
            w.intents.get_mut(&intent).unwrap()["latest_charge"]["disputed"] = json!(true);
        }
        for _ in 0..2 {
            p.hear(&message("charge.dispute.updated", &d)).await;
        }
        let sum = |k| p.book.sum(k, State::Succeeded);
        assert_eq!((sum(Kind::Chargeback), sum(Kind::ChargebackReversal), sum(Kind::Capture)), (gone, back, 1_000), "{status}");
    }
    assert!(p.book.rows.iter().any(|r| r.kind == Kind::Chargeback && r.note.contains("fraudulent")));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_holds_money_and_takes_a_part() {
    let (stripe, shop) = Stripe::shop(json!({ "capture": "later" })).await;
    let held = async |minor: i64| {
        let mut p = shop.order(minor, "UAH");
        let id = session(&p.start().await.unwrap());
        // Too early: there is nothing to take, and the shop hears that and not silence.
        let early = format!("early-{id}");
        p.capture(minor, &early).await.unwrap();
        assert_eq!((p.book.of(&early).state, p.book.money()), (State::Failed, (0, 0, 0)));
        let intent = stripe.world().pay(&id);
        p.fetch().await.unwrap();
        assert_eq!((p.book.money(), p.book.closed), ((minor, 0, 0), true));
        (p, id, intent)
    };

    // The answer is lost, and it is asked again.
    let (mut p, _, intent) = held(1_000).await;
    assert!(refused(p.capture(1_001, "much").await).contains("greater"));
    stripe.snag("capture", Snag::After);
    unclear(p.capture(600, "a").await);
    // The message is quicker than the answer, and it already knows whose capture this is.
    let taken = message("payment_intent.succeeded", &stripe.world().intents[&intent]);
    p.hear(&taken).await;
    assert_eq!((p.book.money(), p.book.of("a").state), ((600, 600, 0), State::Succeeded));
    p.capture(600, "a").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("a").state), ((600, 600, 0), State::Succeeded));
    assert_eq!(stripe.world().intents[&intent]["amount_received"], 600);
    // A version of Stripe from before 2025 writes the rest down as a refund. Nobody has paid it, so nobody has got it back.
    stripe.world().refunds.push(json!({
        "id": "re_rest", "amount": 400, "currency": "uah", "status": "succeeded", "reason": "partial_capture", "created": 1, "metadata": {}, "payment_intent": intent
    }));
    p.settled().await;
    p.refund(600, "r").await.unwrap();
    assert_eq!(p.book.money(), (600, 600, 600));

    // The key has been forgotten meanwhile, and the money was taken all the same.
    let (mut p, ..) = held(1_000).await;
    stripe.snag("capture", Snag::After);
    unclear(p.capture(1_000, "b").await);
    stripe.world().kept.clear();
    p.capture(1_000, "b").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("b").state), ((1_000, 1_000, 0), State::Succeeded));

    // The owner has taken another sum in the Dashboard. The shop hears about both.
    let (mut p, _, intent) = held(1_000).await;
    stripe.world().capture(&intent, 300);
    p.capture(800, "c").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("c").state), ((300, 300, 0), State::Failed));
    p.settled().await;

    // Let go, twice.
    let (mut p, _, intent) = held(1_000).await;
    stripe.snag("cancel", Snag::After);
    unclear(p.void().await);
    p.void().await.unwrap();
    assert_eq!((p.book.money(), stripe.world().intents[&intent]["status"].as_str()), ((0, 0, 0), Some("canceled")));
    p.capture(1_000, "d").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("d").state), ((0, 0, 0), State::Failed));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_page_is_closed_or_it_has_been_paid() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    let mut p = shop.order(1_000, "UAH");
    let id = session(&p.start().await.unwrap());
    stripe.snag("expire", Snag::After);
    unclear(p.void().await);
    p.void().await.unwrap();
    assert!(p.book.closed && p.book.rows.is_empty());
    assert_eq!(stripe.world().sessions[&id]["status"], "expired");

    // Paid at the very moment when it was being closed, and a second before that.
    for closing in [true, false] {
        let mut p = shop.order(1_000, "UAH");
        let id = session(&p.start().await.unwrap());
        if closing {
            stripe.world().pays_while_closing = true;
        } else {
            stripe.world().pay(&id);
        }
        p.void().await.unwrap();
        assert_eq!((p.book.money(), p.book.closed), ((0, 1_000, 0), true));
    }

    // Nobody has ever heard the address of this page.
    let mut p = shop.order(1_000, "UAH");
    p.void().await.unwrap();
    assert!(p.book.closed && p.book.test);
}
/// The shop closes a page, and does not know that the money is held since a second ago.
#[tokio::test(flavor = "multi_thread")]
async fn stripe_money_that_nobody_knows_of_is_not_let_go() {
    let (stripe, shop) = Stripe::shop(json!({ "capture": "later" })).await;
    for closing in [true, false] {
        let mut p = shop.order(1_000, "UAH");
        let id = session(&p.start().await.unwrap());
        if closing {
            stripe.world().pays_while_closing = true;
        } else {
            stripe.world().pay(&id);
        }
        p.close().await.unwrap();
        assert_eq!((p.book.money(), p.book.closed), ((1_000, 0, 0), true), "{closing}");
        p.void().await.unwrap();
        assert_eq!(p.book.money(), (0, 0, 0), "{closing}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_sums_are_right_in_every_currency() {
    let (stripe, shop) = Stripe::shop(json!({})).await;
    for (currency, min) in [("UAH", None), ("USD", Some(50)), ("GBP", Some(30)), ("PLN", Some(200)), ("JPY", None), ("KWD", None)] {
        assert_eq!(shop.offers(currency).await.unwrap(), Some(min), "{currency}");
    }
    for currency in ["MGA", "IQD", "LYD", "XXX"] {
        assert_eq!(shop.offers(currency).await.unwrap(), None, "{currency}");
        refused(shop.order(1_000, currency).start().await);
    }
    for (minor, currency, sent) in
        [(500, "JPY", 500), (500, "ISK", 50_000), (500, "UGX", 50_000), (1_230, "KWD", 1_230), (1_230, "UAH", 1_230)]
    {
        let mut p = shop.order(minor, currency);
        let id = session(&p.start().await.unwrap());
        assert_eq!(stripe.world().sessions[&id]["amount_total"], sent, "{currency}");
        stripe.world().pay(&id);
        stripe.world().refunds.clear();
        let half = minor / 20 * 10;
        p.refund(half, &format!("half-{id}")).await.unwrap();
        assert_eq!((p.book.money(), stripe.world().returned()), ((0, minor, half), sent * half / minor), "{currency}");
    }
    assert!(refused(shop.order(1_234, "KWD").start().await).contains("last digit"));

    // Whatever the reason, nobody is sent to pay another sum.
    stripe.world().asks_for = Some(99_900);
    let before = stripe.world().sessions.len();
    assert!(refused(shop.order(999, "UAH").start().await).contains("another sum"));
    let w = stripe.world();
    assert_eq!(w.sessions.len(), before + 1);
    assert_eq!(
        w.sessions.values().filter(|s| s["amount_total"] == 99_900).map(|s| s["status"].as_str().unwrap()).collect::<Vec<_>>(),
        ["expired"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stripe_waits_for_its_settings() {
    let stripe = Stripe::default();
    let shop = Shop::bare(STRIPE, "rustcart.stripe", stripe.upstream().await).await;
    assert!(shop.enable().await.unwrap_err().contains("secret key of Stripe is not set"));
    shop.set(json!({ "secret_key": "sk_test_of_somebody_else" })).await;
    assert!(shop.enable().await.unwrap_err().contains("Invalid API Key"));
    shop.set(json!({ "secret_key": "sk_test_right" })).await;
    shop.enable().await.unwrap();
    let health = shop.m.get(shop.id).unwrap().health(&shop.owner, shop.store.to_string()).await.0.unwrap();
    assert!(health.contains("test key") && health.contains("webhook secret is not set"), "{health}");

    // A restricted key is asked at once what it may see. Otherwise the owner would hear of it when somebody has paid.
    shop.set(json!({ "secret_key": "rk_test_right" })).await;
    for (forbidden, missing) in [
        (vec!["checkout"], "may not see Checkout Sessions."),
        (vec!["payment_intents"], "may not see PaymentIntents."),
        (vec!["refunds"], "may not see Charges and Refunds."),
        (vec!["refunds", "disputes"], "may not see Charges and Refunds, Disputes."),
    ] {
        stripe.world().forbidden = forbidden;
        let why = shop.enable().await.unwrap_err();
        assert!(why.contains(missing), "{why}");
    }
    stripe.world().forbidden.clear();
    shop.enable().await.unwrap();
    shop.set(json!({ "secret_key": "sk_test_right" })).await;

    // The key is changed while somebody is paying: the payment of the old account is not forgotten, it waits.
    let mut p = shop.order(1_000, "UAH");
    p.start().await.unwrap();
    shop.set(json!({ "secret_key": "sk_test_of_somebody_else" })).await;
    assert!(matches!(p.fetch().await, Err(Trouble::NotConfigured(_))));
    shop.set(json!({ "secret_key": "sk_test_right" })).await;
    stripe.world().sessions.clear();
    assert!(matches!(p.fetch().await, Err(Trouble::NotConfigured(_))));
    let bad = json!({ "secret_key": "pk_test_public" });
    assert!(shop.m.put_settings(&shop.owner, shop.id, Place::default(), bad.as_object().unwrap().clone(), None).await.is_err());
}

// ---------- LiqPay ----------

mod liqpay {
    use super::*;

    const PUBLIC: &str = "sandbox_i123";
    const PRIVATE: &str = "sandbox_private";

    /// Shops that LiqPay knows.
    const ACCOUNTS: &[(&str, &str)] = &[(PUBLIC, PRIVATE), ("sandbox_i999", "sandbox_another")];
    /// The documentation promises these only in messages.
    const ONLY_TOLD: &[&str] = &["refund_amount", "refund_date_last", "completion_date"];

    #[derive(Default)]
    pub struct World {
        /// By `order_id`. What begins with `_` is the truth, and nobody sees it.
        pub payments: BTreeMap<String, Value>,
        pub snags: VecDeque<(&'static str, Snag)>,
        /// Requests that have come to move money, whatever has become of them.
        pub asked: Vec<String>,
        /// `status` says as much as messages do.
        pub generous: bool,
        /// `status` goes on calling it a hold after the money has been taken.
        pub late: bool,
        /// There is nothing to give back from, so refunds wait for new payments.
        pub broke: bool,
        /// The answer to everything that moves money, and nothing moves.
        pub error: &'static str,
        /// The owner takes the money in the cabinet just before the hold is let go.
        pub takes_at_the_last_moment: bool,
    }
    #[derive(Clone, Default)]
    pub struct LiqPay(Arc<Mutex<World>>);

    impl World {
        /// How much the shop has taken of this payment, and how much has gone back.
        pub fn money(&self, order: &str) -> (i64, i64) {
            let p = &self.payments[order];
            (p["_got"].as_i64().unwrap(), p["_back"].as_i64().unwrap())
        }
        pub fn set(&mut self, order: &str, field: &str, v: Value) {
            self.payments.get_mut(order).unwrap()[field] = v;
        }
        fn no(code: &str) -> Value {
            json!({ "result": "error", "status": "error", "err_code": code, "err_description": format!("опис {code}") })
        }
        /// The customer has filled in the form that the shop has given to the browser.
        pub fn customer(&mut self, step: &Step, status: &str) -> String {
            let Step::Form(to, fields) = step else { panic!("{step:?}") };
            assert_eq!(to, "https://www.liqpay.ua/api/3/checkout");
            let form = open(fields).unwrap();
            let order = form["order_id"].as_str().unwrap().to_string();
            let paid = self.payments.get(&order).is_some_and(|p| !["failure", "error"].contains(&p["status"].as_str().unwrap()));
            assert!(!paid, "order_id_duplicate");
            let sum = hundredths(&form["amount"]);
            let (amount, currency) = (decimal(sum), &form["currency"]);
            let p = json!({
                "result": "ok", "action": form["action"], "status": "", "order_id": order, "public_key": form["public_key"],
                "amount": amount, "amount_debit": amount, "amount_credit": amount, "commission_credit": "0.0",
                "currency": currency, "currency_debit": currency, "currency_credit": currency,
                "payment_id": 2_417_662_437_u64, "create_date": "1767225600000", "end_date": "1767225660000", "_sum": sum, "_got": 0, "_back": 0,
            });
            self.payments.insert(order.clone(), p);
            self.becomes(&order, status);
            order
        }
        pub fn becomes(&mut self, order: &str, status: &str) {
            self.set(order, "status", json!(status));
            if status == "success" {
                self.set(order, "_got", self.payments[order]["_sum"].clone());
            }
        }
        /// As the owner does it in the cabinet, and as we ask for it. Nothing protects from doing it twice.
        pub fn refund(&mut self, order: &str, sum: i64) -> Value {
            let whole = self.payments[order]["_sum"].as_i64().unwrap();
            if self.payments[order]["status"] == "hold_wait" && std::mem::take(&mut self.takes_at_the_last_moment) {
                self.complete(order, whole);
            }
            let p = self.payments.get_mut(order).unwrap();
            let (got, back) = (p["_got"].as_i64().unwrap(), p["_back"].as_i64().unwrap());
            if p["status"] == "hold_wait" && sum == whole {
                // For LiqPay that is a refund like any other.
                (p["status"], p["refund_amount"]) = (json!("reversed"), json!(decimal(sum)));
            } else if sum <= got - back {
                (p["_back"], p["refund_amount"]) = (json!(back + sum), json!(decimal(back + sum)));
                p["refund_date_last"] = json!("1767312000000");
                if back + sum == got {
                    p["status"] = json!("reversed");
                }
            } else {
                return Self::no("payment_err_status");
            }
            json!({ "result": "ok", "action": "pay", "payment_id": p["payment_id"], "status": "reversed", "wait_amount": false })
        }
        pub fn complete(&mut self, order: &str, sum: i64) -> Value {
            let p = self.payments.get_mut(order).unwrap();
            if p["status"] != "hold_wait" || sum > p["_sum"].as_i64().unwrap() {
                return Self::no("err_amount_hold");
            }
            (p["status"], p["_got"], p["completion_date"]) = (json!("success"), json!(sum), json!("1767312000000"));
            (p["amount_debit"], p["amount_credit"]) = (json!(decimal(sum)), json!(decimal(sum)));
            // The answer to this request tells everything.
            self.seen(order, true)
        }
        fn seen(&self, order: &str, everything: bool) -> Value {
            let mut p = self.payments[order].clone();
            if self.late && !everything && p["status"] == "success" {
                p["status"] = json!("hold_wait");
            }
            p.as_object_mut().unwrap().retain(|k, _| !k.starts_with('_') && (everything || !ONLY_TOLD.contains(&k.as_str())));
            p
        }
        fn serve(&mut self, q: &Value) -> Value {
            let order = q["order_id"].as_str().unwrap();
            let action = q["action"].as_str().unwrap();
            if self.payments.get(order).is_none_or(|p| p["public_key"] != q["public_key"]) {
                return Self::no("payment_not_found");
            }
            if action == "status" {
                return self.seen(order, self.generous);
            }
            let sum = hundredths(&q["amount"]);
            if !self.error.is_empty() {
                return Self::no(self.error);
            }
            match action {
                "refund" if self.broke && self.payments[order]["status"] != "hold_wait" => {
                    // It says so at once, although nothing has gone yet.
                    self.set(order, "status", json!("reversed"));
                    json!({ "result": "ok", "action": "pay", "payment_id": "2417662437", "status": "reversed", "wait_amount": "true" })
                }
                "refund" => self.refund(order, sum),
                "hold_completion" => self.complete(order, sum),
                _ => Self::no("err_api_action"),
            }
        }
    }
    impl LiqPay {
        pub fn world(&self) -> MutexGuard<'_, World> {
            self.0.lock().unwrap()
        }
        pub fn snag(&self, action: &'static str, snag: Snag) {
            self.world().snags.push_back((action, snag));
        }
        /// The message about a payment as it is now.
        pub fn news(&self, order: &str) -> Hook {
            callback(&self.world().seen(order, true))
        }
        /// How many requests have come to move money since the last time.
        pub fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.world().asked)
        }
        pub async fn upstream(&self) -> Upstream {
            listen(axum::Router::new().route("/www.liqpay.ua/api/request", axum::routing::post(api)).with_state(self.clone())).await
        }
        pub async fn shop(settings: Value) -> (LiqPay, Shop) {
            let liqpay = LiqPay::default();
            let shop = Shop::bare(LIQPAY, "rustcart.liqpay", liqpay.upstream().await).await;
            let mut all = json!({ "public_key": PUBLIC, "private_key": PRIVATE });
            all.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
            shop.set(all).await;
            shop.enable().await.unwrap();
            (liqpay, shop)
        }
        /// An order that somebody has gone to pay, and what has become of it at once.
        pub async fn order<'a>(&self, shop: &'a Shop, minor: i64, status: &str) -> (Payment<'a>, String) {
            let mut p = shop.order(minor, "UAH");
            let form = p.start().await.unwrap();
            let order = self.world().customer(&form, status);
            p.fetch().await.unwrap();
            (p, order)
        }
    }
    async fn api(Shared(l): Shared<LiqPay>, body: Bytes) -> Response {
        let q = match open(&params(&body)) {
            Ok(q) => q,
            Err(why) => return answer(200, &World::no(why)),
        };
        assert_eq!(q["version"], 7);
        let mut w = l.world();
        let action = q["action"].as_str().unwrap();
        let snag = w.snags.front().filter(|(a, _)| *a == action).map(|x| x.1);
        if snag.is_some() {
            w.snags.pop_front();
        }
        if action != "status" {
            w.asked.push(format!("{action} {}", q["amount"]));
        }
        match snag {
            Some(Snag::Before) => cut(),
            Some(Snag::Says(code)) => answer(code, &json!("<html>")),
            Some(Snag::After | Snag::Breaks) => {
                w.serve(&q);
                cut()
            }
            None => answer(200, &w.serve(&q)),
        }
    }

    fn hundredths(amount: &Value) -> i64 {
        assert!(amount.is_number(), "LiqPay wants a number: {amount}");
        let text = amount.to_string();
        let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
        whole.parse::<i64>().unwrap() * 100 + format!("{part:0<2}").parse::<i64>().unwrap()
    }
    /// It writes sums now as a number and now as a text.
    fn decimal(sum: i64) -> String {
        format!("{}.{:02}", sum / 100, sum % 100)
    }

    /// A message as LiqPay signs it.
    pub fn callback(v: &Value) -> Hook {
        let data = base64(v.to_string().as_bytes());
        let body =
            url::form_urlencoded::Serializer::new(String::new()).append_pair("signature", &sign(&data)).append_pair("data", &data).finish();
        Hook {
            headers: vec![("content-type".into(), "application/x-www-form-urlencoded".into())],
            query: String::new(),
            body: body.into_bytes(),
        }
    }
    pub fn sign(data: &str) -> String {
        signed(PRIVATE, data)
    }
    fn signed(private: &str, data: &str) -> String {
        base64(&sha3_256(format!("{private}{data}{private}").as_bytes()))
    }
    /// Or the code of what is wrong.
    fn open(fields: &Params) -> Result<Value, &'static str> {
        let data = param(fields, "data").unwrap();
        let v: Value = serde_json::from_slice(&unbase64(data)).unwrap();
        let (_, private) = ACCOUNTS.iter().find(|(public, _)| v["public_key"] == *public).ok_or("public_key_not_found")?;
        if param(fields, "signature") == Some(&signed(private, data)) { Ok(v) } else { Err("invalid_signature") }
    }

    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    pub fn base64(bytes: &[u8]) -> String {
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let n = c.iter().fold(0_u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - c.len()));
            for k in 0..4 {
                out.push(if k <= c.len() { ALPHABET[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' });
            }
        }
        out
    }
    fn unbase64(text: &str) -> Vec<u8> {
        let (mut out, mut n, mut bits) = (vec![], 0_u32, 0);
        for c in text.bytes().filter(|c| *c != b'=') {
            n = (n << 6) | ALPHABET.iter().position(|a| *a == c).unwrap() as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((n >> bits) as u8);
            }
        }
        out
    }
    /// Our own, so that the module and its judge do not make the same mistake.
    pub fn sha3_256(data: &[u8]) -> [u8; 32] {
        const ROUND: [u64; 24] = [
            0x1,
            0x8082,
            0x8000_0000_0000_808a,
            0x8000_0000_8000_8000,
            0x808b,
            0x8000_0001,
            0x8000_0000_8000_8081,
            0x8000_0000_0000_8009,
            0x8a,
            0x88,
            0x8000_8009,
            0x8000_000a,
            0x8000_808b,
            0x8000_0000_0000_008b,
            0x8000_0000_0000_8089,
            0x8000_0000_0000_8003,
            0x8000_0000_0000_8002,
            0x8000_0000_0000_0080,
            0x800a,
            0x8000_0000_8000_000a,
            0x8000_0000_8000_8081,
            0x8000_0000_0000_8080,
            0x8000_0001,
            0x8000_0000_8000_8008,
        ];
        const TURN: [u32; 24] = [1, 3, 6, 10, 15, 21, 28, 36, 45, 55, 2, 14, 27, 41, 56, 8, 25, 43, 62, 18, 39, 61, 20, 44];
        const PLACE: [usize; 24] = [10, 7, 11, 17, 18, 3, 5, 16, 8, 21, 24, 4, 15, 23, 19, 13, 12, 2, 20, 14, 22, 9, 6, 1];
        const RATE: usize = 136;
        let mut padded = data.to_vec();
        padded.push(6);
        padded.resize(padded.len().next_multiple_of(RATE), 0);
        *padded.last_mut().unwrap() |= 0x80;
        let mut s = [0_u64; 25];
        for block in padded.chunks(RATE) {
            for (lane, b) in s.iter_mut().zip(block.chunks(8)) {
                *lane ^= u64::from_le_bytes(b.try_into().unwrap());
            }
            for round in ROUND {
                let c: [u64; 5] = std::array::from_fn(|x| s[x] ^ s[x + 5] ^ s[x + 10] ^ s[x + 15] ^ s[x + 20]);
                for n in 0..25 {
                    s[n] ^= c[(n + 4) % 5] ^ c[(n + 1) % 5].rotate_left(1);
                }
                let mut t = s[1];
                for (turn, place) in TURN.into_iter().zip(PLACE) {
                    t = std::mem::replace(&mut s[place], t.rotate_left(turn));
                }
                for row in s.chunks_mut(5) {
                    let r: [u64; 5] = row.try_into().unwrap();
                    for x in 0..5 {
                        row[x] = r[x] ^ (!r[(x + 1) % 5] & r[(x + 2) % 5]);
                    }
                }
                s[0] ^= round;
            }
        }
        let mut out = [0; 32];
        out.chunks_mut(8).zip(s).for_each(|(o, lane)| o.copy_from_slice(&lane.to_le_bytes()));
        out
    }
}
use liqpay::{LiqPay, callback};

#[test]
fn liqpay_signs_as_in_its_documentation() {
    let key = "a4825234f4bae72a0be04eafe9e8e2bada209255";
    let data = "eyJwdWJsaWNfa2V5IjoiaTAwMDAwMDAwIiwidmVyc2lvbiI6NywiYWN0aW9uIjoicGF5IiwiYW1vdW50IjoiMyIsImN1cnJlbmN5IjoiVUFIIiwiZGVzY3JpcHRpb24iOiJ0ZXN0Iiwib3JkZXJfaWQiOiIwMDAwMDEifQ==";
    let signature = liqpay::base64(&liqpay::sha3_256(format!("{key}{data}{key}").as_bytes()));
    assert_eq!(signature, "0adgJ8F2Ds5HCVkcz4AlmdLMRoIJf7IxsL3QmeFRz/s=");
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_takes_the_money_once() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    assert_eq!(shop.offers("UAH").await.unwrap(), Some(None));
    assert_eq!(shop.offers("PLN").await.unwrap(), None);
    refused(shop.order(100, "PLN").start().await);

    let mut p = shop.order(734, "UAH");
    let form = p.start().await.unwrap();
    assert_eq!(p.start().await.unwrap(), form, "the same order gives the same form");
    // They look at the page of LiqPay and come back.
    p.fetch().await.unwrap();
    p.void().await.unwrap();
    assert!(p.book.rows.is_empty() && !p.book.closed && p.book.test, "they can still pay until the form expires");

    let order = liqpay.world().customer(&form, "processing");
    assert_eq!(order, p.known.id.to_string());
    let early = liqpay.news(&order);
    p.hear(&early).await;
    assert_eq!((p.book.sum(Kind::Capture, State::Pending), p.book.closed), (734, false));
    liqpay.world().becomes(&order, "success");
    let paid = liqpay.news(&order);
    // Twice, in the wrong order, and as JSON.
    let data = param(&params(&paid.body), "data").unwrap().to_string();
    let as_json = json!({ "data": data, "signature": liqpay::sign(&data) }).to_string().into_bytes();
    for hook in [&paid, &early, &paid, &Hook { body: as_json, ..Hook::default() }] {
        p.hear(hook).await;
        assert_eq!((p.book.money(), p.book.closed, p.book.rows.len()), ((0, 734, 0), true, 1));
    }
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_every_status_says_where_the_money_is() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    let (paid, coming, failed, nothing) = ((734, 0, true), (0, 734, false), (0, 0, true), (0, 0, false));
    let paying = [
        "3ds_verify",
        "captcha_verify",
        "cvv_verify",
        "ivr_verify",
        "mp_verify",
        "otp_verify",
        "p24_verify",
        "password_verify",
        "phone_verify",
        "pin_verify",
        "senderapp_verify",
        "wait_qr",
        "wait_sender",
        "cash_wait",
        "invoice_wait",
        "prepared",
        "try_again",
    ];
    let all = [
        ("success", paid, ""),
        ("wait_compensation", paid, ""),
        ("wait_reserve", paid, ""),
        ("sandbox", paid, ""),
        ("processing", coming, ""),
        ("wait_secure", coming, ""),
        ("wait_accept", coming, "not approved"),
        ("wait_card", coming, "where to send the money"),
        ("wait_lc", coming, "letter of credit"),
        ("invented_tomorrow", coming, "unknown: 'invented_tomorrow'"),
        ("subscribed", coming, "unknown"),
        ("failure", failed, "limit"),
        ("error", failed, "limit"),
    ];
    for (status, expected, note) in all.into_iter().chain(paying.map(|s| (s, nothing, ""))) {
        let mut p = shop.order(734, "UAH");
        let form = p.start().await.unwrap();
        let order = liqpay.world().customer(&form, status);
        liqpay.world().set(&order, "err_code", if expected == failed { json!("limit") } else { json!("") });
        p.fetch().await.unwrap();
        assert_eq!((p.book.money().1, p.book.sum(Kind::Capture, State::Pending), p.book.closed), expected, "{status}");
        assert_eq!(p.book.rows.len(), usize::from(expected != nothing), "{status}");
        assert!(p.book.rows.iter().all(|r| r.note.contains(note) && (note.is_empty() == r.note.is_empty())), "{status}: {:?}", p.book);
        // Whatever it was, money that has come in the end is counted.
        if expected == coming || expected == nothing {
            liqpay.world().becomes(&order, "success");
            p.fetch().await.unwrap();
            assert_eq!((p.book.money(), p.book.rows.len()), ((0, 734, 0), 1), "{status}");
        }
    }
    // It was on its way, and now they have to begin anew. If nobody says so, the shop waits for that money for ever.
    for status in ["try_again", "3ds_verify"] {
        let (mut p, order) = liqpay.order(&shop, 734, "processing").await;
        for lost in 1..3 {
            p.fetch().await.unwrap();
            assert_eq!(p.book.sum(Kind::Capture, State::Pending), 734, "an attempt that has failed does not hide the next one");
            liqpay.world().becomes(&order, status);
            for _ in 0..2 {
                p.fetch().await.unwrap();
                let rows = (p.book.sum(Kind::Capture, State::Failed), p.book.rows.len(), p.book.closed);
                assert_eq!(rows, (734 * lost, lost as usize, false), "{status}");
            }
            liqpay.world().becomes(&order, "processing");
        }
        liqpay.world().becomes(&order, "success");
        p.fetch().await.unwrap();
        assert_eq!((p.book.money(), p.book.rows.len()), ((0, 734, 0), 3), "{status}");
    }
    // A sum that cannot be read is not guessed, and neither is one that is missing.
    let (mut p, order) = liqpay.order(&shop, 734, "prepared").await;
    liqpay.world().becomes(&order, "success");
    for amount in [json!("7.345"), json!("7,34"), Value::Null] {
        liqpay.world().set(&order, "amount", amount);
        unclear(p.fetch().await);
    }
    liqpay.world().set(&order, "amount", json!(7.34));
    liqpay.world().set(&order, "status", Value::Null);
    unclear(p.fetch().await);
    liqpay.world().becomes(&order, "success");
    for snag in [Snag::Before, Snag::Says(502)] {
        liqpay.snag("status", snag);
        unclear(p.fetch().await);
    }
    p.fetch().await.unwrap();
    assert_eq!(p.book.money(), (0, 734, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_never_asks_for_the_same_refund_twice() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    for _ in 0..3 {
        p.refund(100, "a").await.unwrap();
    }
    p.refund(100, "b").await.unwrap();
    assert_eq!(liqpay.asked(), ["refund 1.0", "refund 1.0"], "two of the same sum, and each of them once");
    assert_eq!((p.book.money(), liqpay.world().money(&order)), ((0, 1_000, 200), (1_000, 200)));

    // The money has gone and the answer is lost. `status` says nothing of it, but there will be a message.
    liqpay.snag("refund", Snag::After);
    for _ in 0..3 {
        p.refund(150, "c").await.unwrap();
        assert_eq!(p.book.of("c").state, State::Pending);
    }
    assert!(p.book.of("c").note.contains("cabinet of LiqPay"), "{:?}", p.book);
    p.settled().await;
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((liqpay.asked().len(), p.book.of("c").state), (1, State::Succeeded));
    assert_eq!((p.book.money(), liqpay.world().money(&order)), ((0, 1_000, 350), (1_000, 350)));
    p.settled().await;

    // It has never arrived. The owner has looked there and has done it by hand, and the shop hears of it.
    liqpay.snag("refund", Snag::Before);
    p.refund(50, "d").await.unwrap();
    p.refund(50, "d").await.unwrap();
    assert_eq!((liqpay.asked().len(), p.book.of("d").state), (1, State::Pending));
    liqpay.world().refund(&order, 50);
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.of("d").state, p.book.money()), (State::Succeeded, (0, 1_000, 400)));

    // More than is left: LiqPay is not even asked.
    p.refund(700, "e").await.unwrap();
    assert_eq!((liqpay.asked().len(), p.book.of("e").state, liqpay.world().money(&order).1), (0, State::Failed, 400));
    p.settled().await;

    // Before the refund LiqPay does not answer at all: then nothing is sent, and it is tried again.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.snag("status", Snag::Before);
    unclear(p.refund(300, "a").await);
    assert_eq!(liqpay.asked().len(), 0);
    p.refund(300, "a").await.unwrap();
    assert_eq!((liqpay.asked().len(), liqpay.world().money(&order)), (1, (1_000, 300)));

    // Two workers have got the same job at once.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    p.book.want(Kind::Refund, 400, "twice");
    let one = || shop.m.ask(shop.id, &p.at, &p.known, Ask::Refund { minor: 400, again: false }, "twice");
    let (a, b, c) = tokio::join!(one(), one(), one());
    assert_eq!((liqpay.asked().len(), liqpay.world().money(&order)), (1, (1_000, 400)));
    for r in [a, b, c] {
        p.take(&r.unwrap());
    }
    p.fetch().await.unwrap();
    assert_eq!(p.book.money(), (0, 1_000, 400));

    // If `status` does say how much has gone back, nobody has to wait for a message.
    liqpay.world().generous = true;
    liqpay.snag("refund", Snag::After);
    p.refund(200, "z").await.unwrap();
    assert_eq!((p.book.of("z").state, p.book.money()), (State::Succeeded, (0, 1_000, 600)));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_no_is_a_no_only_if_it_is_clear() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    for (error, state) in [
        ("90", State::Pending),
        ("9868", State::Pending),
        ("9872", State::Pending),
        ("err_look", State::Pending),
        ("payment_processing", State::Pending),
        ("invented_tomorrow", State::Pending),
        ("invalid_signature", State::Failed),
        ("err_access", State::Failed),
        ("err_amount_hold", State::Failed),
        ("9867", State::Failed),
        ("payment_err_status", State::Failed),
    ] {
        let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
        liqpay.world().error = error;
        p.refund(300, "a").await.unwrap();
        p.refund(300, "a").await.unwrap();
        assert_eq!((liqpay.asked().len(), p.book.of("a").state), (1, state), "{error}");
        assert!(p.book.of("a").note.contains(&format!("опис {error}")), "{:?}", p.book);
        p.settled().await;
        liqpay.world().error = "";
        if state == State::Failed {
            // Nothing has gone, so it can be tried again under another key.
            p.refund(1_000, "b").await.unwrap();
        } else {
            // It has gone after all.
            liqpay.world().refund(&order, 300);
            p.hear(&liqpay.news(&order)).await;
            assert_eq!(p.book.of("a").state, State::Succeeded, "{error}");
        }
        assert_eq!(p.book.money().2, liqpay.world().money(&order).1, "{error}");
        liqpay.asked();
    }

    // The shop has no money there, so LiqPay will do it some day. It calls the payment returned at once, and that is not true yet.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.world().broke = true;
    p.refund(300, "a").await.unwrap();
    for _ in 0..2 {
        p.fetch().await.unwrap();
        p.hear(&liqpay.news(&order)).await;
        p.refund(300, "a").await.unwrap();
        assert_eq!((p.book.of("a").state, p.book.money()), (State::Pending, (0, 1_000, 0)));
    }
    assert!(liqpay.asked().len() == 1 && p.book.of("a").note.contains("new payments"), "{:?}", p.book);
    liqpay.world().broke = false;
    liqpay.world().refund(&order, 300);
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.of("a").state, p.book.money()), (State::Succeeded, (0, 1_000, 300)));
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_listens_to_a_person_who_has_looked_there() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    // It has never arrived, a person says so, and it is asked for again. All of it, so both of them would not fit.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.snag("refund", Snag::Before);
    p.refund(1_000, "a").await.unwrap();
    p.book.settle("a", false);
    p.refund(1_000, "b").await.unwrap();
    assert_eq!((p.book.of("b").state, p.book.money(), liqpay.world().money(&order)), (State::Succeeded, (0, 1_000, 1_000), (1_000, 1_000)));
    p.hear(&liqpay.news(&order)).await;
    p.settled().await;
    assert_eq!((liqpay.asked().len(), p.book.of("a").state), (2, State::Failed));

    // The person was wrong: it had arrived, and there is not enough for the second one. LiqPay says no, and then the truth.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.snag("refund", Snag::After);
    p.refund(600, "a").await.unwrap();
    p.book.settle("a", false);
    p.refund(600, "b").await.unwrap();
    assert_eq!((p.book.of("b").state, p.book.money().2, liqpay.world().money(&order).1), (State::Failed, 0, 600));
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.of("a").state, p.book.money().2), (State::Succeeded, 600));
    p.settled().await;

    // Or there was enough, and the customer has got both. The shop has to know how much, whatever anybody has said.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.snag("refund", Snag::After);
    p.refund(500, "a").await.unwrap();
    p.book.settle("a", false);
    liqpay.snag("refund", Snag::After);
    p.refund(500, "b").await.unwrap();
    // This one fits beside the first one, so the module has no reason to think that it was given up, and that is no harm.
    assert_eq!(p.book.of("b").state, State::Pending);
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.money().2, liqpay.world().money(&order).1), (1_000, 1_000));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_refunds_of_the_cabinet_are_counted_once() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    // A part, then another, then ours, then all the rest. Old messages come once more in the end.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    let mut old = vec![liqpay.news(&order)];
    for total in [100, 200] {
        liqpay.world().refund(&order, 100);
        old.push(liqpay.news(&order));
        p.hear(old.last().unwrap()).await;
        p.hear(old.last().unwrap()).await;
        p.fetch().await.unwrap();
        assert_eq!(p.book.money(), (0, 1_000, total));
    }
    p.refund(300, "a").await.unwrap();
    liqpay.world().refund(&order, 500);
    p.hear(&liqpay.news(&order)).await;
    for hook in &old {
        p.hear(hook).await;
    }
    assert_eq!((p.book.money(), p.book.rows.len()), ((0, 1_000, 1_000), 5));
    p.settled().await;

    // The message is lost, and `status` says only that something is back. Nobody knows how much, and the owner hears that.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    liqpay.world().refund(&order, 400);
    liqpay.world().becomes(&order, "reversed");
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.sum(Kind::Refund, State::Pending)), ((0, 1_000, 0), 1_000));
    assert!(p.book.rows.last().unwrap().note.contains("not how much"), "{:?}", p.book);
    p.settled().await;
    // Somebody presses the button here. Nothing is sent: that could be more than is left.
    liqpay.asked();
    p.refund(1_000, "b").await.unwrap();
    assert_eq!((liqpay.asked().len(), p.book.of("b").state), (0, State::Failed));
    assert!(p.book.of("b").note.contains("not how much"));
    // At last there is a sum.
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.money(), p.book.sum(Kind::Refund, State::Pending)), ((0, 1_000, 400), 0));
    p.settled().await;

    // After a part of ours the same word is no wonder, and nobody claims the rest.
    let (mut p, order) = liqpay.order(&shop, 1_000, "success").await;
    p.refund(300, "c").await.unwrap();
    liqpay.world().becomes(&order, "reversed");
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.rows.len()), ((0, 1_000, 300), 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_holds_money_and_takes_it() {
    let (liqpay, shop) = LiqPay::shop(json!({ "capture": "later" })).await;
    let held = async || {
        let (p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
        assert_eq!((p.book.money(), p.book.closed), ((1_000, 0, 0), true));
        (p, order)
    };
    let all = ((1_000, 1_000, 0), (1_000, 0));

    let (mut p, order) = held().await;
    refused(p.capture(1_001, "much").await);
    liqpay.snag("hold_completion", Snag::Before);
    unclear(p.capture(1_000, "a").await);
    liqpay.snag("hold_completion", Snag::After);
    liqpay.snag("status", Snag::Before);
    unclear(p.capture(1_000, "a").await);
    // The message is quicker than the next question, and it already knows whose capture this is.
    p.hear(&liqpay.news(&order)).await;
    assert_eq!(((p.book.money(), liqpay.world().money(&order)), p.book.of("a").state), (all, State::Succeeded));
    p.capture(1_000, "a").await.unwrap();
    p.settled().await;
    // The owner gives it back in the cabinet. That is a refund and not a hold that was let go, although LiqPay calls them the same.
    liqpay.world().refund(&order, 1_000);
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.sum(Kind::Void, State::Succeeded)), ((1_000, 1_000, 0), 0));
    assert_eq!(p.book.sum(Kind::Refund, State::Pending), 1_000);
    p.hear(&liqpay.news(&order)).await;
    assert_eq!(p.book.money(), (1_000, 1_000, 1_000));
    p.settled().await;

    // The same, but the answer has come at once, or the owner has taken it in the cabinet.
    for ours in [true, false] {
        let (mut p, order) = held().await;
        if ours {
            p.capture(1_000, "b").await.unwrap();
            assert_eq!((p.book.of("b").state, p.book.rows.len()), (State::Succeeded, 2));
        } else {
            liqpay.world().complete(&order, 1_000);
            p.fetch().await.unwrap();
        }
        assert_eq!((p.book.money(), liqpay.world().money(&order)), all);
        liqpay.world().refund(&order, 1_000);
        p.fetch().await.unwrap();
        p.hear(&liqpay.news(&order)).await;
        assert_eq!((p.book.money(), p.book.sum(Kind::Void, State::Succeeded)), ((1_000, 1_000, 1_000), 0), "{ours}");
    }
    // LiqPay has answered that it is done, and its `status` is late. The answer is all that we have, and it is enough: the money
    // is ours, and the hold is not "let go" any more.
    let (mut p, order) = held().await;
    liqpay.world().late = true;
    p.capture(1_000, "c").await.unwrap();
    p.fetch().await.unwrap();
    liqpay.asked();
    p.void().await.unwrap();
    p.capture(1_000, "c").await.unwrap();
    assert_eq!((liqpay.asked().len(), p.book.of("c").state), (0, State::Succeeded));
    assert_eq!((p.book.money(), liqpay.world().money(&order)), all);
    // Nobody has ever seen it called a payment, and then the owner gives it back.
    liqpay.world().refund(&order, 1_000);
    liqpay.world().late = false;
    p.fetch().await.unwrap();
    assert_eq!((p.book.sum(Kind::Void, State::Succeeded), p.book.sum(Kind::Refund, State::Pending)), (0, 1_000));
    p.hear(&liqpay.news(&order)).await;
    assert_eq!(p.book.money(), (1_000, 1_000, 1_000));

    // Taken and given back there while nobody was looking: only the message says that it was ever taken.
    let (mut p, order) = held().await;
    liqpay.world().complete(&order, 1_000);
    liqpay.world().refund(&order, 1_000);
    p.hear(&liqpay.news(&order)).await;
    assert_eq!((p.book.money(), p.book.sum(Kind::Void, State::Succeeded)), ((1_000, 1_000, 1_000), 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_part_of_a_hold_is_not_guessed() {
    let (liqpay, shop) = LiqPay::shop(json!({ "capture": "later" })).await;
    // The owner has taken a part in the cabinet, and `amount` goes on naming all of it. The shop asks for all of it too late.
    let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
    liqpay.world().complete(&order, 600);
    p.capture(1_000, "a").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("a").state, liqpay.world().money(&order)), ((600, 600, 0), State::Failed, (600, 0)));
    p.settled().await;
    p.refund(601, "much").await.unwrap();
    p.refund(600, "b").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("much").state, liqpay.world().money(&order)), ((600, 600, 600), State::Failed, (600, 600)));

    // We have asked for a part, the answer is lost, and LiqPay names the old sum everywhere.
    let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
    liqpay.snag("hold_completion", Snag::After);
    liqpay.snag("status", Snag::Before);
    unclear(p.capture(600, "a").await);
    for field in ["amount_debit", "amount_credit"] {
        liqpay.world().set(&order, field, json!("10.00"));
    }
    p.capture(600, "a").await.unwrap();
    assert_eq!((p.book.money(), p.book.of("a").state, p.book.of("a").minor), ((1_000, 0, 0), State::Pending, 600));
    assert!(p.book.of("a").note.contains("different sums"), "{:?}", p.book);
    p.settled().await;

    // It contradicts itself, and then it does not any more.
    let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
    liqpay.world().complete(&order, 600);
    liqpay.world().set(&order, "amount_debit", json!("10.00"));
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.sum(Kind::Capture, State::Pending)), ((1_000, 0, 0), 600));
    liqpay.world().set(&order, "amount_debit", json!("6.00"));
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), p.book.sum(Kind::Capture, State::Pending)), ((600, 600, 0), 0));
    p.settled().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_lets_a_hold_go_and_says_what_has_become_of_it() {
    let (liqpay, shop) = LiqPay::shop(json!({ "capture": "later" })).await;
    for generous in [false, true] {
        liqpay.world().generous = generous;
        // The shop does not know of it yet, so it is told and not let go.
        let (mut p, _) = liqpay.order(&shop, 1_000, "hold_wait").await;
        liqpay.asked();
        p.close().await.unwrap();
        assert_eq!((p.book.money(), liqpay.asked().contains(&"refund".to_string())), ((1_000, 0, 0), false));
        // A clear no before it does not make it paid.
        let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
        liqpay.world().error = "err_access";
        assert!(refused(p.capture(1_000, "a").await).contains("err_access"));
        unclear(p.void().await);
        liqpay.world().error = "";
        liqpay.snag("refund", Snag::Before);
        unclear(p.void().await);
        // It may still be on its way, so nobody takes the money meanwhile.
        liqpay.asked();
        unclear(p.capture(1_000, "b").await);
        assert_eq!(liqpay.asked().len(), 0);
        liqpay.snag("refund", Snag::After);
        p.void().await.unwrap();
        p.void().await.unwrap();
        p.hear(&liqpay.news(&order)).await;
        // `refund_amount` names all of it here too, and yet nothing was ever paid.
        assert_eq!((p.book.money(), liqpay.world().money(&order)), ((0, 0, 0), (0, 0)), "{generous}");
        assert_eq!((p.book.sum(Kind::Void, State::Succeeded), p.book.sum(Kind::Refund, State::Pending)), (1_000, 0));
        p.capture(1_000, "b").await.unwrap();
        assert_eq!((p.book.money(), p.book.of("b").state), ((0, 0, 0), State::Failed));
        p.settled().await;

        // The owner has taken it in the cabinet at the last moment, so what has gone back was not a hold any more.
        let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
        liqpay.world().takes_at_the_last_moment = true;
        p.void().await.unwrap();
        assert_eq!(liqpay.world().money(&order), (1_000, 1_000));
        if !generous {
            // Here LiqPay has not said yet that it was taken. Either way the customer has the money, and the shop does not.
            assert_eq!(p.book.money(), (0, 0, 0));
            p.hear(&liqpay.news(&order)).await;
        }
        assert_eq!((p.book.money().1, p.book.money().2), (1_000, 1_000), "{generous}");
        p.settled().await;
    }

    // Taken a moment before: it is not given back, the shop is told.
    let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
    liqpay.world().complete(&order, 1_000);
    p.void().await.unwrap();
    assert_eq!((p.book.money(), liqpay.world().money(&order)), ((1_000, 1_000, 0), (1_000, 0)));

    // Our own request to take it may still be on its way. Then the hold is not let go: it could be a payment already.
    let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
    liqpay.snag("hold_completion", Snag::Before);
    unclear(p.capture(1_000, "a").await);
    liqpay.asked();
    unclear(p.void().await);
    assert_eq!(liqpay.asked().len(), 0);
    p.capture(1_000, "a").await.unwrap();
    p.void().await.unwrap();
    assert_eq!((p.book.money(), liqpay.world().money(&order)), ((1_000, 1_000, 0), (1_000, 0)));

    // And both at once: one of them is first, and the other one does nothing.
    for _ in 0..8 {
        let (mut p, order) = liqpay.order(&shop, 1_000, "hold_wait").await;
        p.book.want(Kind::Capture, 1_000, "a");
        let ask = |ask, key| shop.m.ask(shop.id, &p.at, &p.known, ask, key);
        let (taken, gone) = tokio::join!(ask(Ask::Capture { minor: 1_000, again: false }, "a"), ask(Ask::Void { release: true }, "close"));
        for r in [taken, gone].into_iter().flatten() {
            p.take(&r);
        }
        let (got, back) = liqpay.world().money(&order);
        assert!(back == 0 && p.book.money().1 == got && p.book.money().2 == 0, "{got} {back} {:?}", p.book);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_believes_only_what_is_signed_and_ours() {
    let (liqpay, shop) = LiqPay::shop(json!({})).await;
    let (mut p, order) = liqpay.order(&shop, 1_000, "failure").await;
    let good = liqpay.news(&order);
    let lie = json!({ "order_id": order, "status": "success", "amount": 10, "currency": "UAH", "refund_amount": 5 });
    let data = liqpay::base64(lie.to_string().as_bytes());
    let form = |signature: &str| {
        url::form_urlencoded::Serializer::new(String::new()).append_pair("data", &data).append_pair("signature", signature).finish()
    };
    let real = liqpay::sign(&data);
    for body in [form(""), form("AAAA"), form(&real[1..]), form(&real.to_lowercase()), "data=".into(), String::new(), "{}".into()] {
        refused(shop.receive(&Hook { body: body.into_bytes(), ..good.clone() }).await);
    }
    // Signed, but LiqPay itself says something else now.
    p.hear(&Hook { body: form(&real).into_bytes(), ..good }).await;
    assert_eq!((p.book.money(), p.book.closed), ((0, 0, 0), true));

    // The same account sells something else too, or LiqPay has sent something new.
    for v in [
        json!({ "order_id": "000001", "status": "success" }),
        json!({ "status": "success" }),
        json!("?"),
        json!({ "order_id": Uuid::now_v7() }),
    ] {
        assert_eq!(shop.receive(&callback(&v)).await.unwrap(), [], "{v}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn liqpay_waits_for_its_settings() {
    let liqpay = LiqPay::default();
    let shop = Shop::bare(LIQPAY, "rustcart.liqpay", liqpay.upstream().await).await;
    assert!(shop.enable().await.unwrap_err().contains("keys of LiqPay are not set"));
    shop.set(json!({ "public_key": "sandbox_i123", "private_key": "wrong" })).await;
    assert!(shop.enable().await.unwrap_err().contains("invalid_signature"));
    shop.set(json!({ "public_key": "i555", "private_key": "sandbox_private" })).await;
    assert!(shop.enable().await.unwrap_err().contains("public_key_not_found"));
    shop.set(json!({ "public_key": "sandbox_i123" })).await;
    shop.enable().await.unwrap();
    let health = shop.m.get(shop.id).unwrap().health(&shop.owner, shop.store.to_string()).await.0.unwrap();
    assert!(health.contains("test keys"), "{health}");

    // The owner enters the keys of another account while somebody is paying. That one has never heard of the payment, and this
    // must not look as if nobody had paid.
    let mut p = shop.order(1_000, "UAH");
    let form = p.start().await.unwrap();
    let order = liqpay.world().customer(&form, "success");
    shop.set(json!({ "public_key": "sandbox_i999", "private_key": "sandbox_another" })).await;
    shop.enable().await.unwrap();
    for said in [p.fetch().await, p.void().await, p.refund(100, "a").await, p.capture(100, "b").await] {
        let Err(Trouble::NotConfigured(why)) = said else { panic!("{said:?}") };
        assert!(why.contains("sandbox_i123") && why.contains("sandbox_i999"), "{why}");
    }
    p.book = Book::default();
    shop.set(json!({ "public_key": "sandbox_i123", "private_key": "sandbox_private" })).await;
    p.fetch().await.unwrap();
    assert_eq!((p.book.money(), liqpay.asked().len()), ((0, 1_000, 0), 0));

    // The same keys, and LiqPay does not know a payment that the shop knows: a refund waits and is not written off.
    let kept = liqpay.world().payments.remove(&order).unwrap();
    assert!(matches!(p.refund(100, "a").await, Err(Trouble::NotConfigured(_))));
    liqpay.world().payments.insert(order, kept);
    p.refund(100, "a").await.unwrap();
    assert_eq!(p.book.money(), (0, 1_000, 100));

    // Nothing secret is in the log.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let leaked: i64 =
        sqlx::query_scalar("select count(*) from module_log where message || coalesce(fields::text, '') like '%sandbox_private%'")
            .fetch_one(&shop.t.db.pool)
            .await
            .unwrap();
    assert_eq!(leaked, 0);
}
