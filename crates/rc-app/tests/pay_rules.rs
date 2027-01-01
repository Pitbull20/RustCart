//! The limits and the guards of payments: how late, how many times and how long, and what a bank is never asked for.

#![allow(clippy::unwrap_used)]

#[path = "shop/sales.rs"]
mod sales;
mod shop;
#[path = "shop/till.rs"]
mod till;

use jiff::SignedDuration;
use rc_app::order::payment::*;
use rc_app::worker::Worker;
use sales::*;
use serde_json::json;
use shop::bank::{Bank, Fault};
use shop::{Shop, code};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use till::*;
use tokio_util::sync::CancellationToken;

/// The bank, with the requests to open a page written down: only they say for how long a provider is asked to keep one.
struct Spy {
    bank: Arc<Bank>,
    started: Mutex<Vec<Start>>,
}
impl Gateways for Spy {
    fn providers(&self) -> Vec<Provider> {
        self.bank.providers()
    }
    fn offers<'a>(&'a self, provider: &'a str, at: &'a At) -> Answer<'a, BTreeMap<String, Range>> {
        self.bank.offers(provider, at)
    }
    fn start<'a>(&'a self, provider: &'a str, at: &'a At, start: &'a Start) -> Answer<'a, Started> {
        self.started.lock().unwrap().push(start.clone());
        self.bank.start(provider, at, start)
    }
    fn fetch<'a>(&'a self, provider: &'a str, at: &'a At, payment: &'a Known) -> Answer<'a, Report> {
        self.bank.fetch(provider, at, payment)
    }
    fn ask<'a>(&'a self, provider: &'a str, at: &'a At, payment: &'a Known, ask: Ask, key: &'a str) -> Answer<'a, Report> {
        self.bank.ask(provider, at, payment, ask, key)
    }
    fn receive<'a>(&'a self, provider: &'a str, at: &'a At, hook: &'a Hook) -> Answer<'a, Vec<Report>> {
        self.bank.receive(provider, at, hook)
    }
}

/// The worker tries to ask the provider once, however long a pause that job has got. The next pause is longer than any test,
/// so the next attempt is for the next call. `settle` cannot do this: it waits for whatever is to be repeated soon.
async fn asks_once(s: &Shop) {
    let due = "update job set run_at = now() where kind = 'core.ask_provider' and status = 'queued'";
    sqlx::query(due).execute(&s.t.db.pool).await.unwrap();
    let over = "select coalesce(sum(attempts), 0)::bigint from job where kind = 'core.ask_provider' and status <> 'running'";
    let before = s.count(over).await;
    let (stop, app) = (CancellationToken::new(), s.t.app.clone());
    let worker = s.till().register(Worker::new(app, 4, Duration::from_secs(30))).first_pause(Duration::from_secs(3600));
    let run = tokio::spawn(worker.run(stop.clone()));
    let began = Instant::now();
    while s.count(over).await <= before {
        assert!(began.elapsed() < Duration::from_secs(30), "nobody asks the provider");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    stop.cancel();
    run.await.unwrap();
}

// ---------- The customer presses «Pay» ----------

#[tokio::test]
async fn a_day_after_the_order_nobody_begins_to_pay_once_its_time_is_over() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let early = s.buy(&[(v, "1")], &card()).await;
    let late = s.buy(&[(v, "1")], &card()).await;
    // The hour that the order had is long over, and nobody has cancelled it. The day is not over yet.
    s.later(24 * 60 - 1);
    // A refusal, so that the next press is a new payment and not the same page.
    s.bank.next(&[Fault::Refuses]);
    assert_eq!(code(s.goes(early).await), "payment_failed");
    s.later(2);
    // It is more than a day now, but this one has got new time by pressing the button.
    s.goes(early).await.unwrap();
    assert_eq!(code(s.goes(late).await), "too_late");
    let o = s.order(late).await;
    assert_eq!((o.state.as_str(), o.payments.len()), ("open", 1));
}

#[tokio::test]
async fn an_order_has_twenty_attempts_to_be_paid_and_no_more() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    for attempt in 1..=20 {
        s.bank.next(&[Fault::Refuses]);
        assert_eq!(code(s.goes(id).await), "payment_failed", "attempt {attempt}");
        // Otherwise it is the limit on pressing the button that stops them.
        s.later(11);
    }
    assert_eq!(code(s.goes(id).await), "too_many_attempts");
    assert_eq!(s.order(id).await.payments.len(), 20);
}

#[tokio::test]
async fn whoever_presses_pay_at_the_last_minute_has_three_quarters_of_an_hour() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    // The order waits for an hour.
    s.later(59);
    let spy = Arc::new(Spy { bank: s.bank.clone(), started: Mutex::default() });
    let till = Till::new(s.t.app.clone(), spy.clone(), &"https://shop.example/".parse().unwrap());
    till.begin(&s.t.anyone(), id, "https://shop.example/back").await.unwrap();
    let least = s.t.app.now() + SignedDuration::from_mins(45);
    let page = spy.started.lock().unwrap()[0].expires_at;
    assert!(page >= least, "the provider is asked for a page until {page}, and not until {least}");
    let due = s.order(id).await.payment_due_at.unwrap();
    assert!(due >= least, "the order waits until {due}, and not until {least}");
    s.later(30);
    assert_eq!((s.expire().await, s.states(id).await), (0, is("open", "unpaid")));
}

#[tokio::test]
async fn a_page_with_less_than_two_minutes_left_is_not_offered_again() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let first = s.goes(id).await.unwrap();
    // The first page lives as long as the order waits.
    let left = s.order(id).await.payment_due_at.unwrap() - s.t.app.now();
    s.t.clock.advance(left - SignedDuration::from_secs(121));
    assert_eq!(s.goes(id).await.unwrap(), first, "two minutes and a second are enough to pay");
    s.t.clock.advance(SignedDuration::from_secs(2));
    assert_ne!(s.goes(id).await.unwrap(), first, "a second less than two minutes is not");
}

#[tokio::test]
async fn an_order_waits_longer_for_a_new_payment() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    s.bank.next(&[Fault::Refuses]);
    assert_eq!(code(s.goes(id).await), "payment_failed");
    let at_first = s.order(id).await.payment_due_at.unwrap();
    s.later(30);
    s.goes(id).await.unwrap();
    assert!(s.order(id).await.payment_due_at.unwrap() > at_first);
    // Past the time that it had at first, and the new page is still open.
    s.later(31);
    assert_eq!((s.expire().await, s.states(id).await), (0, is("open", "unpaid")));
}

// ---------- The money has come, or nobody says whether it has ----------

#[tokio::test]
async fn paying_on_one_page_closes_the_other_at_the_bank() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    // Money that is only held closes it too: a page that stays open would take the sum once more.
    for held in [false, true] {
        let id = s.buy(&[(v, "1")], &card()).await;
        let first = s.goes(id).await.unwrap();
        s.later(59);
        let second = s.goes(id).await.unwrap();
        assert_ne!(first, second);
        assert!(!s.account(first).closed, "both pages are open");
        if held {
            s.bank.holds(second);
        } else {
            assert!(s.bank.pays(second));
        }
        s.hears(second).await;
        assert!(s.account(first).closed, "held: {held}");
        assert!(!s.bank.pays(first));
    }
}

#[tokio::test]
async fn a_bank_that_does_not_answer_is_waited_for_an_hour_and_no_longer() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    // The hour of the order is over.
    s.later(61);
    // One minute after that, fifty nine, and sixty one.
    for (minutes, cancelled) in [(0, 0), (58, 0), (2, 1)] {
        s.later(minutes);
        s.bank.next(&[Fault::Before]);
        assert_eq!(s.expire().await, cancelled, "{minutes} minutes later");
    }
    assert_eq!(s.states(id).await, is("cancelled", "unpaid"));
    assert!(!s.account(payment).closed, "the bank has never answered");
}

#[tokio::test]
async fn the_owner_hears_that_nobody_knows_after_the_last_attempt_and_not_before() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for (unclear, jobs_given_up) in [("refund_unclear", 1), ("capture_unclear", 2)] {
        let id = if unclear == "refund_unclear" {
            let (id, _) = s.bought(&[(v, "1")]).await;
            s.refund(id, json!({ "amount": "50" })).await.unwrap();
            id
        } else {
            let (id, _) = s.held(v).await;
            s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
            id
        };
        s.bank.next(&[Fault::Before; 16]);
        for attempt in 1..=16 {
            asks_once(&s).await;
            let in_history = s.told(id).await.iter().filter(|k| *k == unclear).count();
            let letters = s.letters(id).await.iter().filter(|l| *l == "attention").count();
            let want = usize::from(attempt == 16);
            assert_eq!((in_history, letters), (want, want), "{unclear}, attempt {attempt}");
        }
        // The sixteenth was the last one indeed.
        let given_up = "select count(*) from job where kind = 'core.ask_provider' and status = 'dead' and attempts = 16";
        assert_eq!(s.count(given_up).await, jobs_given_up);
    }
}

// ---------- The shop ----------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_order_is_read_as_it_was_at_one_moment() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &olena()).await;
    s.pay(json!({}), id).await.unwrap();
    // Cash given back by hand adds one step to the history and one to the version, both in one transaction.
    let o = s.order(id).await;
    let apart = i64::from(o.version) - o.events.len() as i64;
    let done = AtomicBool::new(false);
    let changes = async {
        for _ in 0..200 {
            s.refund(id, json!({ "amount": "0.01" })).await.unwrap();
        }
        done.store(true, Ordering::Relaxed);
    };
    let reads = async || {
        let mut seen = BTreeSet::new();
        while !done.load(Ordering::Relaxed) {
            let o = s.order(id).await;
            assert_eq!(i64::from(o.version) - o.events.len() as i64, apart, "version {} with {} steps", o.version, o.events.len());
            seen.insert(o.version);
        }
        seen
    };
    let ((), a, b, c) = tokio::join!(changes, reads(), reads(), reads());
    // Otherwise nothing has been read between the changes, and nothing has been checked.
    let seen = a.union(&b).chain(&c).collect::<BTreeSet<_>>().len();
    assert!(seen > 20, "only {seen} different versions have been read");
}

#[tokio::test]
async fn a_capture_that_the_bank_has_not_heard_of_goes_away_with_the_order() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    // Cancelling also asks to close the payment. It has not been done yet, so the bank still holds the money and would give it.
    let not_closed_yet = async || {
        let job = "delete from job where kind = 'core.close_payment'";
        assert_eq!(sqlx::query(job).execute(&s.t.db.pool).await.unwrap().rows_affected(), 1);
    };
    let (id, payment) = s.held(v).await;
    s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
    s.cancel(id).await.unwrap();
    not_closed_yet().await;
    s.settle().await;
    let bank = s.account(payment);
    assert_eq!((bank.got, bank.asked.len()), (0, 0), "nothing has been asked of the bank");
    let o = s.order(id).await;
    let capture = o.payments[0].operations.iter().find(|x| x.kind == "capture").unwrap();
    // The money is held still: letting it go is the business of that closing.
    assert_eq!((capture.state.as_str(), s.states(id).await), ("failed", is("cancelled", "authorized")));

    // One that it may have heard of: only the bank knows whether it has taken the money. If so, it goes back, and if not, it is
    // let go instead of being taken.
    for (fault, got, money) in [(Fault::Before, 0, "unpaid"), (Fault::After, 18_000, "refunded")] {
        let (id, payment) = s.held(v).await;
        s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
        s.bank.next(&[fault]);
        asks_once(&s).await;
        s.cancel(id).await.unwrap();
        not_closed_yet().await;
        asks_once(&s).await;
        s.settle().await;
        let bank = s.account(payment);
        assert_eq!((bank.got, bank.left(), bank.let_go), (got, 0, 18_000 - got), "{fault:?}");
        assert_eq!(s.states(id).await, is("cancelled", money), "{fault:?}");
    }
}
