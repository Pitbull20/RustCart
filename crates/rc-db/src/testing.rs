//! A separate real database for every test. A copy of a ready-made template takes tens of milliseconds.

use crate::{connect, migrate};
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::hash::{Hash, Hasher};

pub struct TestDb {
    pub pool: PgPool,
    pub options: PgConnectOptions,
    pub name: String,
}

/// Server access: the `RUSTCART_TEST_DB` variable points to a file with the `rustcart` user's password.
pub fn server() -> PgConnectOptions {
    let file = std::env::var("RUSTCART_TEST_DB").expect("RUSTCART_TEST_DB: password file");
    let password = std::fs::read_to_string(&file).expect("test database password");
    let host = std::env::var("RUSTCART_TEST_DB_HOST").unwrap_or("db".into());
    PgConnectOptions::new().host(&host).username("rustcart").password(password.trim()).database("rustcart")
}

impl TestDb {
    /// A database without anything in it, for testing the installation itself.
    pub async fn empty() -> Self {
        let server = server();
        let mut admin = PgConnection::connect_with(&server).await.expect("test PostgreSQL");
        let name = format!("t_{}", uuid::Uuid::now_v7().simple());
        run(&mut admin, format!("create database {name}")).await;
        let options = server.database(&name);
        TestDb { pool: connect(options.clone(), 5).await.expect("test database"), options, name }
    }

    pub async fn new() -> Self {
        let server = server();
        let mut admin = PgConnection::connect_with(&server).await.expect("test PostgreSQL");
        let mut h = std::hash::DefaultHasher::new();
        for m in crate::migrator().iter() {
            m.checksum.hash(&mut h);
        }
        let template = format!("tpl_{:016x}", h.finish());
        // Tests from different files run in separate processes: the first creates the template, the rest wait.
        sqlx::query("select pg_advisory_lock(771)").execute(&mut admin).await.expect("lock");
        let ready: bool = sqlx::query_scalar("select exists (select from pg_database where datname = $1)")
            .bind(&template)
            .fetch_one(&mut admin)
            .await
            .expect("template");
        if !ready {
            Self::sweep(&mut admin).await;
            let draft = format!("{template}_draft");
            run(&mut admin, format!("drop database if exists {draft} with (force)")).await;
            run(&mut admin, format!("create database {draft}")).await;
            migrate(&server.clone().database(&draft)).await.expect("template migrations");
            run(&mut admin, format!("alter database {draft} rename to {template}")).await;
        }
        sqlx::query("select pg_advisory_unlock(771)").execute(&mut admin).await.expect("unlock");
        let name = format!("t_{}", uuid::Uuid::now_v7().simple());
        run(&mut admin, format!("create database {name} template {template}")).await;
        run(&mut admin, format!("revoke connect, temporary on database {name} from public")).await;
        let options = server.database(&name);
        let pool = connect(options.clone(), 20).await.expect("test database");
        TestDb { pool, options, name }
    }

    /// Removes databases of tests that were killed. Younger ones may belong to a run going on right now.
    async fn sweep(admin: &mut PgConnection) {
        let all: Vec<String> = sqlx::query_scalar("select datname::text from pg_database where datname ~ '^t_[0-9a-f]{32}$'")
            .fetch_all(&mut *admin)
            .await
            .expect("database list");
        let hour_ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_secs() - 3600;
        let age = |db: &String| db[2..].parse::<uuid::Uuid>().ok().and_then(|u| u.get_timestamp()).map_or(0, |t| t.to_unix().0);
        for db in all.into_iter().filter(|d| age(d) < hour_ago) {
            run(admin, format!("drop database if exists {db} with (force)")).await;
        }
    }
}

async fn run(c: &mut PgConnection, sql: String) {
    sqlx::raw_sql(AssertSqlSafe(sql.clone())).execute(c).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
}

impl Drop for TestDb {
    fn drop(&mut self) {
        // There is no async Drop, so we clean up from a separate thread. If that fails, sweep will.
        let (name, server) = (self.name.clone(), server());
        let _ = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(async {
                if let Ok(mut c) = PgConnection::connect_with(&server).await {
                    let _ = sqlx::raw_sql(AssertSqlSafe(format!("drop database if exists {name} with (force)"))).execute(&mut c).await;
                }
            });
        })
        .join();
    }
}
