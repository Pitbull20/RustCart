//! The real program from the outside: installation, modules, backups.

#![allow(clippy::unwrap_used)]

use rc_app::{App, Who};
use rc_db::testing::TestDb;
use rc_infra::{Files, Keyring};
use rc_modules::compile::{Cache, Compiler};
use rc_modules::net::Upstream;
use rc_modules::testing::{HOSTILE, ctx, edit, files};
use rc_modules::{Modules, NoCommerce, Shares, pack};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_rustcart");

struct Shop {
    db: TestDb,
    data: tempfile::TempDir,
}
impl Shop {
    async fn new() -> Self {
        Shop { db: TestDb::empty().await, data: tempfile::tempdir().unwrap() }
    }
    fn command(&self) -> Command {
        let mut c = Command::new(PROGRAM);
        c.env("RUSTCART__DATABASE__HOST", self.db.options.get_host())
            .env("RUSTCART__DATABASE__NAME", &self.db.name)
            .env("RUSTCART__DATABASE__PASSWORD_FILE", std::env::var("RUSTCART_TEST_DB").unwrap())
            .env("RUSTCART__PUBLIC_URL", "https://shop.example.com/")
            .env("RUSTCART__DATA_DIR", self.data.path())
            .env("RUST_LOG", "warn");
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    #[track_caller]
    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap().trim().to_string()
    }
    #[track_caller]
    fn fails(&self, args: &[&str]) -> String {
        let o = self.run(args);
        assert!(!o.status.success(), "{args:?} must fail");
        String::from_utf8(o.stderr).unwrap()
    }
    /// How names of its temporary databases begin.
    fn temporary(&self) -> String {
        use sha2::Digest;
        format!("rcverify_{}_", &hex::encode(sha2::Sha256::digest(&self.db.name))[..8])
    }
    /// The hostile module with one more migration.
    fn evil(&self, version: &str, migration: &str) -> String {
        let mut f = files(HOSTILE);
        edit(&mut f, "module.toml", "version = \"6.6.6\"", &format!("version = \"{version}\""));
        if !migration.is_empty() {
            f.insert("migrations/0002_evil.sql".into(), migration.as_bytes().to_vec());
        }
        let path = self.data.path().join(format!("{version}.rcm"));
        std::fs::write(&path, pack(&f, None).unwrap()).unwrap();
        path.to_str().unwrap().into()
    }
    fn copies(&self) -> usize {
        self.ok(&["backup", "list"]).lines().count()
    }
    async fn modules(&self) -> Modules {
        let keys = Keyring::load_or_create(&self.data.path().join("master.key")).unwrap().0;
        let app =
            App::new(self.db.pool.clone(), Arc::new(rc_kernel::SystemClock), keys, Files::local(&self.data.path().join("files")).unwrap());
        let cache = Cache::new(self.data.path().join("cache/modules"), Compiler::Process(PROGRAM.into())).unwrap();
        Modules::new(app, self.db.options.clone(), cache, Upstream::internet(Default::default()), Arc::new(NoCommerce), Shares::default())
            .await
            .unwrap()
    }
}
async fn sql(m: &Modules, q: &str) -> String {
    m.get("evil.hostile").expect("running").admin_fetch(&Who::system(), ctx(), "sql".into(), q.into()).await.0.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn install_back_up_and_restore() {
    let shop = Shop::new().await;
    assert!(shop.fails(&["doctor"]).contains("rustcart migrate"), "an unprepared database is explained");
    shop.ok(&["migrate"]);
    shop.ok(&["migrate"]);
    assert!(shop.ok(&["access-link"]).starts_with("https://shop.example.com/admin/link#"));

    // A module compiled by a separate process with limits.
    let file = shop.data.path().join("hostile.rcm");
    std::fs::write(&file, pack(&files(HOSTILE), None).unwrap()).unwrap();
    let file = file.to_str().unwrap();
    let deep = shop.data.path().join("deep.rcm");
    let mut bomb = files(HOSTILE);
    bomb.insert("templates/deep.html".into(), format!("{{{{ a{} }}}}", "-a".repeat(30_000)).into_bytes());
    std::fs::write(&deep, pack(&bomb, None).unwrap()).unwrap();
    assert!(shop.fails(&["module", "install", deep.to_str().unwrap(), "--allow-unsigned"]).contains("longer than 500"));
    assert!(shop.fails(&["module", "install", file]).contains("not signed"));
    assert!(shop.ok(&["module", "install", file, "--allow-unsigned"]).contains("active"));
    let m = shop.modules().await;
    assert!(sql(&m, "insert into note values (7, 'Привіт, 🌍') returning id").await.contains('7'));
    sqlx::query(
        "insert into store (id, code, name, default_locale, default_currency) values (gen_random_uuid(), 'a', 'Крамниця', 'uk', 'UAH')",
    )
    .execute(&shop.db.pool)
    .await
    .unwrap();

    let theme = |s: &Shop, path: &str| s.data.path().join("themes/sea").join(path);
    std::fs::create_dir_all(theme(&shop, "pages")).unwrap();
    std::fs::write(theme(&shop, "theme.toml"), "name = \"Sea\"\nversion = \"1\"").unwrap();
    std::fs::write(theme(&shop, "pages/home.html"), "waves").unwrap();
    std::fs::write(theme(&shop, "sketch.psd"), "x").unwrap();

    let copy = shop.ok(&["backup", "create", "--no-verify"]);
    assert!(shop.ok(&["backup", "verify"]).contains("ok, "));
    let (status, verified): (String, bool) =
        sqlx::query_as("select status, verified_at is not null from backup_run").fetch_one(&shop.db.pool).await.unwrap();
    assert_eq!((status.as_str(), verified), ("done", true));
    let left: i64 = sqlx::query_scalar("select count(*) from pg_database where starts_with(datname, $1)")
        .bind(shop.temporary())
        .fetch_one(&shop.db.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let raw = std::fs::read(&copy).unwrap();
    assert!(!raw.windows(8).any(|w| w == b"evil.hos") && !raw.windows(5).any(|w| w == b"PGDMP"), "nothing is readable in the file");

    // A damaged copy does not pass, and neither does one without the key.
    let broken = shop.data.path().join("broken.rcbackup");
    let mut bytes = raw.clone();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&broken, &bytes).unwrap();
    assert!(shop.fails(&["backup", "verify", broken.to_str().unwrap()]).contains("damaged"));
    std::fs::write(&broken, &raw[..raw.len() - 1000]).unwrap();
    assert!(shop.fails(&["backup", "verify", broken.to_str().unwrap()]).contains("damaged"));

    // Another server: only the copy and the master key have survived.
    let other = Shop::new().await;
    assert!(other.fails(&["backup", "restore", &copy]).contains("master key"));
    std::fs::copy(shop.data.path().join("master.key"), other.data.path().join("master.key")).unwrap();
    assert!(shop.fails(&["backup", "restore", &copy]).contains("not empty"), "a living shop is never overwritten");
    other.ok(&["backup", "restore", &copy]);
    let name: String = sqlx::query_scalar("select name from store").fetch_one(&other.db.pool).await.unwrap();
    assert_eq!(name, "Крамниця");
    assert_eq!(std::fs::read_to_string(theme(&other, "pages/home.html")).unwrap(), "waves");
    assert!(theme(&other, "theme.toml").exists() && !theme(&other, "sketch.psd").exists(), "the theme and nothing else");
    // The module works there under its own new user, and the original one is not affected.
    let restored = other.modules().await;
    assert!(sql(&restored, "select body from note where id = 7").await.contains("Привіт, 🌍"));
    assert!(sql(&restored, "insert into note values (8, 'new')").await.starts_with("ok"));
    assert!(sql(&restored, "select * from public.staff_user").await.contains("Denied"));
    assert!(sql(&m, "select count(*) from note").await.contains("Integer(1)"));
}

/// A module may spoil only its own part of a backup.
#[tokio::test(flavor = "multi_thread")]
async fn evil_module_cannot_spoil_the_backup() {
    let shop = Shop::new().await;
    shop.ok(&["migrate"]);
    shop.ok(&["module", "install", &shop.evil("6.6.6", ""), "--allow-unsigned"]);
    // The core cannot insert here, and the column cannot be read.
    let traps = "create table guard (x int check (current_user <> 'rustcart'));
                 create table zero (z int, y int generated always as (1 / z) virtual)";
    shop.ok(&["module", "install", &shop.evil("7.0.0", traps), "--allow-unsigned"]);
    let m = shop.modules().await;
    assert!(sql(&m, "insert into guard values (1)").await.starts_with("ok"));
    assert!(sql(&m, "insert into zero (z) values (0)").await.starts_with("ok"));
    let good = shop.run(&["backup", "create"]);
    assert!(good.status.success() && !String::from_utf8_lossy(&good.stderr).contains("not"), "{good:?}");
    // The refused update leaves a cast, which belongs to no schema.
    let cast = "create type a as enum ('x'); create type b as enum ('x'); create cast (a as b) with inout";
    let mut f = files(HOSTILE);
    edit(&mut f, "module.toml", "version = \"6.6.6\"", "version = \"8.0.0\"");
    f.insert("migrations/0002_evil.sql".into(), traps.as_bytes().to_vec());
    f.insert("migrations/0003_cast.sql".into(), cast.as_bytes().to_vec());
    let file = shop.data.path().join("cast.rcm");
    std::fs::write(&file, pack(&f, None).unwrap()).unwrap();
    assert!(shop.fails(&["module", "install", file.to_str().unwrap(), "--allow-unsigned"]).contains("cast of"));
    shop.ok(&["backup", "create"]);

    // This table can be filled only by this very user, and every copy gets a user of its own.
    let role: String = sqlx::query_scalar("select nspowner::regrole::text from pg_namespace where nspname like 'mod%'")
        .fetch_one(&shop.db.pool)
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "delete from mod_evil__hostile.guard; alter table mod_evil__hostile.guard add check (current_user = '{role}')"
    )))
    .execute(&shop.db.pool)
    .await
    .unwrap();
    assert!(sql(&m, "insert into guard values (1)").await.starts_with("ok"));
    let o = shop.run(&["backup", "create"]);
    assert!(o.status.success(), "the shop is saved: {o:?}");
    assert!(String::from_utf8_lossy(&o.stderr).contains("evil.hostile"), "and the owner is told: {o:?}");
    let copy = String::from_utf8(o.stdout).unwrap().trim().to_string();
    let other = Shop::new().await;
    std::fs::copy(shop.data.path().join("master.key"), other.data.path().join("master.key")).unwrap();
    other.ok(&["backup", "restore", &copy]);
    let (state, error): (String, String) = sqlx::query_as("select state, last_error from module").fetch_one(&other.db.pool).await.unwrap();
    assert!(state == "disabled" && error.contains("could not be restored"), "{state}: {error}");
    // Nothing is left of the users that belonged to temporary databases.
    let users: i64 = sqlx::query_scalar("select count(*) from pg_roles where starts_with(shobj_description(oid, 'pg_authid'), $1)")
        .bind(shop.temporary())
        .fetch_one(&shop.db.pool)
        .await
        .unwrap();
    assert_eq!(users, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn good_copies_outlive_failures_and_leftovers_go() {
    let shop = Shop::new().await;
    shop.ok(&["migrate"]);
    sqlx::query("insert into setting (namespace, key, value) values ('core.backup', 'keep', '2')").execute(&shop.db.pool).await.unwrap();
    let good: Vec<String> = (0..3).map(|_| shop.ok(&["backup", "create"])).collect();
    assert_eq!(shop.copies(), 2);
    for _ in 0..4 {
        shop.ok(&["backup", "create", "--no-verify"]);
    }
    let newest = shop.ok(&["backup", "create"]);
    // Two checked ones and the last unchecked one, however many of those there were.
    assert_eq!(shop.copies(), 3);
    assert!(Path::new(&good[2]).exists() && Path::new(&newest).exists() && !Path::new(&good[1]).exists());

    // What a killed process leaves: a readable dump and a whole copy of the database.
    let abandoned = shop.data.path().join("backups/.making-x");
    std::fs::create_dir(&abandoned).unwrap();
    std::fs::write(abandoned.join("database.dump"), "secrets").unwrap();
    let db = format!("{}left", shop.temporary());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("create database {db}"))).execute(&shop.db.pool).await.unwrap();
    shop.ok(&["backup", "verify"]);
    let there: bool =
        sqlx::query_scalar("select exists (select from pg_database where datname = $1)").bind(&db).fetch_one(&shop.db.pool).await.unwrap();
    assert!(!abandoned.exists() && !there);
}

#[tokio::test(flavor = "multi_thread")]
async fn master_key_rotation() {
    let shop = Shop::new().await;
    shop.ok(&["migrate"]);
    let file = shop.data.path().join("hostile.rcm");
    std::fs::write(&file, pack(&files(HOSTILE), None).unwrap()).unwrap();
    shop.ok(&["module", "install", file.to_str().unwrap(), "--allow-unsigned"]);
    let old = shop.ok(&["backup", "create"]);
    assert!(shop.ok(&["rotate-key"]).contains("1 secrets"));
    assert!(sql(&shop.modules().await, "select 1").await.starts_with("ok"), "the module's password is readable with the new key");
    shop.ok(&["backup", "verify", &old]);
}

/// What an attacker can do to the compiler, which reads untrusted code.
#[test]
fn compiler_is_limited() {
    let dir = tempfile::tempdir().unwrap();
    let compile = |name: &str, wasm: Vec<u8>| -> (Result<PathBuf, String>, Duration) {
        let cache = Cache::new(dir.path().join(name), Compiler::Process(PROGRAM.into())).unwrap();
        let began = Instant::now();
        let r = tokio::runtime::Runtime::new().unwrap().block_on(cache.get(&wasm));
        println!("{name}: {:?} {:.1?}", r.as_ref().map(|_| "ok"), began.elapsed());
        let drafts = std::fs::read_dir(dir.path().join(name))
            .unwrap()
            .filter(|f| !f.as_ref().unwrap().file_name().to_string_lossy().ends_with(".cwasm"))
            .count();
        assert_eq!(drafts, 0, "temporary files are removed");
        (r, began.elapsed())
    };
    let good = std::fs::read(Path::new(&std::env::var("RUSTCART_WASM").unwrap()).join("flat_rate.wasm")).unwrap();
    compile("good", good.clone()).0.unwrap();
    assert!(compile("garbage", b"\0asm\x0d\0\x01\0garbage".to_vec()).0.unwrap_err().contains("cannot compile"));
    // One enormous function with a hundred thousand values alive at once.
    let mut body = String::from("(component (core module (func (param i32) (result i32)\n");
    for i in 0..1000 {
        body += &format!("(local $l{i} i64)");
    }
    for i in 0..400_000 {
        body += &format!(
            "(local.set $l{} (i64.mul (local.get $l{}) (i64.add (local.get $l{}) (i64.const {i}))))\n",
            i % 1000,
            (i * 7) % 1000,
            (i * 13) % 1000
        );
        if i % 40 == 0 {
            body += "(block (br_if 0 (local.get 0)))\n";
        }
    }
    body += "(local.get 0))))";
    let (r, took) = compile("heavy", wat::parse_str(&body).unwrap());
    assert!(took < Duration::from_secs(130));
    if let Err(e) = r {
        assert!(e.contains("cannot compile") || e.contains("took more"), "{e}");
    }
}
