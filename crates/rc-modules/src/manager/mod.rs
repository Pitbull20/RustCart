//! Installing, updating, switching off, going back and erasing. Also keeps the loaded modules of this
//! process in line with the database.

mod install;
mod running;
mod settings;
mod states;

pub use install::{Asked, Inspection, InstallOptions, Obstacle};
pub(crate) use settings::check;

use crate::blocks::Kept;
use crate::commands::{ListModules, ModuleView, ReadLog};
use crate::compile::{Cache, default_memory};
use crate::guest_db::GuestDb;
use crate::host::{Commerce, Env, MemoryPool, load_locales};
use crate::journal::Journal;
use crate::money::OfferMemory;
use crate::net::Upstream;
use crate::package::Package;
use crate::runtime::{Module, Runtime};
use rc_app::secrets::put_secret;
use rc_app::settings::Place;
use rc_app::worker::RunningModules;
use rc_app::{App, AppError, Query, Result, Time, Who};
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::Semaphore;
use uuid::Uuid;

/// What one module may take from the machine. `None` means a sensible default.
#[derive(Debug, Default, Clone, Copy)]
pub struct Shares {
    /// Memory of all living instances together.
    pub memory: Option<usize>,
    /// Size of the module's tables. Above it the module may only read.
    pub tables: Option<u64>,
}
const TABLES: u64 = 1 << 30;

#[derive(Clone)]
pub struct Modules(Arc<Inner>);
struct Inner {
    app: App,
    database: PgConnectOptions,
    runtime: Runtime,
    cache: Cache,
    upstream: Upstream,
    commerce: Arc<dyn Commerce>,
    memory: usize,
    tables: i64,
    /// Why modules may not have their own tables here, if they may not.
    db_closed: Option<&'static str>,
    live: RwLock<HashMap<String, Live>>,
    running: RunningModules,
    journal: Journal,
    kept: Kept,
    tags: Mutex<Tags>,
    offers: OfferMemory,
}
/// Which news about blocks this process has heard.
struct Tags {
    since: Time,
    known: HashMap<(String, String), Time>,
}
#[derive(Clone)]
struct Live {
    stamp: Time,
    module: Arc<Module>,
}

fn bad(code: &'static str, e: impl Into<String>) -> AppError {
    AppError::invalid(code, None, e)
}

impl Modules {
    pub async fn new(
        app: App,
        database: PgConnectOptions,
        cache: Cache,
        upstream: Upstream,
        commerce: Arc<dyn Commerce>,
        shares: Shares,
    ) -> Result<Self> {
        let db_closed = rc_db::modules_allowed(&app.db).await?.err();
        if let Some(why) = db_closed {
            tracing::warn!(why, "modules cannot have their own tables on this PostgreSQL");
        }
        let runtime = Runtime::new().map_err(AppError::internal)?;
        let journal = Journal::start(app.db.clone());
        // By the clock of the database: news about blocks have its time.
        let since = sqlx::query_scalar!("select now() as \"now!: Time\"").fetch_one(&app.db).await?;
        let me = Modules(Arc::new(Inner {
            app,
            database,
            runtime,
            cache,
            upstream,
            commerce,
            memory: shares.memory.unwrap_or_else(default_memory),
            tables: shares.tables.unwrap_or(TABLES).try_into().unwrap_or(i64::MAX),
            db_closed,
            live: RwLock::default(),
            running: RunningModules::default(),
            journal,
            kept: Kept::default(),
            tags: Mutex::new(Tags { since, known: HashMap::new() }),
            offers: OfferMemory::default(),
        }));
        me.refresh().await?;
        Ok(me)
    }

    /// A loaded and switched-on module.
    pub fn get(&self, id: &str) -> Option<Arc<Module>> {
        self.0.live.read().expect("modules").get(id).map(|l| l.module.clone())
    }

    pub(crate) fn running(&self) -> Vec<Arc<Module>> {
        self.0.live.read().expect("modules").values().map(|l| l.module.clone()).collect()
    }
    pub(crate) fn kept(&self) -> &Kept {
        &self.0.kept
    }
    pub(crate) fn offer_memory(&self) -> &OfferMemory {
        &self.0.offers
    }

    async fn load(&self, p: &Package, db: Option<GuestDb>) -> Result<Module> {
        let code = self.0.cache.get(&p.wasm).await.map_err(|e| bad("bad_module", e))?;
        let env = Env {
            app: self.0.app.clone(),
            manifest: p.manifest.clone(),
            db: db.map(Arc::new),
            upstream: self.0.upstream.clone(),
            commerce: self.0.commerce.clone(),
            shown: p.shown.clone(),
            locales: load_locales(&p.shown.locales).map_err(|e| bad("bad_package", e))?,
            memory: MemoryPool { used: 0.into(), limit: self.0.memory },
            journal: self.0.journal.clone(),
            quotas: Default::default(),
            core_db: Arc::new(Semaphore::new(2)),
            secret_reads: Default::default(),
        };
        self.0.runtime.load(env, &code).map_err(|e| bad("bad_module", e))
    }

    /// One installation of a module at a time, across all processes.
    async fn lock(&self, id: &str) -> Result<PgConnection> {
        let mut c = PgConnection::connect_with(&self.0.database).await?;
        let mine: bool =
            sqlx::query_scalar("select pg_try_advisory_lock(hashtextextended('module:' || $1, 0))").bind(id).fetch_one(&mut c).await?;
        if mine { Ok(c) } else { Err(AppError::conflict("busy", "this module is being changed by somebody else right now")) }
    }
    async fn some_store(&self) -> Result<String> {
        let id: Option<Uuid> = sqlx::query_scalar("select id from store order by id limit 1").fetch_optional(&self.0.app.db).await?;
        Ok(id.map(|i| i.to_string()).unwrap_or_default())
    }
    async fn view(&self, id: &str) -> Result<ModuleView> {
        let all = ListModules.run(&rc_app::ReadCtx { db: &self.0.app.db, who: &Who::system(), now: self.0.app.now() }).await?;
        all.into_iter().find(|m| m.id == id).ok_or(AppError::NotFound("module"))
    }
    async fn package(&self, id: &str, version: &str) -> Result<Package> {
        let key = sqlx::query_scalar!("select storage_key from module_package where module_id = $1 and version = $2", id, version)
            .fetch_optional(&self.0.app.db)
            .await?
            .ok_or(AppError::NotFound("package"))?;
        let bytes = self.0.app.files.get(&key).await?;
        Package::open(&bytes).map_err(|e| AppError::internal(format!("stored package {id} {version}: {e}")))
    }

    /// Rights that running modules have added, for the role editor.
    pub fn permissions(&self) -> Vec<String> {
        let live = self.0.live.read().expect("modules");
        let mut all: Vec<String> = live
            .iter()
            .flat_map(|(id, l)| l.module.env.manifest.admin.page.iter().map(move |p| format!("module:{id}:{}", p.permission)))
            .collect();
        all.sort();
        all.dedup();
        all
    }

    pub async fn list(&self, who: &Who) -> Result<Vec<ModuleView>> {
        self.0.app.query(who, &ListModules).await
    }
    pub async fn log(&self, who: &Who, id: &str, before: Option<Uuid>) -> Result<Vec<crate::commands::LogView>> {
        self.0.app.query(who, &ReadLog { id: id.into(), before }).await
    }
}

pub(crate) async fn store_password(app: &App, id: &str, password: &str) -> Result<()> {
    let mut c = app.db.acquire().await?;
    put_secret(&mut c, &app.keys, &db_secret(id), Place::default(), "password", Some(password)).await
}
fn db_secret(id: &str) -> String {
    format!("module-db.{id}")
}
