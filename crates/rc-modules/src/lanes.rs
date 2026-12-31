//! Two lanes for module code.
//!
//! The fast one is the ordinary server threads. The slow one is separate threads with the lowest
//! priority of the operating system. Every module has an account of processor time that refills as time
//! passes. While there is something left, calls go through the fast lane. A module that has overspent
//! goes to the slow one: it takes idle processor time but does not push its neighbours.
//! Waiting for the network or the database costs nothing.
//!
//! Limits per call are not enough: at stage E0 a hundred calls within their limits took the whole server.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Instant;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

fn slow_lane() -> &'static Handle {
    static LANE: OnceLock<Runtime> = OnceLock::new();
    LANE.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads((cores() / 2).max(1))
            .thread_name("modules-slow")
            .enable_all()
            .on_thread_start(|| {
                #[cfg(target_os = "linux")]
                #[allow(unsafe_code)]
                // SAFETY: a plain system call; 0 means "this thread".
                unsafe {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 19);
                }
            })
            .build()
            .expect("threads of the slow lane")
    })
    .handle()
}

/// Processor time of one module, in microseconds.
pub struct CpuAccount {
    balance: AtomicI64,
    refilled_at: AtomicU64,
    started: Instant,
    /// Microseconds added per millisecond.
    rate: i64,
    cap: i64,
    /// How many calls have moved to the slow lane.
    pub demoted: AtomicU64,
}
impl Default for CpuAccount {
    fn default() -> Self {
        // A quarter of all cores constantly, plus 50 ms of work in advance.
        CpuAccount {
            balance: AtomicI64::new(50_000),
            refilled_at: AtomicU64::new(0),
            started: Instant::now(),
            rate: (cores() * 250) as i64,
            cap: 50_000,
            demoted: AtomicU64::new(0),
        }
    }
}
impl CpuAccount {
    fn charge(&self, micros: i64) {
        self.balance.fetch_sub(micros, Ordering::Relaxed);
    }
    fn exhausted(&self) -> bool {
        let now = self.started.elapsed().as_millis() as u64;
        let last = self.refilled_at.load(Ordering::Relaxed);
        if now > last && self.refilled_at.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            let add = (now - last) as i64 * self.rate;
            let _ = self.balance.try_update(Ordering::Relaxed, Ordering::Relaxed, |b| Some((b + add).clamp(-10 * self.cap, self.cap)));
        }
        self.balance.load(Ordering::Relaxed) <= 0
    }
}

/// Measures every poll and charges it to the module.
struct Metered<T> {
    inner: Pin<Box<dyn Future<Output = T> + Send>>,
    account: Arc<CpuAccount>,
}
impl<T> Future for Metered<T> {
    type Output = T;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let t = Instant::now();
        let r = self.inner.as_mut().poll(cx);
        self.account.charge(t.elapsed().as_micros() as i64);
        r
    }
}

enum Stage<T> {
    Fast(Metered<T>),
    Slow(JoinHandle<T>),
    Moving,
}
type Waiting = Pin<Box<dyn Future<Output = Result<OwnedSemaphorePermit, AcquireError>> + Send>>;

/// A call that moves itself to the slow lane once the module has overspent.
pub struct Lanes<T> {
    stage: Stage<T>,
    account: Arc<CpuAccount>,
    /// How many threads of the fast lane the module may take at once.
    threads: Arc<Semaphore>,
    waiting: Option<Waiting>,
}

pub fn run<T: Send + 'static>(
    account: Arc<CpuAccount>,
    threads: Arc<Semaphore>,
    work: impl Future<Output = T> + Send + 'static,
) -> Lanes<T> {
    Lanes { stage: Stage::Fast(Metered { inner: Box::pin(work), account: account.clone() }), account, threads, waiting: None }
}

impl<T: Send + 'static> Future for Lanes<T> {
    type Output = T;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let me = &mut *self;
        if matches!(me.stage, Stage::Fast(_)) && me.account.exhausted() {
            let Stage::Fast(work) = std::mem::replace(&mut me.stage, Stage::Moving) else { unreachable!() };
            me.waiting = None;
            me.account.demoted.fetch_add(1, Ordering::Relaxed);
            me.stage = Stage::Slow(slow_lane().spawn(work));
        }
        match &mut me.stage {
            Stage::Slow(task) => Pin::new(task).poll(cx).map(|r| match r {
                Ok(v) => v,
                Err(e) => std::panic::resume_unwind(e.into_panic()),
            }),
            Stage::Fast(work) => {
                // The permit is held only while the code really runs, not while it waits for something.
                let _permit = match (&mut me.waiting, me.threads.clone().try_acquire_owned()) {
                    (None, Ok(p)) => p,
                    (waiting, free) => {
                        drop(free);
                        let w = waiting.get_or_insert_with(|| Box::pin(me.threads.clone().acquire_owned()));
                        match w.as_mut().poll(cx) {
                            Poll::Ready(p) => {
                                *waiting = None;
                                p.expect("never closed")
                            }
                            Poll::Pending => return Poll::Pending,
                        }
                    }
                };
                Pin::new(work).poll(cx)
            }
            Stage::Moving => unreachable!(),
        }
    }
}
impl<T> Drop for Lanes<T> {
    fn drop(&mut self) {
        // The overall time limit drops the call: it must stop in the slow lane too.
        if let Stage::Slow(task) = &self.stage {
            task.abort();
        }
    }
}
