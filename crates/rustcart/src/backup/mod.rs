//! Backups: the database, files, themes and module packages in one encrypted file.
//!
//! A copy is checked by restoring it into a temporary database and comparing every table with what was there
//! when the copy was made. Only a checked copy counts, and only checked copies push out older ones.
//!
//! Tables of modules are saved and restored separately from the shop. A module that cannot be saved or
//! restored costs only itself.

mod archive;
mod database;

use crate::{Error, Result, keys};
use archive::{Contents, SavedModule, pack, unpack};
use database::{Login, compare, dump, restore_dump, sums};
use rc_app::settings::{Place, effective};
use rc_app::{App, Time};
use rc_infra::{Config, Files};
use rc_modules::schemas::{begin_restore, finish_restore, forget_users, give_up_restore, schemas};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

const EXTENSION: &str = "rcbackup";
/// Restoring one module may not hold up the whole backup for longer.
const MODULE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// A module whose tables are not in the copy, or cannot be restored from it.
#[derive(Debug)]
pub struct Broken {
    pub module: String,
    pub why: String,
}
#[derive(Debug)]
pub struct Report {
    pub tables: usize,
    pub rows: u64,
    pub files: usize,
    pub broken: Vec<Broken>,
}

pub fn folder(config: &Config) -> PathBuf {
    config.data_dir.join("backups")
}
/// Oldest first: names contain the time.
pub fn list(config: &Config) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder(config))
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == EXTENSION))
        .collect();
    all.sort();
    all
}
pub fn latest(config: &Config) -> Option<PathBuf> {
    list(config).pop()
}
fn short(file: &Path) -> Option<String> {
    file.file_name().map(|n| n.to_string_lossy().into_owned())
}

// ---------- One at a time ----------

/// While this lives, nobody else makes or checks backups of this shop.
struct Turn(#[allow(dead_code)] PgConnection);
impl Turn {
    async fn take(config: &Config) -> Result<Option<Self>> {
        let mut c = PgConnection::connect_with(&config.database.options()?).await?;
        let mine: bool =
            sqlx::query_scalar("select pg_try_advisory_lock(hashtextextended('rustcart backup', 0))").fetch_one(&mut c).await?;
        if !mine {
            return Ok(None);
        }
        let turn = Turn(c);
        turn.sweep(config).await?;
        Ok(Some(turn))
    }
    async fn demand(config: &Config) -> Result<Self> {
        Ok(Self::take(config).await?.ok_or("another backup is being made or checked right now")?)
    }

    /// If the process was killed half-way, a readable dump and a whole copy of the database are left behind.
    /// Nobody else is working now, so whatever is found is abandoned.
    async fn sweep(&self, config: &Config) -> Result {
        for f in std::fs::read_dir(folder(config)).into_iter().flatten().flatten() {
            let name = f.file_name();
            if name.to_string_lossy().starts_with(".making-") || name.to_string_lossy().starts_with(".opening-") {
                tracing::warn!(folder = %f.path().display(), "removing what an interrupted backup has left");
                std::fs::remove_dir_all(f.path())?;
            }
        }
        let mut c = PgConnection::connect_with(&config.database.options()?).await?;
        let left: Vec<String> = sqlx::query_scalar("select datname::text from pg_database where starts_with(datname, $1)")
            .bind(temporary_prefix(config))
            .fetch_all(&mut c)
            .await?;
        for name in left {
            tracing::warn!(database = name, "removing what an interrupted check has left");
            drop_temporary(config, &name).await?;
        }
        Ok(())
    }
}
/// Called when the server starts.
pub async fn clean_up(config: &Config) -> Result {
    Turn::take(config).await.map(|_| ())
}

/// Several shops may share one PostgreSQL, so the name says whose it is.
fn temporary_prefix(config: &Config) -> String {
    format!("rcverify_{}_", &hex::encode(Sha256::digest(&config.database.name))[..8])
}
async fn drop_temporary(config: &Config, name: &str) -> Result {
    let pool = rc_db::connect(config.database.options()?, 1).await?;
    rc_db::drop_database(&mut *pool.acquire().await?, name).await?;
    Ok(forget_users(&pool, name).await?)
}

// ---------- Making ----------

/// Makes a copy, checks it and only then forgets old ones.
pub async fn create_checked(app: &App, config: &Config) -> Result<(PathBuf, Report)> {
    let turn = Turn::demand(config).await?;
    let file = make_and_record(app, config, &turn).await?;
    let checked = check(app, config, &file, &turn).await;
    forget_old(app, config).await?;
    let report = checked.map_err(|e| format!("the backup {} has been made but does not restore: {e}", file.display()))?;
    Ok((file, report))
}
/// Without a check: before a migration, when every minute counts.
pub async fn create(app: &App, config: &Config) -> Result<PathBuf> {
    let turn = Turn::demand(config).await?;
    make_and_record(app, config, &turn).await
}

async fn make_and_record(app: &App, config: &Config, turn: &Turn) -> Result<PathBuf> {
    let id = Uuid::now_v7();
    sqlx::query("insert into backup_run (id) values ($1)").bind(id).execute(&app.db).await?;
    let result = make(app, config, turn).await;
    match &result {
        Ok(path) => {
            sqlx::query("update backup_run set status = 'done', finished_at = now(), location = $2, bytes = $3 where id = $1")
                .bind(id)
                .bind(short(path))
                .bind(std::fs::metadata(path)?.len() as i64)
                .execute(&app.db)
                .await?;
        }
        Err(e) => {
            sqlx::query("update backup_run set status = 'failed', finished_at = now(), error = left($2, 2000) where id = $1")
                .bind(id)
                .bind(e.to_string())
                .execute(&app.db)
                .await?;
        }
    }
    result
}

async fn make(app: &App, config: &Config, _: &Turn) -> Result<PathBuf> {
    let dir = folder(config);
    std::fs::create_dir_all(&dir)?;
    let work = tempfile::Builder::new().prefix(".making-").tempdir_in(&dir)?;

    // One snapshot for everything, although the shop keeps working.
    let mut db = PgConnection::connect_with(&config.database.options()?).await?;
    let mut tx = db.begin().await?;
    sqlx::raw_sql("set transaction isolation level repeatable read, read only").execute(&mut *tx).await?;
    let snapshot: String = sqlx::query_scalar("select pg_export_snapshot()").fetch_one(&mut *tx).await?;
    let tables = sums(&mut tx, "public").await?;
    dump(config, &snapshot, None, &work.path().join(archive::CORE)).await?;
    std::fs::create_dir(work.path().join("modules"))?;
    let mut modules = Vec::new();
    for (i, m) in schemas(&mut tx).await?.into_iter().enumerate() {
        // A connection of its own: an error here must not spoil the transaction of the shop.
        let saved = async {
            let mut own = PgConnection::connect_with(&config.database.options()?).await?;
            sqlx::raw_sql(AssertSqlSafe(format!("begin isolation level repeatable read read only; set transaction snapshot '{snapshot}'")))
                .execute(&mut own)
                .await?;
            let tables = sums(&mut own, &m.schema).await?;
            dump(config, &snapshot, Some(&m.schema), &work.path().join(archive::module(i))).await?;
            Ok::<_, Error>(tables)
        }
        .await;
        let (tables, error) = match saved {
            Ok(t) => (t, None),
            Err(e) => {
                tracing::error!(module = m.module, error = %e, "the tables of a module are not in the backup");
                (Default::default(), Some(e.to_string()))
            }
        };
        modules.push(SavedModule { id: m.module, schema: m.schema, tables, error });
    }
    tx.commit().await?;

    // Files are never changed and are deleted only a day after their row, so everything the dump mentions is still here.
    let files = archive::fetch_files(&app.files, work.path()).await?;
    let themes = archive::fetch_themes(&config.data_dir.join("themes"), work.path())?;
    let contents = Contents::new(tables, modules, files, themes);
    let ready = dir.join(format!("rustcart-{}.{EXTENSION}", contents.created_at.0.strftime("%Y%m%d-%H%M%S%3f")));
    let (ring, to) = (keys(config)?, ready.clone());
    tokio::task::spawn_blocking(move || pack(work, &contents, &ring, &to)).await??;
    tracing::info!(file = %ready.display(), bytes = std::fs::metadata(&ready)?.len(), "backup created");
    Ok(ready)
}

/// Keeps the newest checked copies and the newest unchecked one. A checked copy goes only when there are
/// enough newer checked ones, so a series of failures cannot push the good ones out. Files that this
/// shop has not made itself are not touched.
async fn forget_old(app: &App, config: &Config) -> Result {
    let keep = effective(&app.db, "core.backup", Place::default()).await?["keep"].as_u64().unwrap_or(7);
    let ours: Vec<(Uuid, String, bool)> =
        sqlx::query_as("select id, location, verified_at is not null from backup_run where location is not null order by id desc")
            .fetch_all(&app.db)
            .await?;
    let (mut good, mut unchecked) = (0, 0);
    for (id, name, checked) in ours {
        let (seen, limit) = if checked { (&mut good, keep) } else { (&mut unchecked, 1) };
        *seen += 1;
        if *seen <= limit {
            continue;
        }
        match std::fs::remove_file(folder(config).join(&name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => sqlx::query("update backup_run set location = null where id = $1").bind(id).execute(&app.db).await?,
        };
    }
    Ok(())
}

// ---------- Checking and restoring ----------

pub async fn verify(app: &App, config: &Config, file: &Path) -> Result<Report> {
    let turn = Turn::demand(config).await?;
    check(app, config, file, &turn).await
}

async fn check(app: &App, config: &Config, file: &Path, _: &Turn) -> Result<Report> {
    let (work, contents) = open(config, file).await?;
    let name = format!("{}{}", temporary_prefix(config), Uuid::now_v7().simple());
    let server = config.database.options()?;
    let mut admin = PgConnection::connect_with(&server).await?;
    // Copied from template1, which is protected from modules by deploy/postgres/init.sh.
    sqlx::raw_sql(AssertSqlSafe(format!("create database {name}"))).execute(&mut admin).await?;
    let result = async {
        sqlx::raw_sql(AssertSqlSafe(format!("revoke connect, temporary on database {name} from public"))).execute(&mut admin).await?;
        let pool = rc_db::connect(server.database(&name), 3).await?;
        let report = load(config, &pool, &name, work.path(), &contents).await;
        pool.close().await;
        report
    }
    .await;
    drop_temporary(config, &name).await?;
    let report = result?;
    let note = (!report.broken.is_empty()).then(|| describe(&report.broken));
    if let Some(note) = &note {
        tracing::error!(file = %file.display(), "{note}");
    }
    sqlx::query("update backup_run set verified_at = now(), error = left($2, 2000) where location = $1")
        .bind(short(file))
        .bind(note)
        .execute(&app.db)
        .await?;
    tracing::info!(file = %file.display(), rows = report.rows, "the backup restores correctly");
    Ok(report)
}
pub fn describe(broken: &[Broken]) -> String {
    let list: Vec<String> = broken.iter().map(|b| format!("{}: {}", b.module, b.why)).collect();
    format!("the shop is saved, but the tables of these modules are not: {}", list.join("; "))
}

async fn open(config: &Config, file: &Path) -> Result<(tempfile::TempDir, Contents)> {
    let (dir, ring, file) = (folder(config), keys(config)?, file.to_path_buf());
    tokio::task::spawn_blocking(move || unpack(&dir, &ring, &file)).await?
}

/// The shop must match completely. A module that does not is only reported.
async fn load(config: &Config, pool: &PgPool, database: &str, work: &Path, contents: &Contents) -> Result<Report> {
    let core = Login::core(config, database)?;
    restore_dump(&core, None, &work.join(archive::CORE)).await?;
    let mut db = pool.acquire().await?;
    compare(&contents.tables, &sums(&mut db, "public").await?)?;
    let mut report = Report {
        tables: contents.tables.len(),
        rows: contents.tables.values().map(|t| t.rows).sum(),
        files: contents.files.len(),
        broken: Vec::new(),
    };
    for (i, m) in contents.modules.iter().enumerate() {
        let restored = async {
            if let Some(e) = &m.error {
                return Err(format!("not in the backup: {e}").into());
            }
            let user = begin_restore(pool, &m.id).await?;
            let login = Login { user: user.name, password: Some(user.password), ..core.clone() };
            tokio::time::timeout(MODULE_LIMIT, restore_dump(&login, Some(&m.schema), &work.join(archive::module(i))))
                .await
                .map_err(|_| "restoring takes too long")??;
            compare(&m.tables, &sums(&mut db, &m.schema).await?)
        };
        match restored.await {
            Ok(()) => {
                report.tables += m.tables.len();
                report.rows += m.tables.values().map(|t| t.rows).sum::<u64>();
            }
            Err(e) => report.broken.push(Broken { module: m.id.clone(), why: e.to_string() }),
        }
    }
    Ok(report)
}

/// Into an empty database only: an existing shop is never overwritten.
pub async fn restore(config: &Config, file: &Path) -> Result<Report> {
    let options = config.database.options()?;
    let name = &config.database.name;
    let pool = rc_db::connect(options, 5).await?;
    let used: bool = sqlx::query_scalar("select exists (select from pg_tables where schemaname = 'public')").fetch_one(&pool).await?;
    if used {
        return Err(format!("database {name} is not empty. Create a new one, put its name in the configuration and try again").into());
    }
    let (work, contents) = open(config, file).await?;
    sqlx::raw_sql(AssertSqlSafe(format!("revoke connect, temporary on database \"{name}\" from public"))).execute(&pool).await?;
    let report = load(config, &pool, name, work.path(), &contents).await?;
    let files = Files::open(config)?;
    for (i, key) in contents.files.keys().enumerate() {
        files.put(key, std::fs::read(work.path().join(archive::file(i)))?.into()).await?;
    }
    archive::put_themes(&contents, work.path(), &config.data_dir.join("themes"))?;
    // Copies that the old server had are not here.
    sqlx::query("update backup_run set location = null").execute(&pool).await?;
    let app = App::new(pool, Arc::new(rc_kernel::SystemClock), keys(config)?, files);
    for m in &contents.modules {
        match report.broken.iter().find(|b| b.module == m.id) {
            None => finish_restore(&app, &m.id).await?,
            Some(b) => give_up_restore(&app, &m.id, &b.why).await?,
        }
    }
    Ok(report)
}

/// How old the newest checked copy is.
pub async fn age_of_last_checked(app: &App) -> Result<Option<jiff::SignedDuration>> {
    let at: Option<Time> =
        sqlx::query_scalar("select max(started_at) from backup_run where verified_at is not null").fetch_one(&app.db).await?;
    Ok(at.map(|t| Time::now() - t))
}
