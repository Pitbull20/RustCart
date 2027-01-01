//! Money that a provider takes. Whatever breaks on the way, in the end the shop and the bank say the same, and every order
//! has its goods or has given them back.

#![allow(clippy::unwrap_used)]

#[path = "shop/sales.rs"]
mod sales;
mod shop;
#[path = "shop/till.rs"]
mod till;

use rand::prelude::*;
use rc_app::AppError;
use rc_app::access::Permission;
use rc_app::order::payment::*;
use rc_app::order::{self, CancelOrder, Holder, OrderFilter};
use sales::*;
use serde_json::json;
use shop::bank::{BANK_ID, Fault, message};
use shop::{code, field};
use std::sync::Arc;
use till::*;
use tokio::sync::Notify;
use uuid::Uuid;

// ---------- The usual way ----------

#[tokio::test]
async fn an_order_is_real_when_it_is_paid() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "5").await;
    let token = s.cart(&[(v, "2")]).await;
    let page = s.page(&token, &card()).await;
    let placed = s.press(&token, &card(), &page.seen).await.unwrap();
    let id = placed.order;
    assert!(placed.to_pay);
    // The goods wait, and nobody hears of it.
    let o = s.order(id).await;
    assert!(o.awaits_money && o.payment_due_at.is_some() && s.letters(id).await.is_empty());
    assert_eq!(
        (s.left(v).await, s.count("select count(*) from event_outbox where kind = 'order.placed'").await),
        (("5".into(), "2".into()), 0)
    );
    assert_eq!((s.list(&s.owner, OrderFilter::ToShip, "").await.len(), s.list(&s.owner, OrderFilter::Unpaid, "").await.len()), (0, 1));
    let shown = order::shown(&s.t.app, id, None).await.unwrap();
    assert!(shown.to_pay && shown.waiting && shown.due_at.is_some());

    let payment = s.goes(id).await.unwrap();
    let step = next_step(&s.t.app, id).await.unwrap();
    assert_eq!(step, Some(Next { provider: BANK_ID.into(), step: Step::Go(format!("https://bank.example/{payment}")) }));
    // Going there again is the same payment.
    assert_eq!(s.goes(id).await.unwrap(), payment);
    assert!(s.bank.pays(payment));
    s.hears(payment).await;
    let o = s.order(id).await;
    assert_eq!(
        (o.state.as_str(), o.payment_status.as_str(), o.awaits_money, o.payments[0].state.as_str()),
        ("open", "paid", false, "captured")
    );
    assert_eq!(o.payments[0].captured_minor, 28_000);
    assert_eq!(s.letters(id).await, ["placed", "new_order"], "one letter says both that it is ordered and that it is paid");
    assert_eq!(s.count("select count(*) from event_outbox where kind = 'order.placed'").await, 1);
    let heard = "select string_agg(kind, ' ' order by sequence) from event_outbox where aggregate_id = $1";
    let heard: String = sqlx::query_scalar(heard).bind(id).fetch_one(&s.t.db.pool).await.unwrap();
    assert_eq!(heard, "order.placed order.paid", "modules hear of an order before they hear that it is paid");
    assert_eq!(s.list(&s.owner, OrderFilter::ToShip, "").await.len(), 1);
    assert_eq!(next_step(&s.t.app, id).await.unwrap(), None);
    assert_eq!(code(s.goes(id).await), "nothing_to_pay");
    s.ship(json!({}), id).await.unwrap();
    assert_eq!(s.states(id).await, is("completed", "paid"));
}

/// Nobody writes to a shop on a laptop, and a message may be lost anywhere.
#[tokio::test]
async fn messages_are_not_needed() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (till, id) = (s.till(), s.buy(&[(v, "1")], &card()).await);
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    // The customer comes back, and the page asks by itself. It does not ask all the time.
    till.look(id).await.unwrap();
    assert_eq!(s.states(id).await, is("open", "paid"));

    // Another one closes the browser right after paying.
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    s.later(3);
    s.tick().await;
    assert_eq!(s.states(id).await, is("open", "paid"));
    // And weeks later it is taken back, and nobody tells anything.
    s.bank.with(payment, |a| a.disputed = a.minor);
    s.later(25 * 60);
    s.tick().await;
    assert_eq!((s.states(id).await.1.as_str(), s.letters(id).await.last().unwrap().as_str()), ("unpaid", "attention"));
}

// ---------- What breaks ----------

#[tokio::test]
async fn a_question_without_an_answer_is_asked_again() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for fault in [Fault::Before, Fault::After] {
        // While it begins.
        let id = s.buy(&[(v, "1")], &card()).await;
        s.bank.next(&[fault]);
        assert_eq!(code(s.goes(id).await), "payment_later");
        let payment = s.goes(id).await.unwrap();
        assert_eq!(s.order(id).await.payments.len(), 1, "it is one payment, however many times it is begun");
        // Later it is another one: who knows what that bank remembers, and nobody has got the address of its page.
        let other = s.buy(&[(v, "1")], &card()).await;
        s.bank.next(&[fault]);
        assert_eq!(code(s.goes(other).await), "payment_later");
        s.later(1);
        s.goes(other).await.unwrap();
        let all = s.order(other).await.payments;
        assert_eq!((all.len(), all[0].state.as_str(), all[1].state.as_str()), (2, "failed", "action_required"));
        // While it is being looked at.
        s.bank.pays(payment);
        s.bank.next(&[fault]);
        s.till().look(id).await.unwrap();
        assert_eq!(s.states(id).await, is("open", "unpaid"), "nobody knows, so nothing is said");
        s.later(1);
        s.till().look(id).await.unwrap();
        assert_eq!(s.states(id).await, is("open", "paid"));
        // While it goes back: three times nobody answers, and it is one refund.
        s.bank.next(&[fault, fault, fault]);
        s.refund(id, json!({ "amount": "50", "reason": "Подряпина", "notify": true })).await.unwrap();
        s.settle().await;
        assert_eq!((s.account(payment).back.len(), s.account(payment).left()), (1, 18_000 - 5_000));
        let o = s.order(id).await;
        assert_eq!((o.payment_status.as_str(), captured(&o)), ("partially_refunded", 13_000));
        assert_eq!(s.letters(id).await, ["placed", "new_order", "refunded"]);
    }
}

#[tokio::test]
async fn a_refusal_is_told_at_once_and_can_be_tried_again() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    s.bank.next(&[Fault::Refuses]);
    assert_eq!(code(s.goes(id).await), "payment_failed");
    assert_eq!(s.order(id).await.payments[0].state, "failed");
    let second = s.goes(id).await.unwrap();
    assert_eq!(s.order(id).await.payments.len(), 2);
    // The bank does not like the card, and then likes another one. That is its own business.
    s.bank.with(second, |a| a.declined = 2);
    s.hears(second).await;
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    assert_eq!(s.told(id).await.iter().filter(|k| *k == "payment_failed").count(), 3);
    s.bank.pays(second);
    s.hears(second).await;
    assert_eq!(s.states(id).await, is("open", "paid"));

    // A refund that the bank does not want to make.
    s.bank.next(&[Fault::Refuses]);
    s.refund(id, json!({})).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.letters(id).await.last().unwrap().as_str()), (is("open", "paid"), "attention"));
    s.refund(id, json!({})).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(second).left()), (is("open", "refunded"), 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_thing_told_many_times_is_one_thing() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| (a.thinks, a.closed) = (true, true));
    s.hears(payment).await;
    // The customer has done everything, and the bank thinks: the order is real, and nobody takes its goods away.
    assert_eq!((s.states(id).await, s.letters(id).await), (is("open", "pending"), vec!["placed".to_string(), "new_order".into()]));
    assert!(s.order(id).await.payment_due_at.is_none() && s.list(&s.owner, OrderFilter::ToShip, "").await.is_empty());
    let old = s.bank.report(payment);
    s.bank.with(payment, |a| (a.thinks, a.got) = (false, a.minor));
    let till = s.till();
    let all = futures::future::join_all((0..30).map(|n| {
        let till = &till;
        let s = &s;
        async move { if n % 3 == 0 { till.look_now(&s.owner, id).await } else { s.says(message(payment)).await } }
    }));
    assert!(all.await.into_iter().all(|r| r.is_ok()));
    s.settle().await;
    let o = s.order(id).await;
    assert_eq!((captured(&o), o.payments[0].operations.len()), (18_000, 1));
    assert_eq!(s.told(id).await.iter().filter(|k| *k == "paid").count(), 1);
    assert_eq!(s.letters(id).await, ["placed", "new_order", "paid"]);
    // And what was true yesterday changes nothing today.
    assert_eq!(old.operations[0].state, State::Pending);
    s.bank.with(payment, |a| (a.thinks, a.got) = (true, 0));
    s.hears(payment).await;
    assert_eq!(s.states(id).await, is("open", "paid"));
}

/// The bank may think for days and then say no.
#[tokio::test]
async fn a_bank_that_has_changed_its_mind_leaves_a_day_to_pay() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| (a.thinks, a.closed) = (true, true));
    s.hears(payment).await;
    s.later(3 * 24 * 60);
    assert_eq!(s.expire().await, 0);
    // The same operation has failed now.
    let mut r = s.bank.report(payment);
    r.operations[0].state = State::Failed;
    s.bank.with(payment, |a| a.thinks = false);
    let reports = [r];
    for r in &reports {
        s.take(r).await;
    }
    let o = s.order(id).await;
    assert_eq!((o.payment_status.as_str(), o.payment_due_at.is_some()), ("unpaid", true));
    // So much later they can still pay in another way.
    let second = s.goes(id).await.unwrap();
    assert_ne!(second, payment);
    s.later(25 * 60);
    assert_eq!((s.expire().await, s.left(v).await), (1, ("1".into(), "0".into())));
    assert_eq!(s.letters(id).await, ["placed", "new_order", "cancelled"], "this one they have heard of");
}

#[tokio::test]
async fn strangers_are_not_believed() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    // A forgery.
    s.says(Hook { headers: vec![("signature".into(), "bad".into()), ("cookie".into(), "secret".into())], ..message(payment) })
        .await
        .unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    // Nobody needs it, so it does not take any place.
    assert_eq!(
        s.count("select count(*) from provider_event where state = 'rejected' and headers::text not like '%cookie%' and body = ''").await,
        1
    );
    // A true message, but to the address of another store: the owner of that one has keys of their own.
    let other = s.another_store("other").await;
    let c = SaveHook { provider: BANK_ID.into(), store: other, hook: message(payment) };
    s.t.app.execute(&s.t.anyone(), &c).await.unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    // Nobody listens there.
    for (provider, store) in [("nobody.here", s.store), (BANK_ID, Uuid::now_v7()), (TRIAL, s.store)] {
        let c = SaveHook { provider: provider.into(), store, hook: message(payment) };
        assert!(matches!(s.t.app.execute(&s.t.anyone(), &c).await, Err(AppError::NotFound(_))), "{provider}");
    }
    // Sums that cannot be true.
    for bad in [("UAH", 0), ("UAH", -5), ("USD", 18_000)] {
        let mut r = s.bank.report(payment);
        (r.operations[0].currency, r.operations[0].minor) = (bad.0.into(), bad.1);
        s.take(&r).await;
        assert_eq!(s.states(id).await, is("open", "unpaid"), "{bad:?}");
    }
    s.hears(payment).await;
    assert_eq!(s.states(id).await, is("open", "paid"));
}

/// A criterion of the stage: whatever breaks and whatever people do, the books agree in the end. Everything here is random,
/// and a run that fails says how to repeat it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_books_agree_whatever_happens() {
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or_else(rand::random);
    println!("SEED={seed}");
    let mut dice = rand::rngs::StdRng::seed_from_u64(seed);
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1000").await;
    let mut all: Vec<(Uuid, String)> = Vec::new();
    for n in 0..30 {
        let form = with(|f| (f.payment, f.email) = (Some(CARD), format!("n{n}@example.com")));
        let token = s.cart(&[(v, "1")]).await;
        let seen = s.page(&token, &form).await.seen;
        all.push((s.press(&token, &form, &seen).await.unwrap().order, token));
    }
    for turn in 0..400 {
        let (id, token) = all.choose(&mut dice).unwrap();
        let (id, known) = (*id, s.order(*id).await.payments.last().unwrap().id);
        let known = Some(known).filter(|p| s.bank.accounts.lock().unwrap().contains_key(p));
        if dice.random_bool(0.3) {
            s.bank.next(&[[Fault::Before, Fault::After, Fault::Refuses][dice.random_range(0..3)]]);
        }
        // Whether the shop agrees is its own business: it is asked for everything, in any order.
        match (dice.random_range(0..100), known) {
            (0..22, _) => drop(s.goes(id).await),
            (22..38, Some(p)) => drop(s.bank.pays(p)),
            (38..43, Some(p)) => s.bank.with(p, |a| {
                if !a.closed {
                    (a.held, a.closed) = (a.minor, true);
                }
            }),
            (43..45, Some(p)) => s.bank.with(p, |a| a.declined += u32::from(!a.closed)),
            // It thinks, and then it has thought.
            (45..50, Some(p)) => s.bank.with(p, |a| match (a.thinks, a.closed) {
                (true, _) => {
                    let no = dice.random_bool(0.5);
                    (a.thinks, a.thought_better, a.got) = (false, no, if no { 0 } else { a.minor });
                }
                (false, false) => (a.thinks, a.closed) = (true, true),
                _ => {}
            }),
            (50..62, Some(p)) => s.says(message(p)).await.unwrap(),
            (62..70, _) => s.till().look(id).await.unwrap(),
            (70..73, Some(p)) => s.bank.gives_back(p, dice.random_range(100..9_000)),
            (73, Some(p)) => s.bank.with(p, |a| a.disputed += a.left()),
            (74..84, _) => drop(s.refund(id, json!({ "amount": dice.random_range(1..120).to_string() })).await),
            (84..87, _) => {
                let refund = dice.random_bool(0.5);
                drop(s.t.app.execute(&s.owner, &CancelOrder { id, refund, ..Default::default() }).await);
            }
            (87..92, _) => drop(s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await),
            (92..94, _) => drop(s.t.app.execute(&s.t.anyone(), &ChangeOrder { store: s.store, order: id, token: token.clone() }).await),
            (94..96, _) => drop(s.pay(json!({}), id).await),
            (96.., _) => s.later(dice.random_range(1..4)),
            _ => {}
        }
        if turn % 40 == 0 {
            s.expire().await;
            s.settle().await;
        }
    }
    // The line works again, and the time is over for everybody who has not paid.
    s.bank.calm();
    for a in s.bank.accounts.lock().unwrap().values_mut().filter(|a| a.thinks) {
        (a.thinks, a.got) = (false, a.minor);
    }
    s.settle().await;
    s.later(24 * 60);
    s.expire().await;
    for (id, _) in &all {
        s.till().look_now(&s.owner, *id).await.unwrap();
    }
    s.settle().await;
    // Whoever has heard only now that the bank refuses has one more day.
    s.later(25 * 60);
    s.expire().await;
    s.settle().await;

    let (mut held, mut left) = (0, 0);
    for (id, _) in &all {
        let o = s.order(*id).await;
        // The bank knows nothing about cash.
        for p in o.payments.iter().filter(|p| p.module == BANK_ID) {
            let Some(a) = s.bank.accounts.lock().unwrap().get(&p.id).cloned() else {
                assert_eq!((p.captured_minor, p.authorized_minor), (0, 0), "{o}", o = o.number);
                continue;
            };
            let ours = (p.captured_minor, p.refunded_minor, p.charged_back_minor);
            assert_eq!(ours, (a.got, a.back.values().sum(), a.disputed), "{}: {p:?} {a:?}", o.number);
            assert!(a.left() >= 0 && a.back.len() <= p.operations.iter().filter(|x| x.kind == "refund").count(), "{}", o.number);
        }
        held += i64::from(o.state != "cancelled");
        left += i64::from(
            (o.state == "cancelled" && !["unpaid", "refunded"].contains(&o.payment_status.as_str())) || o.payment_status == "overpaid",
        );
        // Somebody may have brought cash.
        let real = ["paid", "authorized", "processing"];
        let placed = s.letters(*id).await.iter().filter(|l| *l == "placed").count();
        assert_eq!(placed, usize::from(!o.awaits_money), "{}", o.number);
        assert!(o.awaits_money || o.events.iter().any(|e| real.contains(&e.kind.as_str())), "{}", o.number);
        // What a bank has taken back is for the owner to decide about.
        let disputed = o.payments.iter().any(|p| p.charged_back_minor > 0);
        assert!(
            o.state != "open" || disputed || !["unpaid", "pending"].contains(&o.payment_status.as_str()),
            "{}: {} {}",
            o.number,
            o.payment_status,
            serde_json::to_string(&(&o.payments, &o.events)).unwrap()
        );
    }
    let by = "select string_agg(state || '/' || payment_status || '=' || n, ' ' order by state, payment_status) from (select state, payment_status, count(*) as n from sales_order group by 1, 2) x";
    println!("{}", sqlx::query_scalar::<_, String>(by).fetch_one(&s.t.db.pool).await.unwrap());
    assert_eq!(s.left(v).await, ("1000".into(), held.to_string()));
    assert_eq!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.len() as i64, left);
}

// ---------- Too late ----------

/// A criterion of the stage: everything is given back exactly once.
#[tokio::test]
async fn whoever_leaves_gives_everything_back_once() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let ten = json!({ "kind": "percent", "percent": "10" });
    s.promote(json!({ "effect": ten, "requires_code": true, "code": "TEN", "limit_total": 1 })).await;
    let token = s.cart(&[(v, "1")]).await;
    s.type_code(&token, "TEN").await;
    let seen = s.page(&token, &card()).await.seen;
    let id = s.press(&token, &card(), &seen).await.unwrap().order;
    let payment = s.goes(id).await.unwrap();
    s.later(59);
    assert_eq!(s.expire().await, 0);
    s.later(2);
    // While the bank does not answer, somebody may be paying there.
    s.bank.next(&[Fault::Before]);
    assert_eq!((s.expire().await, s.left(v).await.1.as_str()), (0, "1"));
    assert_eq!((s.expire().await, s.expire().await), (1, 0));
    let gone = || async { (s.left(v).await.1, s.count("select used_total::bigint from promotion").await) };
    assert_eq!(gone().await, ("0".into(), 0));
    assert!(!s.bank.pays(payment), "that page does not take money any more");
    assert!(s.letters(id).await.is_empty(), "they have never been told that it was accepted");
    assert_eq!(s.count("select count(*) from event_outbox where kind like 'order.%'").await, 0);
    // Whatever comes afterwards, it has been given back once.
    s.hears(payment).await;
    s.later(60 * 24);
    assert_eq!((s.expire().await, gone().await), (0, ("0".into(), 0)));
    assert_eq!(code(s.goes(id).await), "nothing_to_pay");
}

/// Nobody waits for it any more, and still it sends somebody to a page where they can pay.
#[tokio::test]
async fn an_answer_that_comes_late_is_not_thrown_away() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let first = s.order(id).await.payments[0].id;
    let bell = Arc::new(Notify::new());
    *s.bank.slow.lock().unwrap() = Some(bell.clone());
    let pressed_again = async {
        while s.bank.slow.lock().unwrap().is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        s.later(1);
        assert_ne!(s.goes(id).await.unwrap(), first);
        bell.notify_one();
    };
    let (went, ()) = tokio::join!(s.goes(id), pressed_again);
    went.unwrap();
    s.bank.pays(first);
    s.later(3);
    s.tick().await;
    assert_eq!(s.states(id).await, is("open", "paid"));
}

/// They have thought for a day, and a provider counts its time from when the payment was made.
#[tokio::test]
async fn a_payment_is_as_young_as_its_page() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let first = s.order(id).await.payments[0].id;
    s.later(20);
    let second = s.goes(id).await.unwrap();
    assert_ne!(first, second);
    assert_eq!(s.order(id).await.payments.len(), 2);
    s.bank.pays(second);
    s.hears(second).await;
    assert_eq!(s.states(id).await, is("open", "paid"));
}

/// The money was on its way when the time was over.
#[tokio::test]
async fn money_that_came_too_late_brings_the_order_back_if_it_can() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.later(61);
    assert_eq!(s.expire().await, 1);
    s.bank.with(payment, |a| (a.got, a.closed) = (a.minor, true));
    s.hears(payment).await;
    assert_eq!((s.states(id).await, s.left(v).await.1.as_str()), (is("open", "paid"), "1"));
    assert_eq!(s.letters(id).await, ["placed", "new_order"]);
    assert!(s.told(id).await.contains(&"revived".to_string()));

    // And now there is nothing left: somebody else has it.
    let w = s.thing("Ваза", "100").await;
    s.stock(w, "1").await;
    let id = s.buy(&[(w, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.later(61);
    assert_eq!(s.expire().await, 1);
    let lucky = s.buy(&[(w, "1")], &olena()).await;
    s.bank.with(payment, |a| (a.got, a.closed) = (a.minor, true));
    s.hears(payment).await;
    assert_eq!((s.states(id).await, s.left(w).await.1.as_str()), (is("cancelled", "paid"), "1"));
    assert_eq!((s.states(lucky).await.0.as_str(), s.letters(id).await), ("open", vec!["attention".to_string()]));
    assert_eq!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.len(), 1);
    assert!(order::shown(&s.t.app, id, None).await.unwrap().to_return.is_some());
    s.refund(id, json!({ "reason": "Нема на складі" })).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).left()), (is("cancelled", "refunded"), 0));
    assert!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn paying_in_the_very_last_moment() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "20").await;
    let mut all = Vec::new();
    for _ in 0..20 {
        let id =
            s.buy(&[(v, "1")], &with(|f| (f.payment, f.email) = (Some(CARD), format!("{}@example.com", Uuid::new_v4().simple())))).await;
        all.push((id, s.goes(id).await.unwrap()));
    }
    s.later(61);
    // Half of them press the button while their orders are being cancelled.
    let paid = futures::future::join_all(all.iter().enumerate().map(|(n, (_, p))| {
        let s = &s;
        async move {
            tokio::time::sleep(std::time::Duration::from_millis(n as u64 * 5)).await;
            let paid = n % 2 == 0 && s.bank.pays(*p);
            if paid {
                s.says(message(*p)).await.unwrap();
            }
            paid
        }
    }));
    let (paid, _) = tokio::join!(paid, async { tokio::join!(s.expire(), s.expire()) });
    s.settle().await;
    s.expire().await;
    for ((id, p), paid) in all.iter().zip(paid) {
        let want = if paid { is("open", "paid") } else { is("cancelled", "unpaid") };
        assert_eq!((s.states(*id).await, s.account(*p).left()), (want, if paid { 18_000 } else { 0 }));
    }
    let open = s.count("select count(*) from sales_order where state = 'open'").await;
    assert_eq!(s.left(v).await, ("20".into(), open.to_string()));
}

#[tokio::test]
async fn the_customer_changes_their_mind() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let token = s.cart(&[(v, "1")]).await;
    let seen = s.page(&token, &card()).await.seen;
    let id = s.press(&token, &card(), &seen).await.unwrap().order;
    let payment = s.goes(id).await.unwrap();
    assert_eq!(of_cart(&s.t.app, s.store, &token).await.unwrap(), Some(OfCart { order: id, waiting: true }));
    // Pressing «Order» again, after going back in the browser, is the same order.
    assert!(s.press(&token, &card(), &seen).await.unwrap().to_pay);
    let change = |token: &str| ChangeOrder { store: s.store, order: id, token: token.into() };
    s.t.app.execute(&s.t.anyone(), &change("somebody-else")).await.unwrap();
    assert_eq!(s.states(id).await.0, "open", "only the one who has the cart");
    s.t.app.execute(&s.t.anyone(), &change(&token)).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.left(v).await.1.as_str()), (is("cancelled", "unpaid"), "0"));
    assert!(!s.bank.pays(payment) && s.letters(id).await.is_empty());
    // Everything is where it was, and now it is cash.
    let page = s.page(&token, &olena()).await;
    let cash = s.press(&token, &olena(), &page.seen).await.unwrap();
    assert!(!cash.to_pay && cash.order != id);
    assert_eq!(s.letters(cash.order).await, ["placed", "new_order"]);
    // Somebody who changes their mind after paying has to talk to the shop.
    let token = s.cart(&[(s.thing("Ваза", "50").await, "1")]).await;
    let seen = s.page(&token, &card()).await.seen;
    let id = s.press(&token, &card(), &seen).await.unwrap().order;
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    s.hears(payment).await;
    let c = ChangeOrder { store: s.store, order: id, token };
    assert_eq!(code(s.t.app.execute(&s.t.anyone(), &c).await), "already_paid");
}

/// They went back to the cart, and in another window paid for what was there before.
#[tokio::test]
async fn paid_for_what_they_have_given_up() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let token = s.cart(&[(v, "1")]).await;
    let seen = s.page(&token, &card()).await.seen;
    let id = s.press(&token, &card(), &seen).await.unwrap().order;
    let payment = s.goes(id).await.unwrap();
    s.t.app.execute(&s.t.anyone(), &ChangeOrder { store: s.store, order: id, token }).await.unwrap();
    s.bank.pays(payment);
    s.settle().await;
    // The goods are in the cart again, so the order is not brought back: the owner gives the money back.
    assert_eq!((s.states(id).await, s.letters(id).await), (is("cancelled", "paid"), vec!["attention".to_string()]));
}

// ---------- The owner ----------

#[tokio::test]
async fn paid_twice_in_two_ways() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    // Somebody has brought a part of it in cash, and the page of the bank is closed: it would take all of it.
    s.pay(json!({ "amount": "80" }), id).await.unwrap();
    s.pay(json!({}), id).await.unwrap();
    assert_eq!(s.letters(id).await, ["placed", "new_order"]);
    s.settle().await;
    assert!(!s.bank.pays(payment));
    assert_eq!(s.states(id).await, is("open", "paid"));

    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    s.pay(json!({}), id).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.letters(id).await.last().unwrap().as_str()), (is("open", "overpaid"), "attention"));
    assert_eq!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.len(), 1);
    s.refund(id, json!({ "payment": payment })).await.unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "paid"), "what was too much has gone back");
    assert!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nobody_gives_back_more_than_there_was() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    assert_eq!(field(s.refund(id, json!({ "amount": "180.01" })).await), ("too_much", "amount".into()));
    let all = futures::future::join_all((0..20).map(|_| s.refund(id, json!({ "amount": "30" })))).await;
    assert_eq!(all.iter().filter(|r| r.is_ok()).count(), 6);
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).left()), (is("open", "refunded"), 0));
    assert_eq!(code(s.refund(id, json!({})).await), "nothing_to_refund");
    // Cash is given back by hand, and there is nobody to ask.
    let cash = s.buy(&[(v, "1")], &olena()).await;
    s.pay(json!({}), cash).await.unwrap();
    s.refund(cash, json!({ "amount": "80", "notify": true })).await.unwrap();
    assert_eq!((s.states(cash).await, s.letters(cash).await.last().unwrap().as_str()), (is("open", "partially_refunded"), "refunded"));
    // Whoever packs does not touch money.
    let packer = s.person("packer@example.com", &["order.read", "order.write"]).await;
    let (id, _) = s.bought(&[(v, "1")]).await;
    let refund = s.t.app.execute(&packer, &RefundOrder { id, ..Default::default() }).await;
    assert!(matches!(refund, Err(AppError::NotFound(_) | AppError::Denied(Permission::PaymentWrite))));
    let cancel = CancelOrder { id, refund: true, ..Default::default() };
    assert!(matches!(s.t.app.execute(&packer, &cancel).await, Err(AppError::Denied(Permission::PaymentWrite))));
    assert_eq!(s.states(id).await, is("open", "paid"));
}

#[tokio::test]
async fn cancelling_gives_the_money_back_too() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "3").await;
    let (id, payment) = s.bought(&[(v, "3")]).await;
    let c = CancelOrder { id, reason: "Розбилися".into(), notify: true, refund: true, ..Default::default() };
    s.t.app.execute(&s.owner, &c).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).left(), s.left(v).await.1.as_str()), (is("cancelled", "refunded"), 0, "0"));
    assert_eq!(s.letters(id).await, ["placed", "new_order", "cancelled", "refunded"]);
}

/// At the same time the owner gives back the same sum in the account of the bank. These are two refunds.
#[tokio::test]
async fn a_refund_in_the_account_of_the_bank_is_another_one() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    s.refund(id, json!({ "amount": "50" })).await.unwrap();
    s.bank.with(payment, |a| a.back.insert("by-hand".into(), 5_000));
    // The news of the second one is quicker than our own question.
    s.till().look_now(&s.owner, id).await.unwrap();
    s.settle().await;
    assert_eq!((s.account(payment).left(), captured(&s.order(id).await)), (8_000, 8_000));
}

/// No clear answer: the shop does not know, and does not pretend to.
#[tokio::test]
async fn a_person_says_what_the_bank_does_not() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    s.refund(id, json!({ "amount": "100", "reason": "Брак" })).await.unwrap();
    let open = s.order(id).await.payments[0].operations.iter().find(|o| o.state == "pending").unwrap().id;
    // The bank says that it is being done, and not more.
    let mut r = s.bank.report(payment);
    let (kind, state) = (Kind::Refund, State::Pending);
    r.operations.push(Operation {
        kind,
        state,
        minor: 10_000,
        currency: "UAH".into(),
        reference: "r1".into(),
        key: Some(open.to_string()),
        at: None,
        note: "ask them".into(),
    });
    *s.bank.saying.lock().unwrap() = Some(r.clone());
    s.settle().await;
    let o = s.order(id).await;
    let refunds: Vec<_> = o.payments[0].operations.iter().filter(|o| o.kind == "refund").collect();
    assert_eq!((refunds.len(), refunds[0].state.as_str(), refunds[0].error.as_deref()), (1, "pending", Some("ask them")));
    assert_eq!(field(s.refund(id, json!({ "amount": "100" })).await).0, "too_much", "what is on its way is not given twice");
    let settle = |done| SettleOperation { id, transaction: open, done };
    s.t.app.execute(&s.owner, &settle(false)).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &settle(true)).await), "settled");
    assert_eq!(s.states(id).await, is("open", "paid"));
    // It has gone after all. The bank is right, whatever anybody has said.
    r.operations.last_mut().unwrap().state = State::Succeeded;
    s.take(&r).await;
    assert_eq!((s.states(id).await.1.as_str(), captured(&s.order(id).await)), ("partially_refunded", 8_000));
}

/// The owner has given something back in the account of the bank, and the bank does not say how it has ended. Until somebody
/// says it, nothing else can be given back.
#[tokio::test]
async fn a_person_says_what_became_of_their_own_refund() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for done in [true, false] {
        let (id, payment) = s.bought(&[(v, "1")]).await;
        let mut r = s.bank.report(payment);
        let (kind, state, currency) = (Kind::Refund, State::Pending, "UAH".into());
        r.operations.push(Operation {
            kind,
            state,
            minor: 18_000,
            currency,
            reference: "theirs".into(),
            key: None,
            at: None,
            note: "ask".into(),
        });
        s.take(&r).await;
        let open: Vec<_> = s.order(id).await.payments[0].operations.iter().filter(|o| o.can_settle).map(|o| o.id).collect();
        assert_eq!(open.len(), 1);
        assert_eq!(code(s.refund(id, json!({ "amount": "1" })).await), "nothing_to_refund");
        s.t.app.execute(&s.owner, &SettleOperation { id, transaction: open[0], done }).await.unwrap();
        // The bank goes on saying the same, and it is not news.
        s.take(&r).await;
        assert_eq!(s.states(id).await.1, if done { "refunded" } else { "paid" });
    }
    // A bank that thinks about the money of a customer is another matter: that is not for people to say.
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| a.thinks = true);
    s.hears(payment).await;
    let o = s.order(id).await;
    let thinks = &o.payments[0].operations[0];
    assert_eq!((thinks.kind.as_str(), thinks.state.as_str(), thinks.can_settle), ("capture", "pending", false));
    let said = SettleOperation { id, transaction: thinks.id, done: true };
    assert_eq!(code(s.t.app.execute(&s.owner, &said).await), "settled");
}

#[tokio::test]
async fn money_that_is_only_held() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let hold = async || {
        let id = s.buy(&[(v, "1")], &card()).await;
        let payment = s.goes(id).await.unwrap();
        s.bank.holds(payment);
        s.hears(payment).await;
        (id, payment)
    };
    let (id, payment) = hold().await;
    assert_eq!((s.states(id).await, s.letters(id).await.len()), (is("open", "authorized"), 2));
    assert_eq!(s.list(&s.owner, OrderFilter::ToShip, "").await.len(), 1);
    let capture = |id| CaptureOrder { id, version: None };
    s.t.app.execute(&s.owner, &capture(id)).await.unwrap();
    assert_eq!(code(s.t.app.execute(&s.owner, &capture(id)).await), "nothing_held", "it is being taken already");
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).got), (is("open", "paid"), 18_000));
    // Cancelled before it was taken: nothing has to go back, it is only let go.
    let (id, payment) = hold().await;
    s.cancel(id).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).let_go), (is("cancelled", "unpaid"), 18_000));
    assert!(s.list(&s.owner, OrderFilter::MoneyLeft, "").await.is_empty());
}

#[tokio::test]
async fn a_bank_takes_money_back() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    s.ship(json!({}), id).await.unwrap();
    s.bank.with(payment, |a| a.disputed = a.minor);
    s.hears(payment).await;
    assert_eq!((s.states(id).await, s.letters(id).await.last().unwrap().as_str()), (is("open", "unpaid"), "attention"));
    assert_eq!(code(s.refund(id, json!({})).await), "nothing_to_refund");
    assert_eq!(s.expire().await, 0);
}

/// It was held, then taken, and then the customer has complained: nobody has to send anything for that.
#[tokio::test]
async fn what_a_bank_has_taken_back_is_not_held() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.held(v).await;
    s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
    s.settle().await;
    s.bank.with(payment, |a| a.disputed = a.minor);
    s.hears(payment).await;
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    assert!(s.list(&s.owner, OrderFilter::ToShip, "").await.is_empty());
}

/// A month has gone, and the bank has let the money go by itself.
#[tokio::test]
async fn money_that_was_held_for_too_long() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    s.stock(v, "1").await;
    let (id, payment) = s.held(v).await;
    s.bank.with(payment, |a| a.let_go = a.held);
    s.hears(payment).await;
    let o = s.order(id).await;
    assert_eq!(
        (o.payment_status.as_str(), o.payment_due_at.is_some(), s.letters(id).await.last().unwrap().as_str()),
        ("unpaid", true, "attention")
    );
    assert!(s.told(id).await.contains(&"hold_lost".to_string()));
    s.later(25 * 60);
    assert_eq!((s.expire().await, s.left(v).await.1.as_str()), (1, "0"));
}

#[tokio::test]
async fn two_people_give_the_same_money_back() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    // Both have seen the order as it was, and both press the button.
    let version = s.order(id).await.version;
    s.refund(id, json!({ "amount": "50", "version": version })).await.unwrap();
    assert_eq!(code(s.refund(id, json!({ "amount": "50", "version": version })).await), "stale");
    // And if it is really wanted twice, there are two.
    s.refund(id, json!({ "amount": "50" })).await.unwrap();
    s.settle().await;
    assert_eq!((s.account(payment).back.len(), captured(&s.order(id).await)), (2, 8_000));
    assert!(s.order(id).await.payments[0].operations.iter().all(|o| o.state == "succeeded"));
    let (id, _) = s.held(v).await;
    let version = Some(s.order(id).await.version);
    s.t.app.execute(&s.owner, &CaptureOrder { id, version }).await.unwrap();
    let cancel = CancelOrder { id, version, ..Default::default() };
    assert_eq!(code(s.t.app.execute(&s.owner, &cancel).await), "stale");
}

/// It has heard, and the answer is lost, and it does not know our keys.
#[tokio::test]
async fn a_bank_without_memory_does_not_pay_twice() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, payment) = s.bought(&[(v, "1")]).await;
    *s.bank.forgets.lock().unwrap() = true;
    s.bank.next(&[Fault::After]);
    s.refund(id, json!({ "amount": "50" })).await.unwrap();
    s.settle().await;
    assert_eq!(s.account(payment).left(), 13_000);
    let o = s.order(id).await;
    // The bank shows a refund and does not say whose it is, so a person compares.
    let refunds: Vec<_> = o.payments[0].operations.iter().filter(|o| o.kind == "refund").collect();
    let ours = refunds.iter().find(|o| o.state == "pending").unwrap();
    assert_eq!((refunds.len(), ours.error.as_deref()), (2, Some("look into the cabinet")));
    s.t.app.execute(&s.owner, &SettleOperation { id, transaction: ours.id, done: false }).await.unwrap();
    assert_eq!((captured(&s.order(id).await), s.account(payment).left()), (13_000, 13_000));
}

/// Money that is being taken, and nobody knows whether it has been.
#[tokio::test]
async fn a_person_says_that_the_money_was_taken() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, _) = s.held(v).await;
    let taken = async |done| {
        s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
        let o = s.order(id).await;
        let transaction = o.payments[0].operations.iter().find(|o| o.kind == "capture" && o.state == "pending").unwrap().id;
        s.t.app.execute(&s.owner, &SettleOperation { id, transaction, done }).await.unwrap();
    };
    taken(false).await;
    assert_eq!(s.states(id).await, is("open", "authorized"));
    taken(true).await;
    assert_eq!(s.states(id).await, is("open", "paid"));
    assert!(!s.letters(id).await.contains(&"attention".to_string()), "whoever has said it knows it");
}

#[tokio::test]
async fn a_cancelled_order_takes_no_money() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let cancel = |id| CancelOrder { id, refund: true, reason: "Ні".into(), ..Default::default() };
    // The bank has not heard yet that the money is to be taken.
    let (id, payment) = s.held(v).await;
    s.t.app.execute(&s.owner, &CaptureOrder { id, version: None }).await.unwrap();
    s.t.app.execute(&s.owner, &cancel(id)).await.unwrap();
    s.settle().await;
    assert_eq!((s.states(id).await, s.account(payment).got, s.account(payment).let_go), (is("cancelled", "unpaid"), 0, 18_000));
    // And this one it has taken, and the answer was still on its way.
    let (id, payment) = s.held(v).await;
    s.t.app.execute(&s.owner, &cancel(id)).await.unwrap();
    s.bank.with(payment, |a| a.got = a.minor);
    s.settle().await;
    s.hears(payment).await;
    assert_eq!((s.states(id).await, s.account(payment).left()), (is("cancelled", "refunded"), 0));

    // It did not let the money go, and it is asked again until it does.
    let (id, payment) = s.held(v).await;
    s.cancel(id).await.unwrap();
    sqlx::query("delete from job where kind = 'core.close_payment'").execute(&s.t.db.pool).await.unwrap();
    s.later(25 * 60);
    s.tick().await;
    let again = "select count(*) from job where kind = 'core.close_payment' and status = 'queued' and payload->>'payment' is not null";
    assert_eq!((s.account(payment).let_go, s.count(again).await), (0, 1));
}

#[tokio::test]
async fn what_came_while_the_module_was_off_is_not_lost() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.pays(payment);
    let switch = async |state: &str| {
        *s.bank.away.lock().unwrap() = state != "active";
        sqlx::query("update module set state = $2 where id = $1").bind(BANK_ID).bind(state).execute(&s.t.db.pool).await.unwrap();
    };
    switch("disabled").await;
    s.hears(payment).await;
    assert_eq!(s.count("select count(*) from provider_event where state = 'received'").await, 1);
    assert_eq!(s.count("select count(*) from job where status = 'dead'").await, 0);
    // So that nothing else brings the news.
    sqlx::query("update payment set check_at = null").execute(&s.t.db.pool).await.unwrap();
    switch("active").await;
    s.later(3);
    s.tick().await;
    assert_eq!(s.states(id).await, is("open", "paid"));
}

/// Two stores have accounts of their own, and in each of them the first payment is number one.
#[tokio::test]
async fn numbers_of_two_accounts_may_be_the_same() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    for _ in 0..2 {
        let id = s.buy(&[(v, "1")], &card()).await;
        let payment = s.goes(id).await.unwrap();
        s.bank.pays(payment);
        let mut r = s.bank.report(payment);
        (r.reference, r.operations[0].reference) = (Some("1".into()), "1".into());
        s.take(&r).await;
        assert_eq!(s.states(id).await, is("open", "paid"));
    }
}

#[tokio::test]
async fn the_owner_hears_of_a_bank_that_thinks_for_too_long() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| (a.thinks, a.closed) = (true, true));
    s.hears(payment).await;
    for _ in 0..16 {
        s.later(25 * 60);
        s.tick().await;
    }
    assert_eq!(s.told(id).await.iter().filter(|k| *k == "payment_unclear").count(), 1);
    assert_eq!(s.letters(id).await.last().unwrap(), "attention");
}

/// It was accepted, then the bank refused, then the time was over and they got a letter, and then the money came after all.
#[tokio::test]
async fn whoever_was_told_that_it_is_cancelled_hears_that_it_is_not() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let id = s.buy(&[(v, "1")], &card()).await;
    let payment = s.goes(id).await.unwrap();
    s.bank.with(payment, |a| a.thinks = true);
    s.hears(payment).await;
    let mut no = s.bank.report(payment);
    no.operations[0].state = State::Failed;
    s.bank.with(payment, |a| a.thinks = false);
    // The page is still open at the bank, and all the same the order has an end.
    s.take(&no).await;
    assert!(s.order(id).await.payment_due_at.is_some());
    s.later(25 * 60);
    assert_eq!(s.expire().await, 1);
    s.bank.with(payment, |a| a.got = a.minor);
    s.hears(payment).await;
    assert_eq!(
        (s.states(id).await, s.letters(id).await),
        (is("open", "paid"), ["placed", "new_order", "cancelled", "paid"].map(String::from).to_vec())
    );
    assert_eq!(s.count("select count(*) from event_outbox where kind = 'order.reopened'").await, 1);
}

// ---------- The checkout ----------

#[tokio::test]
async fn only_what_can_be_paid_with_is_offered() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let token = s.cart(&[(v, "1")]).await;
    let offered = async || s.page(&token, &olena()).await.payments.iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(offered().await, [CASH, BANK, CARD, TRY]);
    *s.bank.min.lock().unwrap() = Some(18_001);
    assert_eq!(offered().await, [CASH, BANK, TRY], "it is less than the bank takes");
    *s.bank.min.lock().unwrap() = Some(18_000);
    assert_eq!(offered().await, [CASH, BANK, CARD, TRY]);
    let seen = s.page(&token, &card()).await.seen;
    *s.bank.closed_for_good.lock().unwrap() = true;
    assert_eq!(offered().await, [CASH, BANK, TRY]);
    // It was there a moment ago.
    assert_eq!(code(s.press(&token, &card(), &seen).await), "quote_changed");
    let choices = s.till().choices(&s.owner, s.store).await.unwrap();
    let of = |id: &str| choices.iter().find(|c| c.provider.id == id).unwrap();
    assert_eq!((of(BANK_ID).trouble.as_deref(), of(TRIAL).trouble.as_deref()), (Some("no key"), None));
    assert_eq!(of(BANK_ID).hook, format!("https://shop.example/hooks/{BANK_ID}/{}", s.store));
}

#[tokio::test]
async fn the_trial_goes_all_the_way() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let form = with(|f| f.payment = Some(TRY));
    let (id, till) = (s.buy(&[(v, "1")], &form).await, s.till());
    s.goes(id).await.unwrap();
    till.trial(id, TrialAnswer::Decline).await.unwrap();
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    // Pressing it on the old page changes nothing.
    till.trial(id, TrialAnswer::Pay).await.unwrap();
    assert_eq!(s.states(id).await, is("open", "unpaid"));
    s.goes(id).await.unwrap();
    till.trial(id, TrialAnswer::Later).await.unwrap();
    assert_eq!(s.states(id).await, is("open", "pending"));
    s.later(1);
    till.look(id).await.unwrap();
    let o = s.order(id).await;
    assert!(o.payment_status == "paid" && o.payments.iter().all(|p| p.test), "{:?}", o.payment_status);
    s.refund(id, json!({ "amount": "1" })).await.unwrap();
    s.settle().await;
    assert_eq!(s.states(id).await, is("open", "partially_refunded"));
}

#[tokio::test]
async fn the_link_of_a_provider_says_nothing_personal() {
    let s = open().await;
    let v = s.thing("Чашка", "100").await;
    let (id, _) = s.bought(&[(v, "1")]).await;
    let app = &s.t.app;
    let (own, back) = (order::link(app, id), order::back_link(app, id));
    assert_eq!((order::open(app, &own), order::open(app, &back)), (Some((id, Holder::Customer)), Some((id, Holder::Passer))));
    assert_ne!(own, back);
    let c = order::AddNote { id, text: "Код домофона 1234".into(), to_customer: true };
    s.t.app.execute(&s.owner, &c).await.unwrap();
    let passer = serde_json::to_string(&order::shown(app, id, None).await.unwrap().for_a_passer()).unwrap();
    for secret in ["olena", "Олена", "Садова", "1234", "380"] {
        assert!(!passer.contains(secret), "{secret}: {passer}");
    }
}
