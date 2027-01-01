//! What happens to money when several things go wrong at once, or a person and a bank say different things.

#![allow(clippy::unwrap_used)]

#[path = "shop/sales.rs"]
mod sales;
mod shop;
#[path = "shop/till.rs"]
mod till;

use rc_app::order::payment::*;
use rc_app::order::{self, CancelOrder, OrderFilter};
use sales::*;
use serde_json::json;
use shop::bank::Fault;
use shop::{Shop, code};
use till::*;
use uuid::Uuid;

impl Shop {
    /// What the shop has asked for, and nobody has answered yet.
    async fn asked(&self, id: Uuid) -> Uuid {
        let o = self.order(id).await;
        o.payments.iter().flat_map(|p| &p.operations).find(|x| x.can_settle).expect("something is not clear").id
    }
    async fn capture(&self, id: Uuid) -> rc_app::Result<()> {
        self.t.app.execute(&self.owner, &CaptureOrder { id, version: None }).await
    }
    async fn person_says(&self, id: Uuid, transaction: Uuid, done: bool) {
        self.t.app.execute(&self.owner, &SettleOperation { id, transaction, done }).await.unwrap();
    }
    /// What the modules have heard, in the order in which they have.
    async fn events(&self, id: Uuid) -> Vec<String> {
        let heard = "select kind from event_outbox where aggregate_id = $1 order by sequence";
        sqlx::query_scalar(heard).bind(id).fetch_all(&self.t.db.pool).await.unwrap()
    }
    /// Two pages of one order, and both of them wait for a card.
    async fn two_pages(&self, v: Uuid) -> (Uuid, Uuid, Uuid) {
        let id = self.buy(&[(v, "1")], &card()).await;
        let one = self.goes(id).await.unwrap();
        self.later(59);
        let two = self.goes(id).await.unwrap();
        assert_ne!(one, two);
        (id, one, two)
    }
    async fn alarms(&self, id: Uuid) -> usize {
        self.letters(id).await.iter().filter(|l| *l == "attention").count()
    }
}
fn operation(kind: Kind, state: State, minor: i64, reference: &str, key: Option<Uuid>) -> Operation {
    let key = key.map(|k| k.to_string());
    Operation { kind, state, minor, currency: "UAH".into(), reference: reference.into(), key, at: None, note: String::new() }
}

// ---------- One thing, told in two ways ----------

/// The bank has not heard our question, so the owner has taken the money in its account. It tells that without our key.
#[tokio::test]
async fn a_capture_by_hand_is_one_capture() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for told_first in [true, false] {
        let (id, payment) = s.held(v).await;
        s.bank.next(&[Fault::Before]);
        s.capture(id).await.unwrap();
        let asked = s.asked(id).await;
        let taken = || s.bank.with(payment, |a| a.got = a.minor);
        if told_first {
            taken();
            s.take(&s.bank.report(payment)).await;
        } else {
            s.person_says(id, asked, true).await;
            taken();
            s.take(&s.bank.report(payment)).await;
        }
        s.settle().await;
        s.bank.calm();
        let o = s.order(id).await;
        assert_eq!((captured(&o), s.account(payment).got), (18_000, 18_000), "{told_first}");
        assert_eq!((o.state.as_str(), o.payment_status.as_str(), s.alarms(id).await), ("open", "paid", 0), "{told_first}");
        assert!(o.payments[0].operations.iter().all(|x| x.state != "pending"), "{told_first}: nobody has to be asked any more");
    }
}
/// The same for money that goes back: it is said by a person, and it is told by the bank, in any order.
#[tokio::test]
async fn a_refund_by_hand_is_one_refund() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for told_first in [true, false] {
        let (id, payment) = s.bought(&[(v, "1")]).await;
        *s.bank.forgets.lock().unwrap() = true;
        if told_first {
            s.bank.next(&[Fault::After]);
            s.refund(id, json!({ "amount": "50" })).await.unwrap();
            s.settle().await;
            s.person_says(id, s.asked(id).await, true).await;
        } else {
            // They have not waited for the shop, and have done it in the account of the bank.
            s.refund(id, json!({ "amount": "50" })).await.unwrap();
            s.person_says(id, s.asked(id).await, true).await;
            s.bank.with(payment, |a| a.back.insert("by the owner".into(), 5_000));
            s.hears(payment).await;
        }
        let o = s.order(id).await;
        assert_eq!((captured(&o), s.account(payment).left()), (13_000, 13_000), "{told_first}");
        assert_eq!(o.payments[0].operations.iter().filter(|x| x.kind == "refund").count(), 1, "{told_first}");
        // Another one in the account of the bank is another one.
        s.bank.with(payment, |a| a.back.insert("theirs".into(), 5_000));
        s.hears(payment).await;
        assert_eq!(captured(&s.order(id).await), 8_000);
        *s.bank.forgets.lock().unwrap() = false;
    }
}
/// The bank says at first that it is on its way, and a person says that it is done. Later the bank says so too.
#[tokio::test]
async fn what_is_on_its_way_is_not_another_one() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for kind in [Kind::Capture, Kind::Refund] {
        let taking = kind == Kind::Capture;
        let (id, payment) = if taking { s.held(v).await } else { s.bought(&[(v, "1")]).await };
        if taking {
            s.capture(id).await.unwrap()
        } else {
            s.refund(id, json!({ "amount": "50" })).await.unwrap()
        }
        let (asked, sum) = (s.asked(id).await, if taking { 18_000 } else { 5_000 });
        let mut r = s.bank.report(payment);
        r.operations.push(operation(kind, State::Pending, sum, "theirs", None));
        *s.bank.saying.lock().unwrap() = Some(r.clone());
        s.till().look_now(&s.owner, id).await.unwrap();
        if s.order(id).await.payments[0].operations.iter().any(|x| x.id == asked && x.state == "pending") {
            s.person_says(id, asked, true).await;
        }
        r.operations.last_mut().unwrap().state = State::Succeeded;
        s.take(&r).await;
        let o = s.order(id).await;
        assert_eq!((captured(&o), s.alarms(id).await), (if taking { 18_000 } else { 13_000 }, 0), "{kind:?}");
    }
}
/// A refund of ours and one in the account of the bank, of the same sum. A provider may name the newest first.
#[tokio::test]
async fn a_second_refund_of_the_same_sum_is_not_lost() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for (newest_first, together) in [(false, true), (true, true), (true, false)] {
        let (id, payment) = s.bought(&[(v, "1")]).await;
        s.refund(id, json!({ "amount": "50" })).await.unwrap();
        let key = s.asked(id).await;
        s.person_says(id, key, true).await;
        let mut r = s.bank.report(payment);
        r.operations.push(operation(Kind::Refund, State::Succeeded, 5_000, "theirs", None));
        if !together {
            // Theirs is heard first, and looks like ours.
            s.take(&r).await;
        }
        r.operations
            .insert(if newest_first { r.operations.len() } else { 1 }, operation(Kind::Refund, State::Succeeded, 5_000, "ours", Some(key)));
        for _ in 0..2 {
            s.take(&r).await;
        }
        let o = s.order(id).await;
        assert_eq!(captured(&o), 8_000, "{newest_first} {together}");
        assert_eq!(o.payments[0].operations.iter().filter(|x| x.kind == "refund").count(), 2, "{newest_first} {together}");
    }
}
/// A name for the time being, and then the real one.
#[tokio::test]
async fn a_provider_may_call_it_otherwise_later() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    *s.bank.forgets.lock().unwrap() = true;
    s.bank.next(&[Fault::After]);
    s.refund(id, json!({ "amount": "50", "notify": true })).await.unwrap();
    s.settle().await;
    *s.bank.forgets.lock().unwrap() = false;
    s.hears(payment).await;
    let o = s.order(id).await;
    assert_eq!((captured(&o), s.account(payment).left(), o.payments[0].operations.len()), (13_000, 13_000, 2));
    assert_eq!(s.letters(id).await.iter().filter(|l| *l == "refunded").count(), 1, "they wait for the letter that was promised");
}
/// First it is told without our key, and then with it: one operation has got two lines in the journal.
#[tokio::test]
async fn a_key_that_comes_later_joins_two_lines() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    s.refund(id, json!({ "amount": "50" })).await.unwrap();
    let key = s.asked(id).await;
    s.bank.with(payment, |a| a.back.insert(key.to_string(), 5_000));
    for forgets in [true, false] {
        *s.bank.forgets.lock().unwrap() = forgets;
        s.till().look_now(&s.owner, id).await.unwrap();
    }
    assert_eq!(captured(&s.order(id).await), 13_000);
    // And what comes after that is heard.
    s.bank.with(payment, |a| a.disputed = a.left());
    s.till().look_now(&s.owner, id).await.unwrap();
    s.settle().await;
    let o = s.order(id).await;
    assert_eq!((captured(&o), s.account(payment).left(), o.payments[0].operations.len()), (0, 0, 3));
}
/// A person was wrong, and the bank says so.
#[tokio::test]
async fn the_bank_is_right_about_a_capture_too() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.bank.next(&[Fault::Before]);
    s.capture(id).await.unwrap();
    let key = s.asked(id).await;
    s.person_says(id, key, true).await;
    assert_eq!(s.states(id).await, is("open", "paid"));
    let mut r = s.bank.report(payment);
    r.operations.push(operation(Kind::Capture, State::Failed, 18_000, "refused", Some(key)));
    s.take(&r).await;
    assert_eq!((s.states(id).await, s.alarms(id).await), (is("open", "authorized"), 1));
    s.capture(id).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).got), (is("open", "paid"), 18_000));
}

/// The bank has a name for it already and is still working on it when a person says that it is done. And then it is a no.
#[tokio::test]
async fn the_bank_may_say_no_after_a_person_has_said_yes() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for (keyed, refuses) in [(true, true), (false, true), (true, false)] {
        let (id, payment) = s.held(v).await;
        s.capture(id).await.unwrap();
        let key = s.asked(id).await;
        let mut r = s.bank.report(payment);
        r.operations.push(operation(Kind::Capture, State::Pending, 18_000, "on its way", keyed.then_some(key)));
        *s.bank.saying.lock().unwrap() = Some(r.clone());
        s.till().look_now(&s.owner, id).await.unwrap();
        s.person_says(id, key, true).await;
        assert_eq!(s.states(id).await, is("open", "paid"));
        if refuses {
            r.operations.last_mut().unwrap().state = State::Failed;
            s.take(&r).await;
            assert_eq!(s.states(id).await, is("open", "authorized"), "{keyed}");
        }
        r.operations.push(operation(Kind::Void, State::Succeeded, 18_000, "over", None));
        s.take(&r).await;
        assert_eq!(s.states(id).await, is("open", "unpaid"), "{keyed} {refuses}");
        assert_eq!(s.alarms(id).await, if refuses { 2 } else { 1 }, "one letter about one thing");
    }
}
/// The hold is over, and only then somebody says that the money was taken.
#[tokio::test]
async fn nobody_has_taken_what_is_over() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.capture(id).await.unwrap();
    let key = s.asked(id).await;
    s.bank.with(payment, |a| a.let_go = a.held);
    s.till().look_now(&s.owner, id).await.unwrap();
    let said = SettleOperation { id, transaction: key, done: true };
    assert_eq!(code(s.t.app.execute(&s.owner, &said).await), "settled");
    s.settle().await;
    assert_eq!((s.states(id).await, s.alarms(id).await), (is("open", "unpaid"), 1));
}
/// Ours was refused, and nobody has heard that. The owner has done it in the account of the bank and has said so here. The bank
/// names both.
#[tokio::test]
async fn a_refusal_of_ours_does_not_undo_theirs() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for refusal_first in [true, false] {
        let (id, payment) = s.bought(&[(v, "1")]).await;
        s.refund(id, json!({ "amount": "50" })).await.unwrap();
        let key = s.asked(id).await;
        s.person_says(id, key, true).await;
        let mut r = s.bank.report(payment);
        r.operations.push(operation(Kind::Refund, State::Failed, 5_000, "ours", Some(key)));
        r.operations.push(operation(Kind::Refund, State::Succeeded, 5_000, "theirs", None));
        if !refusal_first {
            r.operations[1..].reverse();
        }
        for _ in 0..2 {
            s.take(&r).await;
            assert_eq!((captured(&s.order(id).await), s.alarms(id).await), (13_000, 0), "{refusal_first}");
        }
    }
}
/// What has been done stays done when it turns out to be ours.
#[tokio::test]
async fn a_line_that_is_done_is_not_lost() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for (state, left) in [(State::Pending, 13_000), (State::Failed, 18_000)] {
        let (id, payment) = s.bought(&[(v, "1")]).await;
        s.refund(id, json!({ "amount": "50" })).await.unwrap();
        let key = s.asked(id).await;
        let mut r = s.bank.report(payment);
        for x in [operation(Kind::Refund, State::Succeeded, 5_000, "re_1", None), operation(Kind::Refund, state, 5_000, "re_1", Some(key))]
        {
            r.operations.truncate(1);
            r.operations.push(x);
            *s.bank.saying.lock().unwrap() = Some(r.clone());
            s.till().look_now(&s.owner, id).await.unwrap();
        }
        let o = s.order(id).await;
        assert_eq!((captured(&o), o.payments[0].operations.len()), (left, 2), "{state:?}");
    }
}
/// Nobody says that the person was wrong, only that the hold is over.
#[tokio::test]
async fn a_hold_that_is_over_has_not_been_taken() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.capture(id).await.unwrap();
    s.person_says(id, s.asked(id).await, true).await;
    s.settle().await;
    for _ in 0..7 {
        s.later(25 * 60);
        s.tick().await;
    }
    assert_eq!(s.states(id).await, is("open", "paid"));
    s.bank.with(payment, |a| a.let_go = a.held);
    s.hears(payment).await;
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    assert!(s.alarms(id).await > 0);
}

// ---------- Money that is only held ----------

/// They have paid and closed the browser, and the bank sends no messages. Money that is held is money too.
#[tokio::test]
async fn a_hold_in_the_last_moment_is_not_let_go() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "5").await;
    for hold in [false, true] {
        let id = s.buy(&[(v, "1")], &card()).await;
        let payment = s.goes(id).await.unwrap();
        for minutes in [3, 11] {
            s.later(minutes);
            s.tick().await;
        }
        if hold {
            s.bank.holds(payment)
        } else {
            assert!(s.bank.pays(payment))
        }
        s.later(50);
        assert_eq!(s.expire().await, 0);
        s.settle().await;
        assert_eq!(s.states(id).await, is("open", if hold { "authorized" } else { "paid" }));
        assert_eq!((s.account(payment).let_go, s.letters(id).await), (0, vec!["placed".to_string(), "new_order".into()]));
    }
}
/// The bank could not be reached for so long that the order was given up. Whoever has paid meanwhile still gets it.
#[tokio::test]
async fn what_was_held_while_nobody_could_ask_brings_the_order_back() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "3").await;
    for (hold, there) in [(false, true), (true, true), (true, false)] {
        let id = s.buy(&[(v, "1")], &card()).await;
        let payment = s.goes(id).await.unwrap();
        for (minutes, cancelled) in [(61, 0), (61, 1)] {
            s.later(minutes);
            s.bank.next(&[Fault::Before]);
            assert_eq!(s.expire().await, cancelled);
        }
        if !there {
            s.stock(v, "0").await;
        }
        if hold {
            s.bank.holds(payment)
        } else {
            assert!(s.bank.pays(payment))
        }
        s.hears(payment).await;
        s.settle().await;
        let (state, left) = (s.states(id).await, s.account(payment).let_go);
        match (hold, there) {
            (false, _) => assert_eq!(state, is("open", "paid")),
            (true, true) => assert_eq!((state, left), (is("open", "authorized"), 0)),
            // There is nothing to send, so nobody keeps their money.
            (true, false) => assert_eq!((state, left), (is("cancelled", "unpaid"), 18_000)),
        }
    }
}
/// Two cards, or the same one twice: one hold is enough, and the other one is let go without frightening anybody.
#[tokio::test]
async fn two_holds_are_not_taken_twice() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, one, two) = s.two_pages(v).await;
    s.bank.holds(one);
    s.bank.holds(two);
    s.hears(two).await;
    s.hears(one).await;
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(one).let_go, s.account(two).let_go), (is("open", "authorized"), 0, 18_000));
    for answer in ["", "nothing_held"] {
        // Pressed twice, before the bank has said anything.
        assert_eq!(s.capture(id).await.map_or_else(|e| e.code().to_string(), |()| String::new()), answer);
    }
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(one).got, s.account(two).got), (is("open", "paid"), 18_000, 0));
    assert_eq!(s.alarms(id).await, 0);
}
/// Whoever has paid on one page cannot pay on the other one, also if the money is only held.
#[tokio::test]
async fn a_hold_closes_the_other_page() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (_, one, two) = s.two_pages(v).await;
    s.bank.holds(two);
    s.hears(two).await;
    s.settle().await;
    assert_eq!((s.account(one).closed, s.account(one).let_go, s.account(two).let_go), (true, 0, 0));
    assert!(!s.bank.pays(one));
}
/// The time is over, and at this very moment their money is held. The page is closed, and the money is not let go.
#[tokio::test]
async fn whoever_pays_while_the_page_is_closed_has_paid() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.later(61);
    *s.bank.at_closing.lock().unwrap() = Some(payment);
    assert_eq!(s.expire().await, 0);
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).let_go, s.alarms(id).await), (is("open", "authorized"), 0, 0));
    // The same when the customer has given the order up: nobody wants that money.
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    *s.bank.at_closing.lock().unwrap() = Some(payment);
    s.cancel(id).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).let_go), (is("cancelled", "unpaid"), 18_000));
}
/// Letting go has failed after the bank has answered the question before it: it is tried again soon, and not in an hour.
#[tokio::test]
async fn letting_go_is_tried_again_soon() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.cancel(id).await.unwrap();
    s.bank.next(&[Fault::None, Fault::Before]);
    s.settle().await;
    let soon = "select count(*) from job where kind = 'core.close_payment' and status = 'queued' and last_error is not null and run_at < now() + interval '5 minutes'";
    assert!(s.account(payment).let_go == 18_000 || s.count(soon).await == 1);
}
/// A part in cash, and the rest is held: it can be packed, and only the rest is taken.
#[tokio::test]
async fn a_part_in_cash_and_the_rest_from_the_card() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.pay(json!({ "amount": "80" }), id).await.unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "authorized"));
    assert_eq!(s.list(&s.owner, OrderFilter::ToShip, "").await.len(), 1);
    s.capture(id).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).got, s.alarms(id).await), (is("open", "paid"), 10_000, 0));
}
/// A part in cash was a mistake, and it has gone back. Everything is taken from the card then, and not a part.
#[tokio::test]
async fn cash_that_has_gone_back_is_not_counted() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.pay(json!({ "amount": "80" }), id).await.unwrap();
    let cash = s.order(id).await.payments.iter().find(|p| p.id != payment).unwrap().id;
    s.refund(id, json!({ "payment": cash, "amount": "80" })).await.unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "authorized"));
    assert_eq!(s.list(&s.owner, OrderFilter::ToShip, "").await.len(), 1);
    s.capture(id).await.unwrap();
    s.settle().await;
    assert_eq!((s.account(payment).got, s.states(id).await, s.alarms(id).await), (18_000, is("open", "paid"), 0));
}
/// A discount in cash is no reason to keep what is held, or to take it back from the card. But cash that was written down by
/// mistake can be written down once more.
#[tokio::test]
async fn a_part_that_has_gone_back_is_a_discount() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.pay(json!({}), id).await.unwrap();
    // The bank does not answer just now.
    sqlx::query("delete from job where kind = 'core.close_payment'").execute(&s.t.db.pool).await.unwrap();
    let cash = s.order(id).await.payments.iter().find(|p| p.id != payment).unwrap().id;
    s.refund(id, json!({ "payment": cash, "amount": "30" })).await.unwrap();
    assert_eq!((s.states(id).await, code(s.capture(id).await)), (is("open", "partially_refunded"), "already_paid"));
    s.later(25 * 60);
    s.tick().await;
    sqlx::query("update job set run_at = now() where kind = 'core.close_payment'").execute(&s.t.db.pool).await.unwrap();
    s.settle().await;
    assert_eq!(s.account(payment).let_go, 18_000);
    s.refund(id, json!({ "payment": cash, "amount": "150" })).await.unwrap();
    s.pay(json!({}), id).await.unwrap();
    assert_eq!(s.states(id).await, is("open", "paid"));
}
/// The module was off for more than a day, and everybody has stopped trying. The owner is told, and the money is let go as soon as
/// the bank answers.
#[tokio::test]
async fn what_nobody_wants_is_let_go_after_a_long_silence() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for cash in [false, true] {
        let (id, payment) = s.held(v).await;
        s.capture(id).await.unwrap();
        sqlx::query("update payment_transaction set asked_at = now() where state = 'pending'").execute(&s.t.db.pool).await.unwrap();
        if cash {
            s.pay(json!({}), id).await.unwrap()
        } else {
            s.cancel(id).await.unwrap()
        }
        let last =
            "update job set attempts = max_attempts - 1 where status = 'queued' and kind in ('core.ask_provider', 'core.close_payment')";
        sqlx::query(last).execute(&s.t.db.pool).await.unwrap();
        s.bank.next(&[Fault::Before, Fault::Before]);
        s.settle().await;
        s.bank.calm();
        assert_eq!((s.account(payment).let_go, s.alarms(id).await), (0, 1), "{cash}");
        for _ in 0..2 {
            s.later(25 * 60);
            s.tick().await;
            sqlx::query("update job set run_at = now() where kind = 'core.close_payment' and status = 'queued'")
                .execute(&s.t.db.pool)
                .await
                .unwrap();
            s.settle().await;
        }
        assert_eq!(s.account(payment).let_go, 18_000, "{cash}");
        assert!(s.order(id).await.payments.iter().flat_map(|p| &p.operations).all(|x| x.state != "pending"), "{cash}");
    }
}
/// The button was pressed, and then the money is not wanted any more: nothing is taken, whether the bank has heard of it or not,
/// and nobody is alarmed.
#[tokio::test]
async fn a_capture_that_nobody_wants_is_called_off() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for (cash, heard) in [(true, false), (true, true), (false, false), (false, true)] {
        let (id, payment) = s.held(v).await;
        s.capture(id).await.unwrap();
        if heard {
            // Maybe: the server has died right after the question.
            let asked = "update payment_transaction set asked_at = now() where state = 'pending'";
            sqlx::query(asked).execute(&s.t.db.pool).await.unwrap();
        }
        if cash {
            s.pay(json!({}), id).await.unwrap()
        } else {
            s.cancel(id).await.unwrap()
        }
        s.settle().await;
        s.settle().await;
        let a = s.account(payment);
        assert_eq!((a.got, a.let_go, s.alarms(id).await), (0, 18_000, 0), "{cash} {heard}");
        assert_eq!(s.states(id).await, if cash { is("open", "paid") } else { is("cancelled", "unpaid") }, "{cash} {heard}");
        assert!(s.order(id).await.payments.iter().flat_map(|p| &p.operations).all(|x| x.state != "pending"), "{cash} {heard}");
    }
}
/// They have brought cash. What was held goes back, however many times the bank has not listened, and is never taken.
#[tokio::test]
async fn cash_instead_of_a_hold() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    // A part of it is no reason to let all of it go.
    s.pay(json!({ "amount": "1" }), id).await.unwrap();
    s.settle().await;
    assert_eq!(s.account(payment).let_go, 0);
    s.pay(json!({}), id).await.unwrap();
    sqlx::query("delete from job where kind = 'core.close_payment'").execute(&s.t.db.pool).await.unwrap();
    assert_eq!(code(s.capture(id).await), "already_paid");
    s.later(25 * 60);
    s.tick().await;
    sqlx::query("update job set run_at = now() where kind = 'core.close_payment'").execute(&s.t.db.pool).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).let_go), (is("open", "paid"), 18_000));
    assert_eq!(s.alarms(id).await, 0, "nobody has to stop packing what is paid");
}
/// The owner cancels while the money is being taken. Their page cannot offer to give it back: there is nothing to give yet.
#[tokio::test]
async fn what_was_taken_for_a_cancelled_order_goes_back_by_itself() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.capture(id).await.unwrap();
    let key = s.asked(id).await;
    s.bank.with(payment, |a| (a.got, _) = (a.minor, a.asked.insert(key.to_string())));
    sqlx::query("update payment_transaction set asked_at = now() where id = $1").bind(key).execute(&s.t.db.pool).await.unwrap();
    s.cancel(id).await.unwrap();
    s.settle().await;
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).left()), (is("cancelled", "refunded"), 0));
}

// ---------- Silence ----------

/// Two weeks are enough: then a person looks. Once, and for a cancelled order too.
#[tokio::test]
async fn silence_of_two_weeks_is_told_to_the_owner() {
    for (cancel, errors) in [(false, false), (true, false), (false, true)] {
        let s = open().await;
        let v = s.thing("Чашка", "100").await;
        let id = if errors {
            // It thinks, and then it does not answer any question.
            let id = s.buy(&[(v, "1")], &card()).await;
            let payment = s.goes(id).await.unwrap();
            s.bank.with(payment, |a| (a.thinks, a.closed) = (true, true));
            s.hears(payment).await;
            id
        } else {
            // The bank says for weeks that the money is on its way back.
            let (id, payment) = s.bought(&[(v, "1")]).await;
            if cancel {
                s.t.app.execute(&s.owner, &CancelOrder { id, refund: true, ..Default::default() }).await.unwrap();
            } else {
                s.refund(id, json!({})).await.unwrap();
            }
            let key = s.asked(id).await;
            let mut r = s.bank.report(payment);
            r.operations.push(operation(Kind::Refund, State::Pending, 18_000, "r1", Some(key)));
            *s.bank.saying.lock().unwrap() = Some(r);
            s.settle().await;
            id
        };
        for _ in 0..25 {
            if errors {
                s.bank.next(&[Fault::Before]);
            }
            s.later(25 * 60);
            s.tick().await;
        }
        let told = s.told(id).await;
        assert_eq!((told.iter().filter(|k| *k == "payment_unclear").count(), s.alarms(id).await), (1, 1), "{cancel} {errors} {told:?}");
    }
}

/// Silence, then answers that say nothing, and then silence once more: one letter.
#[tokio::test]
async fn the_owner_is_told_once() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| (a.thinks, a.closed) = (true, true));
    s.hears(payment).await;
    for day in 0..36 {
        if day < 16 {
            s.bank.next(&[Fault::Before]);
        }
        s.later(25 * 60);
        s.tick().await;
    }
    assert_eq!(s.told(id).await.iter().filter(|k| *k == "payment_unclear").count(), 1);
}

// ---------- Who hears of it ----------

#[tokio::test]
async fn modules_hear_of_an_order_before_its_money() {
    let s = open().await;
    let (v, w) = (s.thing("Чашка", "100").await, s.thing("Ваза", "100").await);
    for (v, there, expected) in [(v, true, vec!["order.placed", "order.paid"]), (w, false, vec![])] {
        s.stock(v, "1").await;
        let id = s.buy(&[(v, "1")], &card()).await;
        let payment = s.goes(id).await.unwrap();
        s.later(61);
        assert_eq!(s.expire().await, 1);
        if !there {
            s.buy(&[(v, "1")], &olena()).await;
        }
        s.bank.with(payment, |a| (a.got, a.closed) = (a.minor, true));
        s.hears(payment).await;
        assert_eq!(s.states(id).await, is(if there { "open" } else { "cancelled" }, "paid"));
        if !there {
            s.refund(id, json!({})).await.unwrap();
            s.settle().await;
        }
        assert_eq!(s.events(id).await, expected, "nobody hears of an order that never was");
    }
}
/// The owner has looked there and says what has become of their own refund. Nobody has to tell them that by mail.
#[tokio::test]
async fn nobody_is_told_their_own_words() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    let mut r = s.bank.report(payment);
    r.operations.push(operation(Kind::Refund, State::Pending, 18_000, "theirs", None));
    s.take(&r).await;
    s.person_says(id, s.asked(id).await, false).await;
    assert_eq!((s.states(id).await, s.alarms(id).await), (is("open", "paid"), 0));
}
/// Somebody presses the button again and again, and the bank remembers its mistake.
#[tokio::test]
async fn pressing_all_the_time_does_not_keep_an_old_payment() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    for _ in 0..4 {
        s.bank.next(&[Fault::Before]);
        assert_eq!(code(s.goes(id).await), "payment_later");
        s.t.clock.advance(jiff::SignedDuration::from_secs(15));
    }
    assert!(s.order(id).await.payments.len() > 1);
    // A customer who looks at the order meanwhile changes nothing in that.
    let shown = order::shown(&s.t.app, id, None).await.unwrap();
    assert!(shown.to_pay);
}
