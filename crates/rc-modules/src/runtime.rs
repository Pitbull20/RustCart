//! Loading modules and calling them. Every call gets a fresh instance: memory does not leak between
//! customers, and a crash leaves nothing behind. It costs tens of microseconds.

use crate::bindings::Everything;
use crate::bindings::exported::{
    admin_source, event_handler, lifecycle, payment_checkout, payment_operations, payment_webhooks, scheduled_task, shipping_labels,
    shipping_rates, shipping_suggest, shipping_tracking, storefront_block,
};
use crate::bindings::host::payment_types::Report;
use crate::bindings::host::types::{CallContext, ModuleError, Money};
use crate::compile::threads_per_module;
use crate::host::{Budget, Env, HANDLES, State};
use crate::journal::{Line, trim};
use crate::lanes::{self, CpuAccount};
use futures::future::BoxFuture;
use rc_app::Who;
use rc_app::worker::EventRecord;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use wasmtime::component::{Component, HasSelf, Instance, InstancePre, Linker, ResourceTable};
use wasmtime::{Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig, Store, UpdateDeadline};
use wasmtime_wasi::WasiCtxBuilder;
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;

use payment_checkout::{Offer, StartRequest, Started};
use payment_webhooks::Webhook;
use storefront_block::BlockOutput;

pub use shipping_labels::Label;
pub use shipping_rates::{Rate, RateRequest};
pub use shipping_tracking::Tracking;

/// How often the host checks whether a module has been working for too long.
const TICK: Duration = Duration::from_millis(1);
/// Memory of one instance. An engine of JavaScript inside needs more than plain code.
const MEMORY: usize = 128 << 20;
/// How much memory the host spends on data that crosses the border in one step.
const TRANSFER: usize = 4 << 20;
const FAILURES: u32 = 5;
const PAUSE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Total time, including waiting for the network.
    pub wall: Duration,
    /// Processor time only.
    pub cpu: Duration,
}
impl Limits {
    pub const CHECKOUT: Limits = Limits { wall: Duration::from_secs(4), cpu: Duration::from_millis(100) };
    /// Somebody has pressed «Pay» and looks at the screen, but the other side may be slow.
    pub const PAY: Limits = Limits { wall: Duration::from_secs(15), cpu: Duration::from_millis(200) };
    /// A page does not wait for so long, see [`crate::blocks`].
    pub const BLOCK: Limits = Limits { wall: Duration::from_secs(4), cpu: Duration::from_millis(100) };
    pub const PAGE: Limits = Limits { wall: Duration::from_secs(10), cpu: Duration::from_millis(500) };
    pub const EVENT: Limits = Limits { wall: Duration::from_secs(30), cpu: Duration::from_secs(1) };
    pub const TASK: Limits = Limits { wall: Duration::from_secs(300), cpu: Duration::from_secs(30) };
}

#[derive(Debug)]
pub enum CallError {
    /// The module itself reports an error.
    Module(ModuleError),
    /// The host has stopped the module: `wall`, `cpu`, `memory` or `host-calls`.
    Stopped(&'static str),
    Crashed(String),
    /// Switched off for a while after a series of failures.
    Open,
    /// All places are taken for longer than it makes sense to wait.
    Busy,
    /// The module has no such capability.
    Missing(&'static str),
}
impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallError::Module(e) => match e {
                ModuleError::InvalidInput(t) => write!(f, "invalid input: {t}"),
                ModuleError::NotConfigured(t) => write!(f, "not configured: {t}"),
                ModuleError::Rejected(t) => write!(f, "rejected: {t}"),
                ModuleError::Temporary(t) => write!(f, "temporary failure: {t}"),
                ModuleError::Internal(t) => write!(f, "internal error: {t}"),
            },
            CallError::Stopped(why) => write!(f, "stopped, limit exceeded: {why}"),
            CallError::Crashed(t) => write!(f, "crashed: {t}"),
            CallError::Open => f.write_str("switched off after a series of failures"),
            CallError::Busy => f.write_str("too many calls at once"),
            CallError::Missing(c) => write!(f, "the module has no {c}"),
        }
    }
}
impl CallError {
    /// For counting.
    fn word(&self) -> &'static str {
        match self {
            CallError::Module(_) => "refused",
            CallError::Stopped(_) => "stopped",
            CallError::Crashed(_) => "crashed",
            CallError::Open => "switched_off",
            CallError::Busy => "busy",
            CallError::Missing(_) => "missing",
        }
    }
    /// Whether the module is to blame. A wrong request or unfinished settings are not a failure.
    fn is_failure(&self) -> bool {
        matches!(self, CallError::Stopped(_) | CallError::Crashed(_) | CallError::Module(ModuleError::Internal(_)))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub total: Duration,
    pub peak_memory: usize,
    pub host_calls: u32,
    pub log_dropped: usize,
}

/// What is asked of a module that has taken money.
#[derive(Clone, Debug)]
pub struct Request {
    pub payment: String,
    /// What the provider calls the payment.
    pub known: String,
    pub amount: Money,
    pub key: String,
    /// The same may have been asked already.
    pub again: bool,
}

/// One per process: the compiler and the server must have the same settings.
pub fn engine() -> wasmtime::Result<&'static Engine> {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    if let Some(e) = ENGINE.get() {
        return Ok(e);
    }
    let mut pool = PoolingAllocationConfig::new();
    pool.total_component_instances(300)
        .total_core_instances(1500)
        .total_memories(300)
        .total_tables(600)
        .total_stacks(300)
        .max_memory_size(MEMORY)
        .max_unused_warm_slots(64)
        .linear_memory_keep_resident(256 << 10)
        .table_keep_resident(64 << 10)
        .async_stack_keep_resident(32 << 10);
    let mut config = Config::new();
    config.wasm_component_model(true).epoch_interruption(true).max_wasm_stack(512 << 10).async_stack_size(1 << 20);
    config.allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
    let fresh = Engine::new(&config)?;
    Ok(ENGINE.get_or_init(|| fresh))
}

pub struct Runtime {
    engine: &'static Engine,
    linker: Linker<State>,
}

impl Runtime {
    pub fn new() -> wasmtime::Result<Self> {
        let engine = engine()?;
        // A thread of the operating system: an endless loop in a module cannot stop it.
        static CLOCK: OnceLock<()> = OnceLock::new();
        if CLOCK.set(()).is_ok() {
            std::thread::Builder::new().name("epoch".into()).spawn(move || {
                loop {
                    engine.increment_epoch();
                    std::thread::sleep(TICK);
                }
            })?;
        }
        let mut linker = Linker::new(engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
        Everything::add_to_linker::<_, HasSelf<_>>(&mut linker, |s: &mut State| s)?;
        crate::bindings::js::jco::node::console::add_to_linker::<_, HasSelf<_>>(&mut linker, |s: &mut State| s)?;
        Ok(Runtime { engine, linker })
    }

    /// `code` is a file made by [`crate::compile::Cache`] and nobody else.
    pub fn load(&self, env: Env, code: &Path) -> Result<Module, String> {
        // SAFETY: the file is made by our own compiler and lies in a folder only the server can write to.
        #[allow(unsafe_code)]
        let component = unsafe { Component::deserialize_file(self.engine, code) }.map_err(|e| format!("{e:#}"))?;
        let pre = self.linker.instantiate_pre(&component).map_err(|e| format!("{e:#}"))?;
        let provides = &env.manifest.provides;
        // What is declared must really be there, so a manifest cannot lie.
        macro_rules! optional {
            ($name:literal, $m:ident) => {
                match $m::GuestIndices::new(&pre) {
                    Ok(i) => Some(i),
                    Err(e) if provides.contains_key($name) => return Err(format!("{} is declared but does not fit: {e:#}", $name)),
                    Err(_) => None,
                }
            };
        }
        Ok(Module {
            lifecycle: lifecycle::GuestIndices::new(&pre).map_err(|e| format!("lifecycle: {e:#}"))?,
            rates: optional!("shipping-rates", shipping_rates),
            suggest: optional!("shipping-suggest", shipping_suggest),
            labels: optional!("shipping-labels", shipping_labels),
            tracking: optional!("shipping-tracking", shipping_tracking),
            events: optional!("event-handler", event_handler),
            tasks: optional!("scheduled-task", scheduled_task),
            admin: optional!("admin-source", admin_source),
            pay: optional!("payment-checkout", payment_checkout),
            money: optional!("payment-operations", payment_operations),
            hooks: optional!("payment-webhooks", payment_webhooks),
            blocks: optional!("storefront-block", storefront_block),
            engine: self.engine,
            pre,
            slots: Semaphore::new(100),
            threads: Arc::new(Semaphore::new(threads_per_module())),
            cpu: Arc::default(),
            breaker: Breaker::default(),
            env: Arc::new(env),
        })
    }
}

/// After several failures in a row the module rests, then one call tries again.
#[derive(Default)]
struct Breaker {
    failures: AtomicU32,
    open_until: Mutex<Option<Instant>>,
    /// Stops the calls that are still running when the module is switched off: a hundred of them,
    /// each within its limits, would otherwise go on for seconds.
    running: Mutex<CancellationToken>,
}
impl Breaker {
    fn is_open(&self) -> bool {
        self.open_until.lock().expect("breaker").is_some_and(|t| t > Instant::now())
    }
    fn lets_in(&self) -> bool {
        let mut until = self.open_until.lock().expect("breaker");
        match *until {
            Some(t) if t > Instant::now() => false,
            Some(_) => {
                // Only this call is a probe, the others keep waiting for its result.
                *until = Some(Instant::now() + PAUSE);
                true
            }
            None => true,
        }
    }
    /// Returns `Some(open)` if the state has changed.
    fn record(&self, failed: bool) -> Option<bool> {
        if failed {
            let n = self.failures.fetch_add(1, Ordering::Relaxed) + 1;
            if n < FAILURES {
                return None;
            }
            let was = self.open_until.lock().expect("breaker").replace(Instant::now() + PAUSE);
            std::mem::take(&mut *self.running.lock().expect("breaker")).cancel();
            was.is_none().then_some(true)
        } else {
            self.failures.store(0, Ordering::Relaxed);
            self.open_until.lock().expect("breaker").take().map(|_| false)
        }
    }
}

pub struct Module {
    pub env: Arc<Env>,
    engine: &'static Engine,
    pre: InstancePre<State>,
    slots: Semaphore,
    threads: Arc<Semaphore>,
    cpu: Arc<CpuAccount>,
    breaker: Breaker,
    lifecycle: lifecycle::GuestIndices,
    rates: Option<shipping_rates::GuestIndices>,
    suggest: Option<shipping_suggest::GuestIndices>,
    labels: Option<shipping_labels::GuestIndices>,
    tracking: Option<shipping_tracking::GuestIndices>,
    events: Option<event_handler::GuestIndices>,
    tasks: Option<scheduled_task::GuestIndices>,
    admin: Option<admin_source::GuestIndices>,
    pay: Option<payment_checkout::GuestIndices>,
    money: Option<payment_operations::GuestIndices>,
    hooks: Option<payment_webhooks::GuestIndices>,
    blocks: Option<storefront_block::GuestIndices>,
}

type Work<'a, R> = BoxFuture<'a, wasmtime::Result<Result<R, ModuleError>>>;
pub type Outcome<R> = (Result<R, CallError>, Stats);

impl Module {
    fn state(&self, who: Who, limits: Limits) -> State {
        // The text of a panic gets here: without it the author would never know what has happened.
        let stderr = MemoryOutputPipe::new(4 << 10);
        let mut table = ResourceTable::new();
        table.set_max_capacity(HANDLES);
        State {
            env: self.env.clone(),
            who,
            table,
            // Empty: no files, environment, arguments or network.
            wasi: WasiCtxBuilder::new()
                .allow_tcp(false)
                .allow_udp(false)
                .allow_ip_name_lookup(false)
                .max_random_size(64 << 10)
                .stderr(stderr.clone())
                .build(),
            stderr,
            budget: Budget::DEFAULT,
            memory_limit: MEMORY.min(self.env.memory.limit),
            memory_held: 0,
            peak_memory: 0,
            cpu_ticks_left: (limits.cpu.as_millis() / TICK.as_millis()) as u64,
            stopped: None,
            log: Vec::new(),
            log_dropped: 0,
        }
    }

    /// The heart of the host: a fresh instance, all the limits, one call, cleaning up.
    async fn call<R: Send + 'static>(
        &self,
        who: &Who,
        what: &'static str,
        limits: Limits,
        f: impl for<'a> FnOnce(&'a mut Store<State>, &'a Instance) -> Work<'a, R> + Send + 'static,
    ) -> Outcome<R> {
        let id = &self.env.manifest.id;
        let done = self.guarded(who, limits, f).instrument(tracing::info_span!("module", id, what)).await;
        let result = done.0.as_ref().map_or_else(CallError::word, |_| "ok");
        metrics::counter!("rustcart_module_calls_total", "module" => id.clone(), "what" => what, "result" => result).increment(1);
        metrics::histogram!("rustcart_module_call_seconds", "module" => id.clone(), "what" => what).record(done.1.total);
        done
    }
    async fn guarded<R: Send + 'static>(
        &self,
        who: &Who,
        limits: Limits,
        f: impl for<'a> FnOnce(&'a mut Store<State>, &'a Instance) -> Work<'a, R> + Send + 'static,
    ) -> Outcome<R> {
        let started = Instant::now();
        if self.breaker.is_open() {
            return (Err(CallError::Open), Stats::default());
        }
        let deadline = tokio::time::Instant::now() + limits.wall;
        let Ok(slot) = tokio::time::timeout_at(deadline, self.slots.acquire()).await else {
            return (Err(CallError::Busy), Stats::default());
        };
        let _slot = slot.expect("never closed");
        // It may have been switched off while this call was waiting for a slot.
        if !self.breaker.lets_in() {
            return (Err(CallError::Open), Stats::default());
        }
        let switched_off = self.breaker.running.lock().expect("breaker").clone();
        let (engine, pre, state) = (self.engine, self.pre.clone(), self.state(who.clone(), limits));
        let work = async move {
            let mut store = Store::new(engine, state);
            store.limiter(|s| s);
            store.set_hostcall_fuel(TRANSFER);
            store.set_epoch_deadline(1);
            store.epoch_deadline_callback(|mut ctx| {
                let s = ctx.data_mut();
                match s.cpu_ticks_left.checked_sub(1) {
                    Some(left) => {
                        s.cpu_ticks_left = left;
                        // The thread goes to the neighbours after every tick.
                        Ok(UpdateDeadline::Yield(1))
                    }
                    None => {
                        s.stopped = Some("cpu");
                        Err(wasmtime::Error::msg("out of processor time"))
                    }
                }
            });
            let result = async {
                let instance = pre.instantiate_async(&mut store).await?;
                f(&mut store, &instance).await
            }
            .await;
            let s = store.data_mut();
            let stats = Stats {
                total: Duration::ZERO,
                peak_memory: s.peak_memory,
                host_calls: Budget::DEFAULT.calls - s.budget.calls,
                log_dropped: s.log_dropped,
            };
            let result = match result {
                Ok(r) => r.map_err(CallError::Module),
                Err(e) => {
                    let stderr = String::from_utf8_lossy(&s.stderr.contents()).trim().to_string();
                    Err(match s.stopped {
                        Some(why) => CallError::Stopped(why),
                        None if !stderr.is_empty() => CallError::Crashed(stderr),
                        None => CallError::Crashed(format!("{:#}", e.root_cause())),
                    })
                }
            };
            (result, stats, std::mem::take(&mut s.log))
        };
        let lanes = lanes::run(self.cpu.clone(), self.threads.clone(), work);
        let (result, mut stats, log) = tokio::select! {
            done = lanes => done,
            _ = tokio::time::sleep_until(deadline) => (Err(CallError::Stopped("wall")), Stats::default(), Vec::new()),
            _ = switched_off.cancelled() => return (Err(CallError::Open), Stats::default()),
        };
        stats.total = started.elapsed();
        self.save_log(who, log, stats.log_dropped, result.as_ref().err());
        let failure = result.as_ref().err().filter(|e| e.is_failure()).map(ToString::to_string);
        if let Some(open) = self.breaker.record(failure.is_some()) {
            self.report(open, failure);
        }
        (result, stats)
    }

    fn save_log(&self, who: &Who, mut log: Vec<Line>, dropped: usize, error: Option<&CallError>) {
        let lost = trim(&self.env.quotas.log, &mut log) + dropped;
        // Outside of the quota: a talkative module must not hide its own crash.
        if let Some(e) = error.filter(|e| e.is_failure()) {
            log.push(Line::new("error", &e.to_string(), serde_json::json!({})));
        }
        if lost > 0
            && let Some(last) = log.last_mut()
        {
            last.fields["lines_lost"] = lost.into();
        }
        self.env.journal.write(&self.env.manifest.id, &who.request_id, log);
    }

    pub(crate) fn complain(&self, text: &str) {
        let mut log = vec![Line::new("error", text, serde_json::json!({}))];
        trim(&self.env.quotas.log, &mut log);
        self.env.journal.write(&self.env.manifest.id, "", log);
    }

    fn report(&self, open: bool, error: Option<String>) {
        let (app, id) = (self.env.app.clone(), self.env.manifest.id.clone());
        tokio::spawn(async move {
            let c = crate::commands::MarkDegraded { id: id.clone(), degraded: open, error };
            if let Err(e) = app.execute(&Who::system(), &c).await {
                tracing::error!(module = id, error = %e, "cannot save the state of a module");
            }
        });
    }

    /// How many calls may run at once, judging by the memory an idle instance takes. The rest wait
    /// in a queue rather than fail.
    pub fn fit(&mut self, peak_memory: usize) {
        self.slots = Semaphore::new((self.env.memory.limit / (peak_memory.max(1 << 20) * 5 / 4)).clamp(2, 100));
    }

    /// Free threads and used memory: after any attack they must return to what they were.
    pub fn usage(&self) -> (usize, usize) {
        (self.threads.available_permits(), self.env.memory.used.load(Ordering::Relaxed))
    }
    fn limits(&self, capability: &str, default: Limits) -> Limits {
        let asked = self.env.manifest.provides.get(capability).and_then(|p| p.timeout_ms).map(Duration::from_millis);
        // A module may ask for less time, never for more.
        Limits { wall: asked.map_or(default.wall, |a| a.min(default.wall)), ..default }
    }

    pub async fn setup(&self, who: &Who, previous: Option<String>) -> Outcome<()> {
        let i = self.lifecycle.clone();
        self.call(who, "setup", Limits::EVENT, move |s, x| {
            Box::pin(async move { i.load(&mut *s, x)?.call_setup(&mut *s, previous.as_deref()).await })
        })
        .await
    }
    pub async fn health(&self, who: &Who, store: String) -> Outcome<String> {
        let i = self.lifecycle.clone();
        self.call(who, "health", Limits::PAGE, move |s, x| Box::pin(async move { i.load(&mut *s, x)?.call_health(&mut *s, &store).await }))
            .await
    }
    pub async fn event(&self, who: &Who, ctx: CallContext, e: &EventRecord) -> Outcome<()> {
        let e = event_handler::Event {
            id: e.id.to_string(),
            kind: e.kind.clone(),
            version: e.version.max(0) as u16,
            aggregate_id: e.aggregate_id.to_string(),
            sequence: e.sequence.max(0) as u64,
            occurred_at: e.occurred_at.to_string(),
            payload: e.payload.to_string(),
        };
        self.handle_event(who, ctx, e).await
    }
    pub async fn fetch_payment(&self, who: &Who, ctx: CallContext, payment: String, known: Option<String>) -> Outcome<Report> {
        let Some(i) = self.pay.clone() else { return (Err(CallError::Missing("payment-checkout")), Stats::default()) };
        self.call(who, "payment-checkout", Limits::PAGE, move |s, x| {
            Box::pin(async move { i.load(&mut *s, x)?.call_fetch(&mut *s, &ctx, &payment, known.as_deref()).await })
        })
        .await
    }
    pub async fn capture(&self, who: &Who, ctx: CallContext, r: Request) -> Outcome<Report> {
        let Some(i) = self.money.clone() else { return (Err(CallError::Missing("payment-operations")), Stats::default()) };
        self.call(who, "payment-operations", Limits::EVENT, move |s, x| {
            Box::pin(async move { i.load(&mut *s, x)?.call_capture(&mut *s, &ctx, &r.payment, &r.known, &r.amount, &r.key, r.again).await })
        })
        .await
    }
    pub async fn refund(&self, who: &Who, ctx: CallContext, r: Request) -> Outcome<Report> {
        let Some(i) = self.money.clone() else { return (Err(CallError::Missing("payment-operations")), Stats::default()) };
        self.call(who, "payment-operations", Limits::EVENT, move |s, x| {
            Box::pin(async move { i.load(&mut *s, x)?.call_refund(&mut *s, &ctx, &r.payment, &r.known, &r.amount, &r.key, r.again).await })
        })
        .await
    }
    pub async fn void(
        &self,
        who: &Who,
        ctx: CallContext,
        payment: String,
        known: Option<String>,
        key: String,
        release: bool,
    ) -> Outcome<Report> {
        let Some(i) = self.money.clone() else { return (Err(CallError::Missing("payment-operations")), Stats::default()) };
        self.call(who, "payment-operations", Limits::EVENT, move |s, x| {
            Box::pin(async move { i.load(&mut *s, x)?.call_void(&mut *s, &ctx, &payment, known.as_deref(), &key, release).await })
        })
        .await
    }
}

macro_rules! capability_calls {
    ($( $name:ident($field:ident $cap:literal $limits:ident; $($arg:ident: $ty:ty),*) -> $ret:ty = $call:ident; )*) => { impl Module { $(
        pub async fn $name(&self, who: &Who, $($arg: $ty),*) -> Outcome<$ret> {
            let Some(i) = self.$field.clone() else { return (Err(CallError::Missing($cap)), Stats::default()) };
            self.call(who, $cap, self.limits($cap, Limits::$limits), move |s, x| Box::pin(async move {
                i.load(&mut *s, x)?.$call(&mut *s, $(&$arg),*).await
            })).await
        }
    )* } };
}
capability_calls! {
    rates(rates "shipping-rates" CHECKOUT; ctx: CallContext, req: RateRequest) -> Vec<Rate> = call_rates;
    validate(rates "shipping-rates" CHECKOUT; ctx: CallContext, code: String, req: RateRequest, values: String) -> () = call_validate;
    suggest(suggest "shipping-suggest" CHECKOUT; ctx: CallContext, field: String, query: String, values: String) -> String = call_suggest;
    create_label(labels "shipping-labels" EVENT; ctx: CallContext, shipment: String, key: String) -> Label = call_create;
    cancel_label(labels "shipping-labels" EVENT; ctx: CallContext, no: String) -> () = call_cancel;
    track(tracking "shipping-tracking" EVENT; ctx: CallContext, no: String) -> Vec<Tracking> = call_track;
    offers(pay "payment-checkout" CHECKOUT; ctx: CallContext) -> Vec<Offer> = call_offers;
    start_payment(pay "payment-checkout" PAY; ctx: CallContext, req: StartRequest) -> Started = call_start;
    receive(hooks "payment-webhooks" PAGE; ctx: CallContext, hook: Webhook) -> Vec<Report> = call_receive;
    handle_event(events "event-handler" EVENT; ctx: CallContext, event: event_handler::Event) -> () = call_handle;
    task(tasks "scheduled-task" TASK; task: String, payload: String) -> () = call_run;
    admin_fetch(admin "admin-source" PAGE; ctx: CallContext, source: String, query: String) -> String = call_fetch;
    render_block(blocks "storefront-block" BLOCK; ctx: CallContext, block: String, settings: String, page: String) -> BlockOutput = call_render;
    admin_submit(admin "admin-source" PAGE; ctx: CallContext, action: String, payload: String) -> String = call_submit;
}
