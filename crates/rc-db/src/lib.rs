//! PostgreSQL connection and migrations.

#[cfg(feature = "testing")]
pub mod testing;

mod time;
pub use time::Time;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::time::Duration;

pub type Version = [i32; 3];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("the database schema is newer: RustCart {}.{}.{} or later is required", .0[0], .0[1], .0[2])]
    TooOld(Version),
    #[error("the database is not set up yet: run `rustcart migrate`")]
    NotMigrated,
}

pub async fn connect(options: PgConnectOptions, max: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options.application_name("rustcart"))
        .await
}

/// Removes a database together with connections that somebody has left in it.
///
/// `with (force)` would do the same, but it is refused whenever autovacuum happens to be there: that process belongs
/// to a superuser, and we are not one. A plain `drop` sends autovacuum away by itself.
pub async fn drop_database(c: &mut PgConnection, name: &str) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_terminate_backend(pid) from pg_stat_activity where datname = $1 and backend_type = 'client backend'")
        .bind(name)
        .execute(&mut *c)
        .await?;
    let name = name.replace('"', "\"\"");
    sqlx::raw_sql(AssertSqlSafe(format!("drop database if exists \"{name}\""))).execute(c).await.map(|_| ())
}

fn migrator() -> Migrator {
    let mut m = sqlx::migrate!();
    // The default sqlx lock is an advisory lock. Any database user can take it,
    // a module included, so we lock a table of our own instead.
    m.set_locking(false);
    // An old binary must work on a newer schema: rolling back by one release depends on this.
    m.set_ignore_missing(true);
    m
}

/// How many migrations of this binary have not been applied yet.
pub async fn pending(pool: &PgPool) -> Result<usize, DbError> {
    let known: Option<String> = sqlx::query_scalar("select to_regclass('public._sqlx_migrations')::text").fetch_one(pool).await?;
    if known.is_none() {
        return Ok(migrator().iter().count());
    }
    let done: Vec<i64> = sqlx::query_scalar("select version from _sqlx_migrations where success").fetch_all(pool).await?;
    Ok(migrator().iter().filter(|m| !done.contains(&m.version)).count())
}

/// Applies migrations. Concurrent runs wait for each other.
pub async fn migrate(options: &PgConnectOptions) -> Result<(), DbError> {
    let mut lock = PgConnection::connect_with(options).await?;
    // IF NOT EXISTS does not cover two simultaneous first runs: the second one gets a uniqueness error.
    if let Err(e) = sqlx::raw_sql("create table if not exists migration_lock ()").execute(&mut lock).await {
        let raced = e.as_database_error().and_then(|d| d.code()).is_some_and(|c| c == "23505" || c == "42P07");
        if !raced {
            return Err(e.into());
        }
    }
    let mut held = lock.begin().await?;
    sqlx::raw_sql(
        "lock table migration_lock in access exclusive mode;
         do $$ begin execute format('revoke connect, temporary on database %I from public', current_database()); end $$;",
    )
    .execute(&mut *held)
    .await?;
    let pool = connect(options.clone(), 1).await?;
    migrator().run(&pool).await?;
    pool.close().await;
    held.commit().await?;
    Ok(())
}

/// Whether this application version understands the schema it sees.
pub async fn check(pool: &PgPool, version: Version) -> Result<(), DbError> {
    if pending(pool).await? > 0 {
        return Err(DbError::NotMigrated);
    }
    let min: Vec<i32> = sqlx::query_scalar("select min_version from schema_compat").fetch_one(pool).await?;
    match <Version>::try_from(min) {
        Ok(min) if version < min => Err(DbError::TooOld(min)),
        _ => Ok(()),
    }
}

/// Whether modules may be let into the database. `Err` is a human-readable reason.
///
/// Only our PostgreSQL image (`deploy/postgres`) sets up all the conditions: on third-party hosting
/// they are usually out of reach, and then modules that use `db` are disabled.
pub async fn modules_allowed(pool: &PgPool) -> Result<Result<(), &'static str>, sqlx::Error> {
    let limit: Option<String> = sqlx::query_scalar("select current_setting('rustcart.process_memory_mb', true)").fetch_one(pool).await?;
    if limit.is_none_or(|l| l.is_empty()) {
        return Ok(Err("PostgreSQL is running without a per-process memory limit"));
    }
    let open: bool = sqlx::query_scalar(
        "select exists (
            select from pg_proc p, aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
            where p.oid = 'pg_catalog.set_config(text,text,boolean)'::regprocedure and a.grantee = 0
         ) or exists (
            select from pg_language l, aclexplode(coalesce(l.lanacl, acldefault('l', l.lanowner))) a
            where l.lanname in ('sql', 'plpgsql') and a.grantee = 0
         )",
    )
    .fetch_one(pool)
    .await?;
    if open {
        return Ok(Err("PostgreSQL system functions are not closed off from modules (deploy/postgres/harden.sql.part)"));
    }
    // Without this right tables of modules could be saved, but not restored.
    let restorable: bool =
        sqlx::query_scalar("select has_function_privilege('pg_catalog.set_config(text,text,boolean)', 'execute with grant option')")
            .fetch_one(pool)
            .await?;
    Ok(if restorable { Ok(()) } else { Err("PostgreSQL is prepared by an older version of deploy/postgres/harden.sql.part") })
}
