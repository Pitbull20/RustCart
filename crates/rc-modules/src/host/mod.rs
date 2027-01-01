//! The state of one call and everything the host does for a module.

mod background;
mod basics;
mod commerce;
mod network;
mod settings;
mod storage;

pub use background::module_uuid;
pub use basics::load_locales;
pub use commerce::{Commerce, NoCommerce, Order, Product, Shipment, ShipmentData, VariantItem};

use crate::bindings::host::types;
use crate::blocks::Shown;
use crate::guest_db::SharedDb;
use crate::journal::{Journal, Line};
use crate::manifest::Manifest;
use crate::net::Upstream;
use crate::quota::Quotas;
use fluent_bundle::FluentResource;
use fluent_bundle::concurrent::FluentBundle;
use rc_app::settings::MODULE;
use rc_app::{App, Who};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;
use wasmtime::component::{Resource, ResourceTable};
use wasmtime::{Error, ResourceLimiter, Result};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

/// What a module may ask for during one call.
#[derive(Clone, Copy)]
pub struct Budget {
    pub calls: u32,
    pub log_bytes: usize,
}
impl Budget {
    pub const DEFAULT: Budget = Budget { calls: 10_000, log_bytes: 64 << 10 };
}
/// A request that goes to the database of the core costs as much as this many simple ones.
pub(super) const DB_COST: u32 = 20;
/// Things of the host that one call may hold at once. A thing takes a few hundred bytes outside of the
/// module's own memory, so without a limit it would be a way around it.
pub const HANDLES: usize = 4_000;

/// Memory of all living instances of a module together.
pub struct MemoryPool {
    pub used: AtomicUsize,
    pub limit: usize,
}

/// Everything about the module that does not change from call to call.
pub struct Env {
    pub app: App,
    pub manifest: Manifest,
    pub db: Option<SharedDb>,
    pub upstream: Upstream,
    pub commerce: Arc<dyn Commerce>,
    pub locales: BTreeMap<String, FluentBundle<FluentResource>>,
    pub shown: Arc<Shown>,
    pub memory: MemoryPool,
    pub journal: Journal,
    pub quotas: Quotas,
    /// Connections of the core that calls of this module may hold together. Without this limit a module
    /// that hammers its storage would leave no connection for the shop.
    pub core_db: Arc<Semaphore>,
    /// When each secret was last written to the audit log: once an hour is enough to know.
    pub secret_reads: Mutex<HashMap<String, Instant>>,
}

pub struct State {
    pub env: Arc<Env>,
    pub who: Who,
    pub table: ResourceTable,
    pub wasi: WasiCtx,
    pub stderr: MemoryOutputPipe,
    pub budget: Budget,
    pub memory_limit: usize,
    pub memory_held: usize,
    pub peak_memory: usize,
    pub cpu_ticks_left: u64,
    /// Why the host has stopped the module: more precise than the text of the crash.
    pub stopped: Option<&'static str>,
    pub log: Vec<Line>,
    pub log_dropped: usize,
}
impl Drop for State {
    fn drop(&mut self) {
        self.env.memory.used.fetch_sub(self.memory_held, Ordering::Relaxed);
    }
}
impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}
impl ResourceLimiter for State {
    fn memory_growing(&mut self, current: usize, desired: usize, _max: Option<usize>) -> Result<bool> {
        let more = desired.saturating_sub(current);
        let pool = &self.env.memory;
        let fits = desired <= self.memory_limit
            && pool.used.try_update(Ordering::Relaxed, Ordering::Relaxed, |u| Some(u + more).filter(|n| *n <= pool.limit)).is_ok();
        if !fits {
            self.stopped = Some("memory");
            return Ok(false);
        }
        self.memory_held += more;
        self.peak_memory = self.peak_memory.max(desired);
        Ok(true)
    }
    fn table_growing(&mut self, _current: usize, desired: usize, _max: Option<usize>) -> Result<bool> {
        Ok(desired <= 100_000)
    }
}

/// An error of the core that the module must not see in detail.
pub(super) fn trouble(e: impl std::fmt::Display) -> Error {
    tracing::error!(error = %e, "host function failed");
    Error::msg("the host is in trouble, try again later")
}
pub(super) fn uuid(s: &str) -> Option<Uuid> {
    s.parse().ok()
}

impl State {
    pub(super) fn id(&self) -> &str {
        &self.env.manifest.id
    }
    pub(super) fn namespace(&self) -> String {
        format!("{MODULE}{}", self.id())
    }
    /// Every request to the host costs one call of the budget.
    pub(super) fn charge(&mut self) -> Result<()> {
        self.spend(1)
    }
    /// For functions that use the database of the core: a higher price and a place in the module's queue.
    pub(super) async fn core_db(&mut self) -> Result<(Arc<Env>, OwnedSemaphorePermit)> {
        self.spend(DB_COST)?;
        let env = self.env.clone();
        let permit = env.core_db.clone().acquire_owned().await?;
        Ok((env, permit))
    }
    fn spend(&mut self, price: u32) -> Result<()> {
        match self.budget.calls.checked_sub(price) {
            Some(left) => {
                self.budget.calls = left;
                Ok(())
            }
            None => {
                self.stopped = Some("host-calls");
                Err(Error::msg("too many host calls"))
            }
        }
    }
    pub(super) fn write_log(&mut self, level: &'static str, message: String, fields: serde_json::Value) {
        let line = Line::new(level, &message, fields);
        // A talkative module does not crash, but the excess is not kept.
        match self.budget.log_bytes.checked_sub(line.cost()) {
            Some(left) => {
                self.budget.log_bytes = left;
                self.log.push(line);
            }
            None => self.log_dropped += 1,
        }
    }
    pub(super) fn hand_out<T: Send + 'static>(&mut self, thing: T) -> Result<Resource<T>> {
        self.table.push(thing).map_err(|e| {
            self.stopped = Some("handles");
            e.into()
        })
    }
    pub(super) fn shipment(&mut self, r: &Resource<Shipment>) -> Result<Arc<ShipmentData>> {
        self.charge()?;
        Ok(self.table.get(r)?.0.clone())
    }
}

impl types::Host for State {}
impl crate::bindings::host::payment_types::Host for State {}
