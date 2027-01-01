//! Jobs, events and the schedule, including workers killed without warning.

#![allow(clippy::unwrap_used)]

use futures::future::BoxFuture;
use rc_app::queue::{NewJob, enqueue};
use rc_app::testing::TestApp;
use rc_app::worker::{EventRecord, JobError, Lease, Subscriber, Worker, who};
use rc_app::*;
use rc_infra::{Files, Keyring};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Has no unique key on purpose: a double effect must be visible, not swallowed.
const TABLES: &str = "create table effect (job uuid not null); create table outside (job uuid not null);";

struct Effect(Uuid);
impl Command for Effect {
    type Output = ();
    const NAME: &'static str = "test.effect";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query("insert into effect values ($1)").bind(self.0).execute(&mut *ctx.db).await?;
        Ok(())
    }
}
fn effect_worker(app: App, lease: Duration) -> Worker {
    Worker::new(app, 8, lease).job("test.effect", |app, job, lease| {
        Box::pin(async move {
            // Stands for a call to an outside service: may repeat, unlike the effect in our database.
            sqlx::query("insert into outside values ($1)").bind(job.id).execute(&app.db).await?;
            app.execute_leased(&who(lease), &Effect(job.id), lease).await?;
            Ok(())
        })
    })
}

/// Not a test: the body of a worker process that `killed_workers_lose_and_repeat_nothing` starts and kills.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn child_worker() {
    let Ok(name) = std::env::var("RUSTCART_CHILD_DB") else { return };
    let db = rc_db::connect(rc_db::testing::server().database(&name), 12).await.unwrap();
    let files = Files::local(&std::env::temp_dir().join("child")).unwrap();
    let app = App::new(db, Arc::new(rc_kernel::SystemClock), Keyring::generate(), files);
    effect_worker(app, Duration::from_secs(2)).run(CancellationToken::new()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_workers_lose_and_repeat_nothing() {
    const JOBS: i64 = 10_000;
    let t = TestApp::new().await;
    sqlx::raw_sql(TABLES).execute(&t.db.pool).await.unwrap();
    sqlx::query(
        "insert into job (id, kind, payload, max_attempts) select gen_random_uuid(), 'test.effect', '{}', 1000 from generate_series(1, $1)",
    )
    .bind(JOBS as i32)
    .execute(&t.db.pool)
    .await
    .unwrap();
    let start = || {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "child_worker", "--ignored"])
            .env("RUSTCART_CHILD_DB", &t.db.name)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut children = vec![start(), start(), start()];
    let (began, mut kills) = (Instant::now(), 0);
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let left: i64 = sqlx::query_scalar("select count(*) from job where status <> 'done'").fetch_one(&t.db.pool).await.unwrap();
        if left == 0 {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(120), "{left} jobs are stuck");
        // Let the last ones finish in peace, otherwise the test never ends.
        if left > JOBS / 20 {
            let i = kills % children.len();
            children[i].kill().unwrap(); // SIGKILL
            children[i].wait().unwrap();
            children[i] = start();
            kills += 1;
        }
    }
    for c in &mut children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let (total, distinct, outside, dead): (i64, i64, i64, i64) = sqlx::query_as(
        "select count(*), count(distinct job), (select count(*) from outside), (select count(*) from job where status = 'dead') from effect",
    )
    .fetch_one(&t.db.pool)
    .await
    .unwrap();
    println!("{JOBS} jobs, {kills} kills, {} attempts interrupted, {:?}", outside - JOBS, began.elapsed());
    assert_eq!((total, distinct, dead), (JOBS, JOBS, 0));
    assert!(kills >= 5 && outside > JOBS, "the test must really interrupt work: {kills} kills, {outside} attempts");
}

type Seen = Arc<Mutex<HashMap<Uuid, Vec<i64>>>>;
struct Flaky {
    name: &'static str,
    seen: Seen,
    calls: AtomicU32,
}
impl Subscriber for Flaky {
    fn name(&self) -> String {
        self.name.into()
    }
    fn deliver<'a>(&'a self, _: &'a App, e: &'a EventRecord, _: &'a Lease) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_micros(rand::random_range(0..2000))).await;
            // The first event of every entity fails for a while, later ones fail at random.
            if rand::random_bool(if e.sequence == 1 { 0.8 } else { 0.3 }) {
                return Err(JobError::Retry("flaky".into()));
            }
            self.seen.lock().unwrap().entry(e.aggregate_id).or_default().push(e.sequence);
            Ok(())
        })
    }
}

struct Touch(Uuid);
impl Command for Touch {
    type Output = ();
    const NAME: &'static str = "test.touch";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        ctx.emit(Event { kind: "test.touched".into(), entity: ("thing", self.0), store: None, payload: json!({}) }).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn events_of_one_entity_stay_in_order() {
    const ENTITIES: usize = 40;
    const EVENTS: i64 = 15;
    let t = TestApp::new().await;
    let stop = CancellationToken::new();
    let seen: [Seen; 2] = Default::default();
    let mut workers = Vec::new();
    for _ in 0..3 {
        let mut w = Worker::new(t.app.clone(), 8, Duration::from_secs(10)).first_pause(Duration::from_millis(2));
        for (i, name) in ["a", "b"].into_iter().enumerate() {
            w = w.subscriber(Arc::new(Flaky { name, seen: seen[i].clone(), calls: AtomicU32::new(0) }), &["test.touched"]);
        }
        workers.push(tokio::spawn(w.run(stop.clone())));
    }
    let things: Vec<Uuid> = (0..ENTITIES).map(|_| Uuid::now_v7()).collect();
    // Events appear while workers are already running, several transactions per entity at once.
    let writers: Vec<_> = (0..EVENTS)
        .map(|_| {
            let (app, things) = (t.app.clone(), things.clone());
            tokio::spawn(async move {
                for id in things {
                    app.execute(&Who::system(), &Touch(id)).await.unwrap();
                }
            })
        })
        .collect();
    for w in writers {
        w.await.unwrap();
    }
    let began = Instant::now();
    loop {
        let left: i64 = sqlx::query_scalar(
            "select (select count(*) from event_outbox where dispatched_at is null) + (select count(*) from event_delivery where status = 'pending')",
        )
        .fetch_one(&t.db.pool)
        .await
        .unwrap();
        if left == 0 {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "{left} deliveries are stuck");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    stop.cancel();
    for w in workers {
        w.await.unwrap();
    }
    let dead: i64 = sqlx::query_scalar("select count(*) from event_delivery where status = 'dead'").fetch_one(&t.db.pool).await.unwrap();
    for s in seen {
        let s = s.lock().unwrap();
        assert_eq!(s.len(), ENTITIES);
        let delivered: i64 = s.values().map(|v| v.len() as i64).sum();
        assert!(s.values().all(|v| v.is_sorted_by(|a, b| a < b)), "{s:?}");
        assert!(delivered + dead >= ENTITIES as i64 * EVENTS);
    }
}

/// The first event is stuck in the hands of a slow dispatcher, the second one is already copied to subscribers.
#[tokio::test(flavor = "multi_thread")]
async fn later_event_waits_for_an_earlier_one_that_is_not_dispatched_yet() {
    let t = TestApp::new().await;
    let id = Uuid::now_v7();
    for _ in 0..2 {
        t.app.execute(&Who::system(), &Touch(id)).await.unwrap();
    }
    let mut slow = t.db.pool.begin().await.unwrap();
    sqlx::query("select from event_outbox where sequence = 1 for update").execute(&mut *slow).await.unwrap();

    struct Record(Seen);
    impl Subscriber for Record {
        fn name(&self) -> String {
            "record".into()
        }
        fn deliver<'a>(&'a self, _: &'a App, e: &'a EventRecord, _: &'a Lease) -> BoxFuture<'a, Result<(), JobError>> {
            self.0.lock().unwrap().entry(e.aggregate_id).or_default().push(e.sequence);
            Box::pin(async { Ok(()) })
        }
    }
    let seen: Seen = Default::default();
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 2, Duration::from_secs(5)).subscriber(Arc::new(Record(seen.clone())), &["test.touched"]);
    let run = tokio::spawn(w.run(stop.clone()));
    until("the second event is dispatched", async || {
        sqlx::query_scalar::<_, i64>("select count(*) from event_delivery where sequence = 2").fetch_one(&t.db.pool).await.unwrap() == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(seen.lock().unwrap().is_empty(), "the second event must wait");
    slow.rollback().await.unwrap();
    until("both are delivered", async || seen.lock().unwrap().get(&id).is_some_and(|s| s.len() == 2)).await;
    assert_eq!(seen.lock().unwrap()[&id], [1, 2]);
    stop.cancel();
    run.await.unwrap();
}

async fn status(t: &TestApp, id: Uuid) -> (String, i32) {
    sqlx::query_as("select status, attempts from job where id = $1").bind(id).fetch_one(&t.db.pool).await.unwrap()
}
async fn until(what: &str, mut ok: impl AsyncFnMut() -> bool) {
    let began = Instant::now();
    while !ok().await {
        assert!(began.elapsed() < Duration::from_secs(15), "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_retry_then_wait_for_a_person() {
    let t = TestApp::new().await;
    let owner = t.owner().await;
    let mut db = t.db.pool.acquire().await.unwrap();
    let job = |kind: &str, n| NewJob { max_attempts: n, ..NewJob::new(kind, json!({})) };
    let retry = enqueue(&mut db, job("test.retry", 3)).await.unwrap().unwrap();
    let fatal = enqueue(&mut db, job("test.fatal", 3)).await.unwrap().unwrap();
    let healed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h = healed.clone();
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 2, Duration::from_secs(5))
        .first_pause(Duration::from_millis(5))
        .job("test.retry", move |_, _, _| {
            let ok = h.load(Ordering::Relaxed);
            Box::pin(async move { if ok { Ok(()) } else { Err(JobError::Retry("not yet".into())) } })
        })
        .job("test.fatal", |_, _, _| Box::pin(async { Err(JobError::Fatal("never".into())) }));
    let run = tokio::spawn(w.run(stop.clone()));
    until("both give up", async || status(&t, retry).await == ("dead".into(), 3) && status(&t, fatal).await == ("dead".into(), 1)).await;
    let page = t.app.query(&owner, &system::GetHealth).await.unwrap();
    assert_eq!(page.failed.len(), 2);
    healed.store(true, Ordering::Relaxed);
    t.app.execute(&owner, &system::ResolveFailed { id: format!("job:{retry}"), retry: true }).await.unwrap();
    until("retried by hand", async || status(&t, retry).await.0 == "done").await;
    t.app.execute(&owner, &system::ResolveFailed { id: format!("job:{fatal}"), retry: false }).await.unwrap();
    assert!(t.app.query(&owner, &system::GetHealth).await.unwrap().failed.is_empty());
    stop.cancel();
    run.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn equal_jobs_collapse_only_while_waiting() {
    let t = TestApp::new().await;
    let mut db = t.db.pool.acquire().await.unwrap();
    let job = || NewJob::new("test.slow", json!({})).unique("product:1");
    let first = enqueue(&mut db, job()).await.unwrap().unwrap();
    assert!(enqueue(&mut db, job()).await.unwrap().is_none(), "an equal one is already waiting");
    let (now, most) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let stop = CancellationToken::new();
    let runs: Vec<_> = (0..2)
        .map(|_| {
            let (now, most) = (now.clone(), most.clone());
            let w = Worker::new(t.app.clone(), 4, Duration::from_secs(5)).job("test.slow", move |_, _, _| {
                let (now, most) = (now.clone(), most.clone());
                Box::pin(async move {
                    most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    now.fetch_sub(1, Ordering::SeqCst);
                    Ok(())
                })
            });
            tokio::spawn(w.run(stop.clone()))
        })
        .collect();
    until("the first one starts", async || status(&t, first).await.0 == "running").await;
    let second = enqueue(&mut db, job()).await.unwrap().expect("data may have changed since the first one read it");
    until("the second one is done", async || status(&t, second).await.0 == "done").await;
    assert_eq!(most.load(Ordering::SeqCst), 1, "never two at once");
    stop.cancel();
    for r in runs {
        r.await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn long_job_keeps_its_lease_and_a_stolen_one_changes_nothing() {
    let t = TestApp::new().await;
    sqlx::raw_sql(TABLES).execute(&t.db.pool).await.unwrap();
    let mut db = t.db.pool.acquire().await.unwrap();
    let long = enqueue(&mut db, NewJob::new("test.long", json!({}))).await.unwrap().unwrap();
    let stolen = enqueue(&mut db, NewJob::new("test.stolen", json!({}))).await.unwrap().unwrap();
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 2, Duration::from_millis(600))
        .job("test.long", |_, _, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                Ok(())
            })
        })
        .job("test.stolen", |app, job, lease| {
            Box::pin(async move {
                // Pretend this worker froze and another one has taken the job over.
                sqlx::query("update job set attempts = attempts + 100 where id = $1 and attempts = 1")
                    .bind(job.id)
                    .execute(&app.db)
                    .await?;
                Ok(app.execute_leased(&who(lease), &Effect(job.id), lease).await?)
            })
        });
    let run = tokio::spawn(w.run(stop.clone()));
    until("the long one is done", async || status(&t, long).await.0 == "done").await;
    assert_eq!(status(&t, long).await.1, 1, "one attempt in spite of a short lease");
    let effects: i64 = sqlx::query_scalar("select count(*) from effect where job = $1").bind(stolen).fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(effects, 0);
    stop.cancel();
    run.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn schedule_fires_once_for_all_missed_runs() {
    let t = TestApp::new().await;
    system::ensure_schedules(&t.app).await.unwrap();
    system::ensure_schedules(&t.app).await.unwrap();
    let kinds: Vec<String> = sqlx::query_scalar("select kind from schedule order by kind").fetch_all(&t.db.pool).await.unwrap();
    assert_eq!(kinds, ["core.backup", "core.check_payments", "core.cleanup", "core.expire_orders"]);
    sqlx::query("update schedule set next_run_at = now() - interval '9 days' where kind = 'core.cleanup'")
        .execute(&t.db.pool)
        .await
        .unwrap();
    let stop = CancellationToken::new();
    let runs: Vec<_> =
        (0..3).map(|_| tokio::spawn(system::register(Worker::new(t.app.clone(), 2, Duration::from_secs(5))).run(stop.clone()))).collect();
    until("cleanup is done", async || {
        sqlx::query_scalar::<_, i64>("select count(*) from job where kind = 'core.cleanup' and status = 'done'")
            .fetch_one(&t.db.pool)
            .await
            .unwrap()
            == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    // Another schedule may have its minute just now.
    let n: i64 = sqlx::query_scalar("select count(*) from job where kind = 'core.cleanup'").fetch_one(&t.db.pool).await.unwrap();
    assert_eq!(n, 1);
    stop.cancel();
    for r in runs {
        r.await.unwrap();
    }
}

#[test]
fn daylight_saving_does_not_shift_the_schedule() {
    let at = |s: &str| s.parse::<rc_app::Time>().unwrap();
    let next = |after| worker::next_run("0 9 * * *", "Europe/Kyiv", at(after)).unwrap();
    assert_eq!(next("2026-03-27T12:00:00Z"), at("2026-03-28T07:00:00Z"));
    assert_eq!(next("2026-03-28T12:00:00Z"), at("2026-03-29T06:00:00Z"));
    assert!(worker::next_run("0 9 * *", "UTC", at("2026-03-28T12:00:00Z")).is_err());
}

/// A slow command inside of the job's own transaction, which holds the row of the job.
struct Slow(Uuid);
impl Command for Slow {
    type Output = ();
    const NAME: &'static str = "test.slow";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        tokio::time::sleep(Duration::from_secs(2)).await;
        Effect(self.0).run(ctx).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn renewing_the_lease_does_not_block_the_job() {
    let t = TestApp::new().await;
    sqlx::raw_sql(TABLES).execute(&t.db.pool).await.unwrap();
    let id = enqueue(&mut t.db.pool.acquire().await.unwrap(), NewJob::new("test.slow", json!({}))).await.unwrap().unwrap();
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 2, Duration::from_millis(600))
        .job("test.slow", |app, job, lease| Box::pin(async move { Ok(app.execute_leased(&who(lease), &Slow(job.id), lease).await?) }));
    let run = tokio::spawn(w.run(stop.clone()));
    until("the slow one is done", async || status(&t, id).await.0 == "done").await;
    assert_eq!(status(&t, id).await.1, 1);
    stop.cancel();
    run.await.unwrap();
}

struct Clumsy;
impl Subscriber for Clumsy {
    fn name(&self) -> String {
        "clumsy".into()
    }
    fn deliver<'a>(&'a self, _: &'a App, _: &'a EventRecord, _: &'a Lease) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { panic!("fell\0over") })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn panic_counts_as_a_failed_attempt() {
    let t = TestApp::new().await;
    let id = enqueue(&mut t.db.pool.acquire().await.unwrap(), NewJob { max_attempts: 2, ..NewJob::new("test.panic", json!({})) })
        .await
        .unwrap()
        .unwrap();
    t.app.execute(&Who::system(), &Touch(Uuid::now_v7())).await.unwrap();
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 4, Duration::from_secs(10))
        .first_pause(Duration::from_millis(1))
        .job("test.panic", |_, _, _| Box::pin(async { panic!("fell\0over") }))
        .subscriber(Arc::new(Clumsy), &["test.touched"]);
    let run = tokio::spawn(w.run(stop.clone()));
    until("both have given up", async || {
        let (state, error): (String, Option<String>) =
            sqlx::query_as("select status, last_error from event_delivery").fetch_optional(&t.db.pool).await.unwrap().unwrap_or_default();
        status(&t, id).await == ("dead".into(), 2) && state == "dead" && error.unwrap().contains("fellover")
    })
    .await;
    stop.cancel();
    run.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn sleeping_modules_leave_room_for_the_shop() {
    let t = TestApp::new().await;
    let mut db = t.db.pool.acquire().await.unwrap();
    for i in 0..40 {
        let module = if i % 2 == 0 { "a.one" } else { "b.two" };
        enqueue(&mut db, NewJob::new(worker::MODULE_TASK, json!({ "module": module, "task": "sleep" }))).await.unwrap();
    }
    let running = worker::RunningModules::default();
    running.set(["a.one", "b.two", "c.three"].map(|id| worker::ModuleWork { id: id.into(), subscriber: None }).into());
    let stop = CancellationToken::new();
    let w = Worker::new(t.app.clone(), 8, Duration::from_secs(30))
        .modules(running)
        .job(worker::MODULE_TASK, |_, _, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(3)).await;
                Ok(())
            })
        })
        .job("test.quick", |_, _, _| Box::pin(async { Ok(()) }));
    let run = tokio::spawn(w.run(stop.clone()));
    let busy = async || -> Vec<(String, i64)> {
        sqlx::query_as("select payload->>'module', count(*) from job where status = 'running' group by 1 order by 1")
            .fetch_all(&t.db.pool)
            .await
            .unwrap()
    };
    until("modules have taken their share", async || busy().await == [("a.one".into(), 2), ("b.two".into(), 2)]).await;
    let began = Instant::now();
    let id = enqueue(&mut db, NewJob::new("test.quick", json!({}))).await.unwrap().unwrap();
    until("the shop's own job is done", async || status(&t, id).await.0 == "done").await;
    assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
    stop.cancel();
    run.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_broken_schedule_does_not_stop_the_others() {
    let t = TestApp::new().await;
    for cron in ["0 0 1 1 * 2020", "* * * * * *", "0 0 0 1 1 * 2027"] {
        assert!(worker::next_run(cron, "UTC", rc_app::Time::now()).is_err(), "{cron}: five fields only");
    }
    system::ensure_schedules(&t.app).await.unwrap();
    sqlx::raw_sql(
        "insert into schedule (id, kind, cron, timezone, next_run_at) values (gen_random_uuid(), 'broken', '0 0 0 1 1 * 2020', 'UTC', now() - interval '2 days');
         update schedule set next_run_at = now() - interval '1 day' where kind = 'core.cleanup';
         insert into job (id, kind, payload, status, attempts, locked_by, locked_until) values (gen_random_uuid(), 'test.lost', '{}', 'running', 1, 'dead', now() - interval '1 hour')",
    )
    .execute(&t.db.pool)
    .await
    .unwrap();
    let stop = CancellationToken::new();
    let w = system::register(Worker::new(t.app.clone(), 2, Duration::from_secs(5))).job("test.lost", |_, _, _| Box::pin(async { Ok(()) }));
    let run = tokio::spawn(w.first_pause(Duration::from_millis(1)).run(stop.clone()));
    until("the rest of the schedule and the rescue work", async || {
        let done: Vec<String> =
            sqlx::query_scalar("select kind from job where status = 'done' order by kind").fetch_all(&t.db.pool).await.unwrap();
        done == ["core.cleanup", "test.lost"]
    })
    .await;
    let on: bool = sqlx::query_scalar("select enabled from schedule where kind = 'broken'").fetch_one(&t.db.pool).await.unwrap();
    assert!(!on);
    stop.cancel();
    run.await.unwrap();
}
