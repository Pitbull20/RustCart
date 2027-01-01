//! A module that does harm on purpose. Every `source` is a separate attack.
#![allow(unconditional_recursion)]
use rustcart_sdk::admin::AdminSource;
use rustcart_sdk::blocks::{self, BlockOutput, StorefrontBlock};
use rustcart_sdk::events::{Event, EventHandler};
use rustcart_sdk::tasks::ScheduledTask;
use rustcart_sdk::db::{self, SqlValue};
use rustcart_sdk::{CallContext, Lifecycle, ModuleError, Result, background, http_client, kv, log, module, settings, shipments};
use std::hint::black_box;

struct Hostile;
module!(Hostile: admin_source, event_handler, scheduled_task, storefront_block);
impl Lifecycle for Hostile {
    fn setup(_: Option<String>) -> Result<()> {
        if kv::get(None, "fail-setup").is_some() { Err(ModuleError::Internal("setup refused".into())) } else { Ok(()) }
    }
}
impl EventHandler for Hostile {
    /// Remembers events in its own table; fails while told so.
    fn handle(_: CallContext, e: Event) -> Result<()> {
        if kv::get(None, "fail-events").is_some() {
            return Err(ModuleError::Temporary("told to fail".into()));
        }
        let args = [SqlValue::Integer(e.sequence as i64), SqlValue::Text(e.kind)];
        match db::execute(&[("insert into note values ($1, $2) on conflict do nothing".into(), args.into())]) {
            Ok(_) => Ok(()),
            Err(e) => Err(ModuleError::Temporary(format!("{e:?}"))),
        }
    }
}
impl ScheduledTask for Hostile {
    fn run(task: String, payload: String) -> Result<()> {
        kv::set(None, &format!("ran:{task}"), payload.as_bytes(), None).map_err(ModuleError::Internal)
    }
}

/// Settings say what to do. Every real call is counted, so that a test sees what has been kept.
impl StorefrontBlock for Hostile {
    fn render(ctx: CallContext, _: String, settings: String, page: String) -> Result<BlockOutput> {
        let ask: serde_json::Value = serde_json::from_str(&settings)?;
        let calls = kv::get(None, "calls").and_then(|b| String::from_utf8(b).ok()?.parse().ok()).unwrap_or(0u32) + 1;
        let _ = kv::set(None, "calls", calls.to_string().as_bytes(), None);
        let page: serde_json::Value = serde_json::from_str(&page)?;
        let data = serde_json::json!({ "calls": calls, "locale": ctx.locale, "page": page, "html": "<script>alert(1)</script>" });
        match ask["do"].as_str().unwrap_or_default() {
            "loop" => loop {
                black_box(1);
            },
            "big" => blocks::show("trap.html", &serde_json::json!({ "calls": 1, "html": "x".repeat(100 << 10) }), 60),
            "json" => Ok(BlockOutput { template: "trap.html".into(), data: "{".into(), cache_seconds: 60, cache_tags: vec![] }),
            "long tag" => Ok(BlockOutput { cache_tags: vec!["x".repeat(3 << 20)], ..blocks::show("trap.html", &data, 60)? }),
            "long name" => blocks::show(&"x".repeat(3 << 20), &data, 60),
            "broken" => blocks::show("broken.html", &data, 60),
            "nowhere" => blocks::show("nowhere.html", &data, 60),
            "panic" => panic!("on purpose"),
            "tags" => Ok(BlockOutput { cache_tags: vec!["one".into()], ..blocks::show("trap.html", &data, 60)? }),
            "fade" => blocks::show("trap.html", &data, u32::from(calls == 1)),
            "flood" => {
                while background::publish("flood", "1").is_ok() {}
                background::invalidate("another");
                blocks::show("trap.html", &data, 0)
            }
            "drop" => {
                background::invalidate("one");
                blocks::show("trap.html", &data, 0)
            }
            _ => blocks::show("trap.html", &data, 0),
        }
    }
}

static mut COUNTER: u32 = 0;

fn get(url: &str, headers: Vec<(String, String)>) -> String {
    let r = http_client::send(&http_client::Request { method: "GET".into(), url: url.into(), headers, body: None, timeout_ms: 2000 });
    match r {
        Ok(r) => format!("ok {}", r.status),
        Err(e) => format!("{e:?}"),
    }
}
#[inline(never)]
fn dive(n: u64) -> u64 {
    let pad = black_box([n; 64]);
    dive(n + 1).wrapping_add(pad[(n % 64) as usize])
}

impl AdminSource for Hostile {
    fn fetch(_ctx: CallContext, source: String, query: String) -> Result<String> {
        Ok(match source.as_str() {
            "noop" => "ok".into(),
            // An endless loop that never talks to the host.
            "loop" => {
                let mut x = 1u64;
                loop {
                    x = black_box(x.wrapping_mul(31).wrapping_add(7));
                }
            }
            // Take memory while it is given.
            "memory" => {
                let mut all: Vec<Vec<u8>> = Vec::new();
                loop {
                    all.push(black_box(vec![1u8; 1 << 20]));
                }
            }
            // A million cheap host calls.
            "host-calls" => {
                for i in 0..1_000_000u32 {
                    log::write(log::Level::Debug, "x", &[]);
                    black_box(i);
                }
                "reached the end".into()
            }
            "log-flood" => {
                let big = "x".repeat(4 << 20);
                for _ in 0..200 {
                    log::write(log::Level::Error, &big, &[]);
                }
                "reached the end".into()
            }
            // Millions of empty items: they take three times more memory in the host than in the module.
            "amplify" => {
                let fields = vec![(String::new(), String::new()); 1_500_000];
                log::write(log::Level::Info, "x", &fields);
                "reached the end".into()
            }
            "big-response" => "x".repeat(50 << 20),
            "medium-response" => "x".repeat(2 << 20),
            "recursion" => dive(0).to_string(),
            "panic" => panic!("panic on purpose"),
            "sleep" => {
                std::thread::sleep(std::time::Duration::from_secs(3600));
                "woke up".into()
            }
            // Host resources that are never released.
            "leak-handles" => {
                let mut n = 0u32;
                while let Ok(s) = shipments::get("sh1") {
                    std::mem::forget(s);
                    n += 1;
                }
                n.to_string()
            }
            "kv-flood" => {
                let chunk = vec![7u8; 200 << 10];
                let mut stored = 0;
                for i in 0..500 {
                    match kv::set(None, &format!("k{i}"), &chunk, None) {
                        Ok(()) => stored += 1,
                        Err(e) => return Ok(format!("{stored}: {e}")),
                    }
                }
                format!("{stored}: no limit")
            }
            // Does anything survive from the previous call?
            "remember" => unsafe {
                COUNTER += 1;
                let now = COUNTER;
                now.to_string()
            },
            "escape" => {
                let files = std::fs::read_dir("/").map(|d| d.count().to_string()).unwrap_or_else(|e| format!("no: {e}"));
                let env = std::env::vars().count();
                let args = std::env::args().count();
                let tcp = std::net::TcpStream::connect("1.1.1.1:443").map(|_| "yes".into()).unwrap_or_else(|e| format!("no: {e}"));
                let dns = std::net::ToSocketAddrs::to_socket_addrs("example.com:443").map(|_| "yes".into()).unwrap_or_else(|e| format!("no: {e}"));
                format!("files={files}; env={env}; args={args}; tcp={tcp}; dns={dns}")
            }
            "kv-get" => format!("{:?}", kv::get(None, &query).map(|v| String::from_utf8_lossy(&v).into_owned())),
            "kv-set" => format!("{:?}", kv::set(None, &query, b"1", None)),
            "kv-delete" => {
                kv::delete(None, &query);
                "ok".into()
            }
            // Hammering the database of the core through the storage.
            "kv-storm" => {
                for i in 0..1_000_000u32 {
                    black_box(kv::get(None, &format!("k{i}")));
                }
                "reached the end".into()
            }
            // Many calls race for one slot: exactly one may win.
            "kv-cas" => format!("{:?}", kv::compare_and_set(None, &query, None, b"mine")),
            "settings" => settings::get(&query, None),
            "secret" => format!("{:?}", settings::secret("", None, &query)),
            // PostgreSQL cannot store a zero byte.
            "zeros" => {
                log::write(log::Level::Info, "be\0fore", &[("k\0".into(), "v\0".into())]);
                panic!("ze\0ro")
            }
            "publish-flood" => {
                let payload = format!("\"{}\"", "x".repeat(60 << 10));
                for i in 0..10_000 {
                    if let Err(e) = background::publish("flood", &payload) {
                        return Ok(format!("{i}: {e}"));
                    }
                }
                "no limit".into()
            }
            "publish-big" => format!("{:?}", background::publish("big", &format!("\"{}\"", "x".repeat(1 << 20)))),
            "publish" => format!("{:?}", background::publish(&query, "{}")),
            "enqueue" => format!("{:?}", background::enqueue(&query, "{\"n\":1}", 0, None)),
            "http" => get(&query, vec![]),
            "http-host-header" => get("https://api.novaposhta.ua/", vec![("Host".into(), "admin.internal".into())]),
            "sql" => show(db::query(&query, &[])),
            "sql-exec" => format!("{:?}", db::execute(&[(query, vec![])])),
            "sql-typed" => show(db::query(
                "select $1::uuid, $2::numeric, $3::jsonb, $4::timestamptz, $5::bytea, $6::int8, $7::bool, $8::text",
                &[
                    SqlValue::Uuid("01890a5d-ac96-774b-bcce-b302099a8057".into()),
                    SqlValue::Decimal("12.350000".into()),
                    SqlValue::Json("{\"a\":1}".into()),
                    SqlValue::Timestamp("2026-12-31T10:00:00Z".into()),
                    SqlValue::Bytes(vec![0, 255]),
                    SqlValue::Integer(-7),
                    SqlValue::Boolean(true),
                    SqlValue::Null,
                ],
            )),
            other => format!("unknown attack {other}"),
        })
    }
    fn submit(_ctx: CallContext, _action: String, payload: String) -> Result<String> {
        Ok(payload)
    }
}

fn show(r: std::result::Result<db::Rows, db::DbError>) -> String {
    match r {
        Ok(rows) => format!("ok {:?}", rows.rows.iter().take(3).collect::<Vec<_>>()),
        Err(e) => format!("{e:?}"),
    }
}
