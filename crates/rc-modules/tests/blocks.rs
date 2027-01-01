//! Blocks of modules: what a page gets, how long it waits, what is remembered.

#![allow(clippy::unwrap_used)]

use rc_app::Who;
use rc_app::testing::TestApp;
use rc_modules::testing::*;
use rc_modules::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ask(module: &str, block: &str, settings: Value) -> Ask {
    let Value::Object(settings) = settings else { panic!("settings are an object") };
    Ask {
        module: module.into(),
        block: block.into(),
        store: String::new(),
        locale: "uk".into(),
        currency: "UAH".into(),
        settings,
        page: json!({ "kind": "home", "entity_id": null }),
        preview: false,
    }
}
fn trap(what: &str) -> Ask {
    ask("evil.hostile", "trap", json!({ "do": what }))
}
async fn install(m: &Modules, who: &Who, dir: &str) {
    let p = package(dir, |_| {});
    assert_eq!(m.install(who, p.clone(), trust(&p)).await.unwrap().state, "active");
}
fn data(s: &Said) -> Value {
    serde_json::from_str(&s.data).unwrap()
}
/// How many times the module has really been asked by the time of this answer.
fn calls(a: &Option<Arc<Said>>) -> i64 {
    a.as_ref().map_or(-1, |s| data(s)["calls"].as_i64().unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_is_asked_once_and_remembered() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    install(&m, &owner, FAQ).await;
    let offered = m.blocks();
    assert_eq!((offered.len(), offered[0].block.as_str(), offered[0].title["uk"].as_str()), (1, "faq", "Питання й відповіді"));
    assert_eq!(offered[0].settings_schema.as_ref().unwrap()["required"], json!(["items"]));
    let items = json!([{ "question": " Є доставка? ", "answer": "Так.\n\nЩодня." }]);
    let said = m.block(ask("acme.faq", "faq", json!({ "items": items }))).await.unwrap();
    assert_eq!(said.template, "faq.html");
    assert_eq!(data(&said), json!({ "title": "", "items": [{ "question": "Є доставка?", "answer": ["Так.", "Щодня."] }] }));
    assert!(m.block(ask("acme.faq", "nema", json!({}))).await.is_none());
    assert!(m.block(ask("acme.nema", "faq", json!({}))).await.is_none());

    install(&m, &owner, HOSTILE).await;
    assert_eq!((calls(&m.block(trap("")).await), calls(&m.block(trap("")).await)), (1, 2), "it asks not to be remembered");
    let first = m.block(trap("tags")).await;
    assert_eq!((calls(&first), calls(&m.block(trap("tags")).await)), (3, 3));
    let en = m.block(Ask { locale: "en".into(), ..trap("tags") }).await;
    assert_eq!((calls(&en), data(&en.unwrap())["locale"].as_str().unwrap()), (4, "en"), "another language is another question");
    let preview = m.block(Ask { preview: true, ..trap("tags") }).await;
    assert_eq!((calls(&preview), calls(&m.block(trap("tags")).await)), (5, 3), "a draft neither takes nor leaves anything");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_has_changed_is_asked_again_in_every_process() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let (here, there) = (plain(&t).await, plain(&t).await);
    install(&here, &owner, HOSTILE).await;
    there.refresh().await.unwrap();
    let both = async || (calls(&here.block(trap("tags")).await), calls(&there.block(trap("tags")).await));
    assert_eq!(both().await, (1, 2), "every process remembers for itself");
    assert_eq!(both().await, (1, 2));
    here.block(trap("drop")).await.unwrap();
    for m in [&here, &there] {
        m.refresh().await.unwrap();
    }
    assert_eq!(both().await, (4, 5));
    // The same news is not news any more.
    there.refresh().await.unwrap();
    assert_eq!(both().await, (4, 5));
    here.put_settings(&owner, "evil.hostile", Default::default(), Default::default(), None).await.unwrap();
    assert_eq!(calls(&here.block(trap("tags")).await), 6, "the owner sees it right away");
    there.refresh().await.unwrap();
    assert_eq!(calls(&there.block(trap("tags")).await), 7);
    here.disable(&owner, "evil.hostile").await.unwrap();
    assert!(here.block(trap("tags")).await.is_none(), "a module that is off says nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_answer_goes_when_the_module_wants_to_be_asked_every_time() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    install(&m, &owner, HOSTILE).await;
    assert_eq!(calls(&m.block(trap("fade")).await), 1);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(calls(&m.block(trap("fade")).await), 1, "better than nothing, while it is being asked");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!((calls(&m.block(trap("fade")).await), calls(&m.block(trap("fade")).await)), (3, 4));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_news_about_old_blocks_is_lost() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    install(&m, &owner, HOSTILE).await;
    assert_eq!(calls(&m.block(trap("tags")).await), 1);
    // It uses up everything that it may write, so there is no place for one more tag.
    let module = m.get("evil.hostile").unwrap();
    module.admin_fetch(&Who::system(), ctx(), "publish-flood".into(), String::new()).await.0.unwrap();
    m.block(Ask { preview: true, ..trap("flood") }).await.unwrap();
    m.refresh().await.unwrap();
    assert_eq!(calls(&m.block(trap("tags")).await), 3, "then all of its blocks are forgotten");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_module_does_not_hold_the_page() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    install(&m, &owner, HOSTILE).await;
    for what in ["loop", "big", "json", "panic", "long tag", "long name"] {
        let began = Instant::now();
        assert!(m.block(trap(what)).await.is_none(), "{what}");
        assert!(began.elapsed() < Duration::from_millis(400), "{what}: {:?}", began.elapsed());
        let again = Instant::now();
        assert!(m.block(trap(what)).await.is_none());
        assert!(again.elapsed() < Duration::from_millis(250), "{what}, once more: {:?}", again.elapsed());
    }
    // A hundred visitors at once ask one question.
    let m2 = m.clone();
    let before = calls(&m.block(trap("tags")).await);
    let all = futures::future::join_all((0..100).map(|_| m2.block(Ask { locale: "en".into(), ..trap("tags") }))).await;
    assert!(all.iter().all(|a| calls(a) == before + 1), "{before}: {:?}", all.iter().map(calls).collect::<Vec<_>>());
}
