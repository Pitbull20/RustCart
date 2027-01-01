//! A module that takes money, as the orders see it.

#![allow(clippy::unwrap_used)]

use rc_app::order::payment::{Ask, At, Gateways, Hook, Known, Range, Start, Step, Trouble};
use rc_app::testing::TestApp;
use rc_app::{Time, Who};
use rc_modules::testing::{BANK, FLAT_RATE, edit, package, plain, trust};
use std::collections::BTreeMap;
use uuid::Uuid;

const ID: &str = "test.bank";

#[tokio::test]
async fn a_module_says_where_to_pay_and_the_owner_where_it_may_send() {
    let t = TestApp::new().await;
    t.owner().await;
    let m = plain(&t).await;
    for p in [package(BANK, |_| {}), package(FLAT_RATE, |_| {})] {
        // The second one has no settings yet, and it takes no money anyway.
        let _ = m.install(&Who::system(), p.clone(), trust(&p)).await;
    }
    let all = m.providers();
    assert_eq!((all.len(), all[0].id.as_str(), all[0].methods["card"]["uk"].as_str(), all[0].listens), (1, ID, "Картка", false));

    let at = At { store: Uuid::now_v7(), locale: "uk".into(), currency: "UAH".into() };
    assert_eq!(m.offers(ID, &at).await, Ok(BTreeMap::from([("card".into(), Range::default())])));
    assert_eq!(m.offers("no.body", &at).await, Err(Trouble::Absent("no.body".into())));
    let start = |title: &str| Start {
        payment: Uuid::now_v7(),
        method: "card".into(),
        minor: 12_345,
        title: title.into(),
        expires_at: Time::now(),
        back: "https://shop.example/back".into(),
        hook: "https://shop.example/hooks".into(),
        key: "k".into(),
    };
    let s = start("№ 1001, Shop");
    let begun = m.start(ID, &at, &s).await.unwrap();
    assert!(begun.report.payment == s.payment && begun.report.test && !begun.report.closed);
    let Step::Form(to, fields) = begun.step else { panic!("a form") };
    assert_eq!(to, "https://bank.example.com/pay");
    assert!(fields.contains(&("sum".into(), "12345 UAH".into())) && fields.contains(&("language".into(), "uk".into())));
    let refused = m.start(ID, &at, &start("steal")).await.unwrap_err();
    assert!(matches!(&refused, Trouble::Refused(why) if why.contains("evil.example.com")), "{refused}");

    // What it cannot do is not taken for done.
    let known = Known { id: s.payment, reference: Some("x".into()), minor: 1, currency: "UAH".into() };
    assert!(!m.fetch(ID, &at, &known).await.unwrap().closed);
    assert!(matches!(m.ask(ID, &at, &known, Ask::Refund { minor: 1, again: false }, "k").await, Err(Trouble::Absent(_))));
    assert!(matches!(m.receive(ID, &at, &Hook::default()).await, Err(Trouble::Absent(_))));
    m.disable(&Who::system(), ID).await.unwrap();
    assert!(m.providers().is_empty() && matches!(m.start(ID, &at, &s).await, Err(Trouble::Absent(_))));
}

#[tokio::test]
async fn the_owner_agrees_to_where_customers_are_sent() {
    let t = TestApp::new().await;
    let m = plain(&t).await;
    let p = package(BANK, |_| {});
    let asks = m.inspect(&t.owner().await, &p).await.unwrap();
    assert!(serde_json::to_string(&asks).unwrap().contains("send_to:bank.example.com"));
    let quiet = rc_modules::InstallOptions { accept: vec![], allow_unsigned: true };
    assert!(m.install(&Who::system(), p.clone(), quiet).await.is_err());
    m.install(&Who::system(), p.clone(), trust(&p)).await.unwrap();
    // The next version wants to send them somewhere else, and waits for a yes.
    let next = package(BANK, |f| {
        edit(f, "module.toml", "0.1.0", "0.2.0");
        edit(f, "module.toml", "bank.example.com", "evil.example.com");
    });
    let old = rc_modules::InstallOptions { accept: vec!["send_to:bank.example.com".into()], allow_unsigned: true };
    assert!(m.install(&Who::system(), next, old).await.is_err());
}
