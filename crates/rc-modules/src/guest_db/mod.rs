//! The module's own schema. Every module comes to the database as its own user.
//!
//! What protects the core (all of it found by attacking at stage E0):
//! * a separate user, not `SET ROLE`, which is undone by one query;
//! * only statements about data are accepted at run time, one per call;
//! * system functions that lift limits are closed by `deploy/postgres/harden.sql.part`;
//! * limits come with every connection, so whatever a migration writes into its own user does not matter;
//! * after migrations the password is changed, and the schema may hold only tables, views, indexes and types;
//! * an abandoned query is cancelled in the database itself;
//! * PostgreSQL runs with a memory limit per process, see `rc_db::modules_allowed`.

mod roles;
mod values;

pub(crate) use roles::role_name;
pub use roles::{allow_big_sorts, check_schema, drop_role, lock, provision};
use values::{Arg, read};

use crate::bindings::host::db::{DbError, Rows, SqlValue};
use crate::manifest::Manifest;
use crate::quota::Bucket;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Semaphore};
use tokio_postgres::{Client, Config, NoTls};

const CONNECTIONS: usize = 3;
/// How often the size of the module's tables is looked at.
const MEASURE_EVERY: Duration = Duration::from_secs(10);
/// What has been applied is remembered next to the tables, in the same transaction. Wherever the power goes
/// off, the record and the tables agree; they also travel together in backups.
const APPLIED: &str = "_applied_migration";
const MAX_ROWS: usize = 5_000;
/// Longer than any single query may take: migrations of a module.
const MIGRATION: Duration = Duration::from_secs(120);

/// How much disk the module's tables take. Reads only the catalogue.
const SIZE: &str = "select coalesce(sum(pg_catalog.pg_total_relation_size(c.oid)), 0)::bigint
    from pg_catalog.pg_class c join pg_catalog.pg_namespace n on n.oid = c.relnamespace
    where n.nspname = $1 and c.relkind in ('r', 'm')";

pub struct GuestDb {
    config: Config,
    schema: String,
    slots: Semaphore,
    idle: Mutex<Vec<Client>>,
    /// Above this the module may only read.
    room: i64,
    measured: std::sync::Mutex<Option<(Instant, bool)>>,
    /// Seconds of work. One connection may be busy all the time, three may not.
    time: Bucket,
}

impl GuestDb {
    pub fn new(options: &sqlx::postgres::PgConnectOptions, id: &str, password: &str, room: i64) -> Self {
        let database = options.get_database().unwrap_or("rustcart");
        let schema = Manifest::schema_name(id);
        let mut config = Config::new();
        config
            .host(options.get_host())
            .port(options.get_port())
            .dbname(database)
            .user(role_name(database, id))
            .password(password)
            .application_name(id)
            // Stronger than anything the module could write into its own user with ALTER ROLE.
            .options(limits(&schema, "30s"))
            .connect_timeout(Duration::from_secs(5));
        GuestDb {
            config,
            schema,
            slots: Semaphore::new(CONNECTIONS),
            idle: Mutex::default(),
            room,
            measured: Default::default(),
            time: Bucket::new(120.0, 1.0),
        }
    }

    async fn connect(&self) -> Result<Client, tokio_postgres::Error> {
        let (client, connection) = self.config.connect(NoTls).await?;
        tokio::spawn(connection);
        Ok(client)
    }
    /// The host limits the time of a migration itself.
    async fn connect_for_migration(&self) -> Result<Client, tokio_postgres::Error> {
        let (client, connection) = self.config.clone().options(limits(&self.schema, "0")).connect(NoTls).await?;
        tokio::spawn(connection);
        Ok(client)
    }

    /// Makes the session read-only if the tables have outgrown their share of the disk.
    async fn check_room(&self, c: &Client) -> Result<(), tokio_postgres::Error> {
        let known = self.measured.lock().expect("size").filter(|(at, _)| at.elapsed() < MEASURE_EVERY).map(|m| m.1);
        let full = match known {
            Some(full) => full,
            None => {
                let size: i64 = c.query_one(SIZE, &[&self.schema]).await?.get(0);
                *self.measured.lock().expect("size") = Some((Instant::now(), size > self.room));
                size > self.room
            }
        };
        if full { c.batch_execute("set default_transaction_read_only = on").await } else { Ok(()) }
    }

    /// Either the work finishes in time, or the query is cancelled and the connection is closed.
    /// The time is measured by the host, not by a setting of the session.
    async fn with<R>(&self, limit: Duration, op: impl AsyncFnOnce(&mut Client) -> Result<R, DbError>) -> Result<R, DbError> {
        let work = async {
            let _slot = self.slots.acquire().await.expect("never closed");
            if self.time.is_empty() {
                return Err(DbError::Other("the module has kept the database busy for too long, try again later".into()));
            }
            // Counted even if the query is abandoned half-way.
            let _meter = Meter { time: &self.time, began: Instant::now() };
            let idle = self.idle.lock().await.pop();
            let mut client = match idle {
                Some(c) if !c.is_closed() => c,
                _ => self.connect().await.map_err(convert)?,
            };
            let guard = CancelOnDrop(Some(client.cancel_token()));
            let result = match self.check_room(&client).await {
                Ok(()) => op(&mut client).await,
                Err(e) => Err(convert(e)),
            };
            let clean = clean_up(&client).await.is_ok();
            guard.disarm();
            if clean {
                self.idle.lock().await.push(client);
            }
            result
        };
        tokio::time::timeout(limit, work).await.unwrap_or(Err(DbError::Timeout))
    }

    pub async fn query(&self, limit: Duration, sql: String, params: Vec<SqlValue>) -> Result<Rows, DbError> {
        check_statement(&sql)?;
        self.with(limit, async move |c| {
            use futures::TryStreamExt;
            let stmt = c.prepare(&sql).await.map_err(convert)?;
            let columns = stmt.columns().iter().map(|c| c.name().to_string()).collect();
            let args: Vec<Arg> = params.into_iter().map(Arg).collect();
            let stream = c.query_raw(&stmt, args.iter()).await.map_err(convert)?;
            futures::pin_mut!(stream);
            let mut rows = Vec::new();
            while let Some(row) = stream.try_next().await.map_err(convert)? {
                if rows.len() == MAX_ROWS {
                    return Err(DbError::Other(format!("more than {MAX_ROWS} rows: add a limit")));
                }
                rows.push((0..row.len()).map(|i| read(&row, i)).collect::<Result<Vec<_>, _>>()?);
            }
            Ok(Rows { columns, rows })
        })
        .await
    }

    pub async fn execute(&self, limit: Duration, statements: Vec<(String, Vec<SqlValue>)>) -> Result<Vec<u64>, DbError> {
        for (sql, _) in &statements {
            check_statement(sql)?;
        }
        self.with(limit, async move |c| {
            let tx = c.transaction().await.map_err(convert)?;
            let mut out = Vec::with_capacity(statements.len());
            for (sql, params) in statements {
                let args: Vec<Arg> = params.into_iter().map(Arg).collect();
                out.push(tx.execute_raw(&sql, args.iter()).await.map_err(convert)?);
            }
            tx.commit().await.map_err(convert)?;
            Ok(out)
        })
        .await
    }

    /// Names and checksums of applied migrations.
    pub async fn applied(&self) -> Result<HashMap<String, Vec<u8>>, String> {
        let client = self.connect_for_migration().await.map_err(explain)?;
        let table = format!("\"{}\".{APPLIED}", self.schema);
        let create = format!(
            "create table if not exists {table} (name text primary key, checksum bytea not null, applied_at timestamptz not null default now())"
        );
        client.batch_execute(&create).await.map_err(explain)?;
        let rows = client.query(&format!("select name, checksum from {table}"), &[]).await.map_err(explain)?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    /// Runs a migration as the module itself, so it can do no more than the module.
    pub async fn migrate(&self, name: &str, sql: &str, checksum: &[u8]) -> Result<(), String> {
        let done = format!(
            "insert into \"{}\".{APPLIED} (name, checksum) values ('{}', '\\x{}')",
            self.schema,
            name.replace('\'', "''"),
            hex::encode(checksum)
        );
        let work = async {
            let client = self.connect_for_migration().await.map_err(explain)?;
            let guard = CancelOnDrop(Some(client.cancel_token()));
            let r = client.batch_execute(&format!("begin; {sql}\n; {done}; commit")).await.map_err(explain);
            guard.disarm();
            r
        };
        tokio::time::timeout(MIGRATION, work).await.unwrap_or(Err("took too long".into()))
    }
}

fn limits(schema: &str, statement_timeout: &str) -> String {
    [
        ("search_path", schema),
        ("statement_timeout", statement_timeout),
        ("lock_timeout", "2s"),
        ("idle_in_transaction_session_timeout", "30s"),
        ("work_mem", "4MB"),
        ("hash_mem_multiplier", "1"),
        ("max_parallel_workers_per_gather", "0"),
        ("max_parallel_maintenance_workers", "0"),
        ("default_transaction_read_only", "off"),
    ]
    .map(|(k, v)| format!("-c {k}={v}"))
    .join(" ")
}

/// Leaves nothing for the next user of the connection. `DISCARD ALL` would do more than needed: it also
/// forgets prepared statements, including those the client itself keeps for looking up types.
async fn clean_up(c: &Client) -> Result<(), tokio_postgres::Error> {
    c.batch_execute("rollback").await?;
    c.batch_execute("close all; reset all; unlisten *; discard plans; discard temp; discard sequences").await
}

/// At run time a module needs only its data. SET, DO, CREATE, ALTER, COPY, LISTEN, COMMIT and the like are
/// cut off by the first word; the extended protocol does not let a second statement in.
fn check_statement(sql: &str) -> Result<(), DbError> {
    let mut s = sql.trim_start();
    // Comments are allowed at the start but must not hide the statement.
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = rest.split_once('\n').map_or("", |x| x.1).trim_start();
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest.split_once("*/").map_or("", |x| x.1).trim_start();
        } else {
            break;
        }
    }
    let word: String = s.chars().take_while(char::is_ascii_alphabetic).collect::<String>().to_ascii_lowercase();
    match word.as_str() {
        "select" | "insert" | "update" | "delete" | "with" | "merge" | "values" => Ok(()),
        _ => Err(DbError::Denied),
    }
}

struct Meter<'a> {
    time: &'a Bucket,
    began: Instant,
}
impl Drop for Meter<'_> {
    fn drop(&mut self) {
        self.time.spend(self.began.elapsed());
    }
}

struct CancelOnDrop(Option<tokio_postgres::CancelToken>);
impl CancelOnDrop {
    fn disarm(mut self) {
        self.0 = None;
    }
}
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(token) = self.0.take() {
            tokio::spawn(async move { token.cancel_query(NoTls).await });
        }
    }
}

fn explain(e: tokio_postgres::Error) -> String {
    e.as_db_error().map_or_else(|| e.to_string(), |d| d.message().to_string())
}
fn convert(e: tokio_postgres::Error) -> DbError {
    let Some(db) = e.as_db_error() else { return DbError::Other(e.to_string()) };
    let name = db.constraint().unwrap_or_default().to_string();
    match db.code().code() {
        "42501" => DbError::Denied,
        "23505" => DbError::UniqueViolation(name),
        c if c.starts_with("23") => DbError::Constraint(name),
        "57014" => DbError::Timeout,
        "25006" => DbError::Other("the tables of the module have outgrown their share of the disk, so it can only read".into()),
        _ => DbError::Other(db.message().to_string()),
    }
}

pub type SharedDb = Arc<GuestDb>;
