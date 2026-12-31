//! Criterion of stage E1: a hundred parallel attacks of a module on a server with one core delay its
//! neighbours by no more than a millisecond at p95. Exits with an error if they do.
//!
//! `RUSTCART_WASM=… taskset -c 0 cargo run --release --example neighbours --features testing`

#![allow(clippy::unwrap_used)]

use hdrhistogram::Histogram;
use rc_app::Who;
use rc_app::settings::Place;
use rc_app::testing::TestApp;
use rc_modules::testing::*;
use rc_modules::{CallError, Module};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const SHOPPERS: usize = 100;
const PAUSE: Duration = Duration::from_millis(200);
const TIME: Duration = Duration::from_secs(5);

/// Time a shopper spends in the module, including the query for its settings.
async fn shoppers(m: &Arc<Module>) -> Histogram<u64> {
    let started = Instant::now();
    let all: Vec<_> = (0..SHOPPERS)
        .map(|i| {
            let m = m.clone();
            tokio::spawn(async move {
                let mut h = Histogram::<u64>::new(3).unwrap();
                tokio::time::sleep(PAUSE.mul_f64(i as f64 / SHOPPERS as f64)).await;
                while started.elapsed() < TIME {
                    let t = Instant::now();
                    m.rates(&Who::system(), ctx(), cart(3)).await.0.unwrap();
                    h.record(t.elapsed().as_micros() as u64).unwrap();
                    tokio::time::sleep(PAUSE).await;
                }
                h
            })
        })
        .collect();
    let mut sum = Histogram::<u64>::new(3).unwrap();
    for t in all {
        sum.add(t.await.unwrap()).unwrap();
    }
    sum
}
fn show(name: &str, h: &Histogram<u64>) -> f64 {
    let ms = |q| h.value_at_quantile(q) as f64 / 1000.0;
    println!(
        "{name:34} p50 {:>6.3}  p95 {:>6.3}  p99 {:>7.3}  max {:>8.3} ms  {:>5} calls",
        ms(0.5),
        ms(0.95),
        ms(0.99),
        h.max() as f64 / 1000.0,
        h.len()
    );
    ms(0.95)
}

#[tokio::main]
async fn main() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let m = plain(&t).await;
    for dir in [FLAT_RATE, HOSTILE] {
        let p = package(dir, |_| {});
        m.install(&owner, p.clone(), trust(&p)).await.unwrap();
    }
    let settings: serde_json::Value = serde_json::from_str(include_str!("../../../modules/flat-rate/settings.example.json")).unwrap();
    m.put_settings(&owner, "acme.flat-rate", Place::default(), settings.as_object().unwrap().clone(), None).await.unwrap();
    m.enable(&owner, "acme.flat-rate").await.unwrap();
    let good = m.get("acme.flat-rate").unwrap();

    println!("cores: {}", std::thread::available_parallelism().unwrap());
    shoppers(&good).await;
    let quiet = show("nobody attacks", &shoppers(&good).await);
    let mut worst: f64 = 0.0;
    for attack in ["loop", "memory", "host-calls", "kv-storm", "big-response", "panic"] {
        let (stop, count) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let attackers: Vec<_> = (0..100)
            .map(|_| {
                let (m, stop, count) = (m.get("evil.hostile").unwrap(), stop.clone(), count.clone());
                tokio::spawn(async move {
                    while !stop.load(Ordering::Relaxed) {
                        match m.admin_fetch(&Who::system(), ctx(), attack.into(), "".into()).await.0 {
                            Err(CallError::Open) => tokio::time::sleep(Duration::from_millis(5)).await,
                            _ => drop(count.fetch_add(1, Ordering::Relaxed)),
                        }
                    }
                })
            })
            .collect();
        let h = shoppers(&good).await;
        stop.store(true, Ordering::Relaxed);
        worst = worst.max(show(&format!("100 × {attack} ({} done)", count.load(Ordering::Relaxed)), &h));
        for a in attackers {
            a.abort();
            let _ = a.await;
        }
        // The next attack starts with a rested module: disabling and enabling forgets the failures.
        m.disable(&owner, "evil.hostile").await.unwrap();
        m.enable(&owner, "evil.hostile").await.unwrap();
    }
    println!("\nworst p95 {worst:.3} ms, without attacks {quiet:.3} ms");
    if worst > quiet + 1.0 {
        eprintln!("the neighbours are delayed by more than 1 ms");
        std::process::exit(1);
    }
}
