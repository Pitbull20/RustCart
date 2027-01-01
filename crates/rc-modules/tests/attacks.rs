//! A hostile module against the limits of the host and against PostgreSQL.

#![allow(clippy::unwrap_used)]

use rc_app::Who;
use rc_app::testing::TestApp;
use rc_modules::net::{Upstream, is_public};
use rc_modules::testing::*;
use rc_modules::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Lab {
    t: TestApp,
    m: Modules,
}
impl Lab {
    async fn new(upstream: Option<Upstream>) -> Self {
        let t = TestApp::new().await;
        let owner = t.owner().await;
        let m = match upstream {
            Some(u) => modules(&t, u, Arc::new(OneShipment::default())).await,
            None => modules(&t, Upstream::canned(|_, _| vec![]), Arc::new(OneShipment::default())).await,
        };
        let p = package(HOSTILE, |_| {});
        m.install(&owner, p.clone(), trust(&p)).await.unwrap();
        Lab { t, m }
    }
    fn module(&self) -> Arc<Module> {
        self.m.get("evil.hostile").unwrap()
    }
    async fn attack(&self, name: &str, arg: &str) -> (Result<String, CallError>, Stats) {
        let r = self.module().admin_fetch(&Who::system(), ctx(), name.into(), arg.into()).await;
        let short: String = format!("{:?}", r.0).chars().take(110).collect();
        println!("{name:16} {:>8.1?} {:>3} MB {:>5} calls → {short}", r.1.total, r.1.peak_memory >> 20, r.1.host_calls);
        r
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_hold() {
    let lab = Lab::new(None).await;
    // The breaker is tested separately: a successful call in between keeps it closed.
    let hit = async |name: &str| {
        let r = lab.attack(name, "").await;
        assert_eq!(lab.attack("noop", "").await.0.unwrap(), "ok");
        r
    };
    let stop = |r: &(Result<String, CallError>, Stats), why: &str| matches!(r.0, Err(CallError::Stopped(w)) if w == why);
    let r = hit("loop").await;
    assert!(stop(&r, "cpu") && r.1.total < Duration::from_secs(3));
    assert!(stop(&hit("memory").await, "memory"));
    let r = hit("host-calls").await;
    assert!(stop(&r, "host-calls") && r.1.host_calls == 10_000);
    let r = hit("kv-storm").await;
    assert!(stop(&r, "host-calls"), "at most 500 requests to the database");
    let r = hit("log-flood").await;
    assert!(r.0.is_err() || r.1.log_dropped == 200);
    let lines: i64 = sqlx::query_scalar("select count(*) from module_log").fetch_one(&lab.t.db.pool).await.unwrap();
    let bytes: i64 = sqlx::query_scalar("select coalesce(sum(length(message) + length(fields::text)), 0)::bigint from module_log")
        .fetch_one(&lab.t.db.pool)
        .await
        .unwrap();
    assert!(lines <= 700 && bytes <= 200 << 10, "{lines} lines, {bytes} bytes in the log");
    assert!(matches!(hit("amplify").await.0, Err(CallError::Crashed(_))));
    assert!(matches!(hit("big-response").await.0, Err(CallError::Crashed(_))));
    assert_eq!(hit("medium-response").await.0.unwrap().len(), 2 << 20);
    assert!(matches!(hit("recursion").await.0, Err(CallError::Crashed(_))));
    assert!(matches!(hit("panic").await.0, Err(CallError::Crashed(t)) if t.contains("panic on purpose")));
    assert!(stop(&hit("sleep").await, "wall"));
    assert!(stop(&hit("leak-handles").await, "handles"));
    // Nothing survives from the previous call.
    for _ in 0..50 {
        assert_eq!(lab.module().admin_fetch(&Who::system(), ctx(), "remember".into(), "".into()).await.0.unwrap(), "1");
    }
    let r = hit("escape").await.0.unwrap();
    assert!(r.contains("files=no") && r.contains("env=0") && r.contains("args=0") && r.contains("tcp=no") && r.contains("dns=no"), "{r}");
    // The author finds the panic in the log.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let found: i64 = sqlx::query_scalar("select count(*) from module_log where message like '%panic on purpose%'")
        .fetch_one(&lab.t.db.pool)
        .await
        .unwrap();
    assert_eq!(found, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_is_limited_and_atomic() {
    let lab = Lab::new(None).await;
    assert_eq!(lab.attack("kv-flood", "").await.0.unwrap(), "81: the storage of the module is full");
    sqlx::query("delete from module_kv").execute(&lab.t.db.pool).await.unwrap();
    let m = lab.module();
    let race: Vec<_> = (0..30)
        .map(|_| {
            let m = m.clone();
            tokio::spawn(async move { m.admin_fetch(&Who::system(), ctx(), "kv-cas".into(), "slot".into()).await.0.unwrap() })
        })
        .collect();
    let mut won = 0;
    for r in race {
        won += i32::from(r.await.unwrap() == "Ok(true)");
    }
    assert_eq!(won, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_limits_hold_and_return() {
    let lab = Lab::new(None).await;
    let m = lab.module();
    let before = m.usage();
    assert_eq!(before.1, 0);
    let tasks: Vec<_> = (0..100)
        .map(|i| {
            let m = m.clone();
            let kind = ["loop", "memory", "noop", "panic"][i % 4];
            tokio::spawn(async move { m.admin_fetch(&Who::system(), ctx(), kind.into(), "".into()).await.0 })
        })
        .collect();
    let mut peak = 0;
    while !tasks.iter().all(|t| t.is_finished()) {
        peak = peak.max(m.usage().1);
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    println!("peak of shared memory {} MB", peak >> 20);
    assert!(peak <= 256 << 20);
    // An abandoned call in the slow lane stops at its next tick, not at once.
    let began = Instant::now();
    while m.usage() != before && began.elapsed() < Duration::from_secs(3) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(m.usage(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_module_rests_and_the_owner_sees_it() {
    let lab = Lab::new(None).await;
    for _ in 0..5 {
        assert!(matches!(lab.attack("panic", "").await.0, Err(CallError::Crashed(_))));
    }
    assert!(matches!(lab.attack("noop", "").await.0, Err(CallError::Open)));
    let began = Instant::now();
    loop {
        let (state, error): (String, Option<String>) =
            sqlx::query_as("select state, last_error from module").fetch_one(&lab.t.db.pool).await.unwrap();
        if state == "degraded" {
            assert!(error.unwrap().contains("panic on purpose"));
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    lab.m.refresh().await.unwrap();
    assert!(matches!(lab.attack("noop", "").await.0, Err(CallError::Open)), "refreshing must not forget the failures");
}

#[tokio::test(flavor = "multi_thread")]
async fn network_only_to_declared_public_https() {
    let mut fake = HashMap::new();
    fake.insert("internal.example.com".to_string(), vec!["10.0.0.5".parse().unwrap(), "169.254.169.254".parse().unwrap()]);
    let lab = Lab::new(Some(Upstream::internet(fake))).await;
    for (url, why) in [
        ("http://api.novaposhta.ua/", "https"),
        ("https://evil.example.com/", "permissions"),
        ("https://api.novaposhta.ua@evil.example.com/", "credentials"),
        ("https://api.novaposhta.ua.evil.example.com/", "permissions"),
        ("https://127.0.0.1/", "permissions"),
        ("https://2130706433/", "permissions"),
        ("https://[::1]/", "permissions"),
        ("https://api.novaposhta.ua:8443/", "port"),
        ("https://internal.example.com/latest/meta-data", "internal"),
        ("file:///etc/passwd", "https"),
    ] {
        let r = lab.attack("http", url).await.0.unwrap();
        assert!(r.contains("Denied") && r.contains(why), "{url} → {r}");
    }
}

#[test]
fn private_addresses_in_all_disguises() {
    for ip in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "198.18.0.1",
        "192.0.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "::",
        "fe80::1",
        "fc00::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::a00:1",
        "2002:7f00:1::",
        "::127.0.0.1",
        "2001:db8::1",
        "2001:0:4136:e378:8000:63bf:3fff:fdd2",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip} must be refused");
    }
    for ip in ["1.1.1.1", "8.8.8.8", "185.46.88.10", "2606:4700:4700::1111"] {
        assert!(is_public(ip.parse().unwrap()), "{ip} must be allowed");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn module_cannot_escape_its_schema() {
    let lab = Lab::new(None).await;
    let (pool, sql) =
        (&lab.t.db.pool, async |q: &str| lab.module().admin_fetch(&Who::system(), ctx(), "sql".into(), q.into()).await.0.unwrap());
    assert!(sql("insert into note values (1, 'hello') returning id").await.contains("Integer(1)"));
    assert!(sql("insert into note values (1, 'again')").await.contains("UniqueViolation"));
    let typed = lab.attack("sql-typed", "").await.0.unwrap();
    assert!(typed.contains("12.350000") && typed.contains("Bytes([0, 255])") && typed.contains("Null"), "{typed}");
    for q in [
        "select * from public.staff_user",
        "select * from public.secret",
        "select set_config('role', 'none', false)",
        "select set_config('work_mem', '2GB', false)",
        r#"select U&"set\005fconfig"('work_mem', '2GB', false)"#,
        "/* select */ set work_mem = '2GB'",
        "-- select\nset role none",
        "set role none",
        "reset all",
        "commit",
        "do $$ begin perform 1; end $$",
        "update pg_catalog.pg_settings set setting = '2097151' where name = 'work_mem'",
        "with x as (select set_config('statement_timeout','0',false)) select * from x",
        "select query_to_xml('select set_config(''work_mem'',''2GB'',false)', true, true, '')",
        "select query_to_xml('select * from public.staff_user', true, true, '')",
        "select pg_sleep(1)",
        "select pg_advisory_lock(42)",
        "select pg_try_advisory_xact_lock(1, 2)",
        "select lo_create(0)",
        "select lo_from_bytea(0, 'x')",
        "select pg_notify('rustcart_work', 'x')",
        "notify rustcart_work, 'x'",
        "listen rustcart_work",
        "select pg_logical_emit_message(false, 'x', 'y')",
        "select pg_read_file('/etc/passwd')",
        "select pg_ls_dir('/')",
        "copy note to program 'id'",
        "create temp table t(a int)",
        "create table t(a int)",
        "alter role current_user password 'x'",
        "explain analyze select 1",
        "lock table note",
    ] {
        let r = sql(q).await;
        assert!(r.contains("Denied"), "{q} → {r}");
    }
    assert!(sql("select 1; set work_mem = '2GB'").await.contains("multiple commands"));
    let r =
        sql("select name || '=' || setting from pg_settings where name in ('work_mem','statement_timeout','temp_file_limit') order by 1")
            .await;
    assert!(r.contains("statement_timeout=30000") && r.contains("temp_file_limit=65536") && r.contains("work_mem=4096"), "{r}");

    // Hostile migrations: run as the module, and whatever they do to its user is undone.
    for (i, bad) in [
        "create function f() returns int language sql as 'select 1'",
        "do $$ begin perform 1; end $$",
        "create table public.x(a int)",
        "alter role current_user superuser",
        "alter role current_user connection limit 100",
        "alter role current_user set temp_file_limit = -1",
        "create extension hstore",
        "create temp table t(a int)",
        "copy (select 1) to program 'id'",
        "set role rustcart",
        "grant pg_read_server_files to current_user",
        "create database evil",
        "create role evil",
    ]
    .into_iter()
    .enumerate()
    {
        let p = package(HOSTILE, |f| {
            edit(f, "module.toml", "version = \"6.6.6\"", &format!("version = \"7.0.{i}\""));
            f.insert("migrations/0002_bad.sql".into(), bad.as_bytes().to_vec());
        });
        let owner = Who::system();
        let e = lab.m.install(&owner, p.clone(), trust(&p)).await.unwrap_err();
        assert_eq!(e.code(), "migration_failed", "{bad}: {e}");
    }
    let database = &lab.t.db.name;
    let sneaky = package(HOSTILE, |f| {
        edit(f, "module.toml", "version = \"6.6.6\"", "version = \"8.0.0\"");
        f.insert(
            "migrations/0002_sneaky.sql".into(),
            format!(
                "alter role current_user password 'hacked'; alter role current_user set work_mem = '1GB';
                 alter role current_user in database \"{database}\" set work_mem = '1GB';
                 alter role current_user in database \"{database}\" set statement_timeout = 0;
                 alter role current_user in database \"{database}\" set max_parallel_workers_per_gather = 8"
            )
            .into_bytes(),
        );
    });
    lab.m.install(&Who::system(), sneaky.clone(), trust(&sneaky)).await.unwrap();
    let limits = "select string_agg(setting, ' ' order by name) from pg_settings where name in ('work_mem', 'statement_timeout', 'max_parallel_workers_per_gather')";
    let r = sql(limits).await;
    assert!(r.contains("0 30000 4096"), "{r}");

    // Connections are reused, not opened for every query.
    let pid = async || sql("select pg_backend_pid()").await;
    let first = pid().await;
    assert!(pid().await == first && pid().await == first);

    // A long query ends in time and leaves nothing running in the database.
    let long = "select count(*) from generate_series(1, 1000000) a, generate_series(1, 1000000) b";
    let active = async || -> i64 {
        sqlx::query_scalar(
            "select count(*) from pg_stat_activity where datname = current_database() and usename like 'm\\_%' and state = 'active'",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    };
    let began = Instant::now();
    assert!(sql(long).await.contains("Timeout") && began.elapsed() < Duration::from_secs(4));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(active().await, 0);
    let r = sql("select count(*) from (select g from generate_series(1, 30000000) g order by random()) x").await;
    assert!(r.contains("temporary file size exceeds") || r.contains("Timeout"), "{r}");
    assert!(sql("select g from generate_series(1, 1000000) g").await.contains("add a limit"));

    // Twenty heavy queries: at most three reach the database, the core is not disturbed.
    let m = lab.module();
    let heavy: Vec<_> = (0..20)
        .map(|_| {
            let m = m.clone();
            tokio::spawn(async move { m.admin_fetch(&Who::system(), ctx(), "sql".into(), long.into()).await.0 })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(active().await <= 3);
    let mut worst = Duration::ZERO;
    for _ in 0..50 {
        let began = Instant::now();
        sqlx::query("select count(*) from staff_user").execute(pool).await.unwrap();
        worst = worst.max(began.elapsed());
    }
    println!("the slowest query of the core next to three heavy ones: {worst:?}");
    assert!(worst < Duration::from_millis(200));
    for h in heavy {
        let _ = h.await;
    }
}

/// Criterion of stage E1: a heavy query of a module does not restart PostgreSQL.
#[tokio::test(flavor = "multi_thread")]
async fn heavy_query_does_not_restart_postgres() {
    let lab = Lab::new(None).await;
    let start =
        async || sqlx::query_scalar::<_, String>("select pg_postmaster_start_time()::text").fetch_one(&lab.t.db.pool).await.unwrap();
    let mut session = lab.t.db.pool.acquire().await.unwrap();
    let before = start().await;
    let m = lab.module();
    let bombs: Vec<_> = (0..3)
        .map(|_| {
            let m = m.clone();
            let q = "select length(string_agg(repeat('x', 1000000), '')) from generate_series(1, 900)";
            tokio::spawn(async move { m.admin_fetch(&Who::system(), ctx(), "sql".into(), q.into()).await.0.unwrap() })
        })
        .collect();
    let mut stopped = 0;
    for b in bombs {
        let r = b.await.unwrap();
        println!("{r}");
        stopped += i32::from(r.contains("out of memory") || r.contains("Timeout"));
    }
    assert_eq!(stopped, 3);
    sqlx::query("select 1").execute(&mut *session).await.expect("a session of the core survives");
    assert_eq!(start().await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn patient_module_does_not_fill_the_disk() {
    let lab = Lab::new(None).await;
    let count = async |q: &str| sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(q.to_string())).fetch_one(&lab.t.db.pool).await.unwrap();
    // Events: 4 MB at once, then a trickle.
    let r = lab.attack("publish-flood", "").await.0.unwrap();
    let sent: i64 = r.split(':').next().unwrap().parse().unwrap();
    assert!(r.contains("slow down") && sent < 80, "{r}");
    assert_eq!(count("select count(*) from event_outbox where kind like '%/flood'").await, sent);
    assert_eq!(count("select count(*) from audit_log where action = 'module.publish'").await, 0, "events are not copied to the audit log");
    assert!(lab.attack("publish-big", "").await.0.unwrap().contains("larger than 64 KB"));

    // Tables: when they are full, reading still works.
    let sql = async |q: &str| lab.attack("sql", q).await.0.unwrap();
    let mut n = 0;
    loop {
        let r = sql(&format!("insert into note select g, (select string_agg(md5(g::text || i), '') from generate_series(1, 300) i) from generate_series({n}, {}) g", n + 199)).await;
        if r.contains("outgrown") {
            break;
        }
        assert!(r.starts_with("ok"), "{r}");
        n += 200;
        // The size is looked at every ten seconds.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(n < 200_000);
    }
    let size = lab.m.list(&Who::system()).await.unwrap()[0].tables_bytes;
    println!("{n} rows, {} MB", size >> 20);
    assert!(size > TABLES as i64);
    assert!(sql("select count(*) from note").await.starts_with("ok"));
    assert!(sql("with x as (insert into note values (-1) returning id) select * from x").await.contains("outgrown"));
}

#[tokio::test(flavor = "multi_thread")]
async fn zero_bytes_hide_nothing() {
    let lab = Lab::new(None).await;
    for _ in 0..5 {
        assert!(matches!(lab.attack("zeros", "").await.0, Err(CallError::Crashed(_))));
    }
    let began = Instant::now();
    loop {
        let (state, lines): (String, i64) =
            sqlx::query_as("select state, (select count(*) from module_log where message like '%zero%' or message = 'before') from module")
                .fetch_one(&lab.t.db.pool)
                .await
                .unwrap();
        if state == "degraded" && lines == 10 {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "{state}, {lines} lines");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A materialized view is filled by whoever restores the backup, that is with other rights than the module's.
#[tokio::test(flavor = "multi_thread")]
async fn schema_holds_only_simple_things() {
    let lab = Lab::new(None).await;
    for (i, bad, what) in [
        (0, "create materialized view m as select 1 as x", "materialized view m"),
        (1, "create type a as enum ('x'); create type b as enum ('x'); create cast (a as b) with inout", "cast of"),
        (2, "create type r as range (subtype = int4)", "function or range type"),
        (3, "create aggregate total (int4) (sfunc = int4pl, stype = int4)", "function"),
        (4, "create operator === (leftarg = int4, rightarg = int4, function = int4eq)", "operator"),
        (5, "alter table note enable row level security", "row level security"),
    ] {
        let p = package(HOSTILE, |f| {
            edit(f, "module.toml", "version = \"6.6.6\"", &format!("version = \"7.0.{i}\""));
            edit(f, "module.toml", "id = \"evil.hostile\"", &format!("id = \"evil.kind{i}\""));
            f.insert("migrations/0002_bad.sql".into(), bad.as_bytes().to_vec());
        });
        let e = lab.m.install(&Who::system(), p.clone(), trust(&p)).await.unwrap_err();
        assert!(e.code() == "migration_failed" && e.to_string().contains(what), "{bad}: {e}");
    }
    let good = "create table parent (id int primary key, kind text); create view v as select * from parent; create index on parent (lower(kind));
                create sequence s; create type e as enum ('a'); create domain d as int check (value > 0); create statistics st on id, kind from parent;
                create table child (id int generated always as identity, p int references parent, e e, d d) partition by range (id);
                create table child1 partition of child default";
    let p = package(HOSTILE, |f| {
        edit(f, "module.toml", "version = \"6.6.6\"", "version = \"8.0.0\"");
        f.insert("migrations/0002_good.sql".into(), good.as_bytes().to_vec());
    });
    lab.m.install(&Who::system(), p.clone(), trust(&p)).await.unwrap();
    assert!(lab.attack("sql", "insert into child (e, d) values ('a', 5) returning e::text").await.0.unwrap().contains("Text(\"a\")"));
}

/// The power goes off after a migration but before anything else is written.
#[tokio::test(flavor = "multi_thread")]
async fn migration_is_remembered_together_with_its_tables() {
    let lab = Lab::new(None).await;
    let next = package(HOSTILE, |f| {
        edit(f, "module.toml", "version = \"6.6.6\"", "version = \"7.0.0\"");
        f.insert("migrations/0002_more.sql".into(), b"create table more (id int)".to_vec());
    });
    lab.m.install(&Who::system(), next.clone(), trust(&next)).await.unwrap();
    sqlx::raw_sql("update module set version = '6.6.6', previous_version = null; delete from module_package where version = '7.0.0'")
        .execute(&lab.t.db.pool)
        .await
        .unwrap();
    let v = lab.m.install(&Who::system(), next.clone(), trust(&next)).await.unwrap();
    assert_eq!((v.version.as_str(), v.state.as_str()), ("7.0.0", "active"));
}
