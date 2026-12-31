//! What a module may use up over time, not in one call: a patient module could otherwise fill the disk
//! or keep the database busy without breaking a single limit.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Fills at a steady rate up to `burst`.
pub struct Bucket {
    burst: f64,
    per_second: f64,
    level: Mutex<(f64, Instant)>,
}
impl Bucket {
    pub fn new(burst: f64, per_second: f64) -> Self {
        Bucket { burst, per_second, level: Mutex::new((burst, Instant::now())) }
    }
    fn change<R>(&self, f: impl FnOnce(&mut f64) -> R) -> R {
        let mut l = self.level.lock().expect("bucket");
        l.0 = (l.0 + l.1.elapsed().as_secs_f64() * self.per_second).min(self.burst);
        l.1 = Instant::now();
        f(&mut l.0)
    }
    /// Takes the whole amount or nothing.
    pub fn take(&self, amount: usize) -> bool {
        self.change(|level| {
            let enough = *level >= amount as f64;
            if enough {
                *level -= amount as f64;
            }
            enough
        })
    }
    pub fn is_empty(&self) -> bool {
        self.change(|level| *level <= 0.0)
    }
    /// For work whose price is known only afterwards. May leave a debt.
    pub fn spend(&self, seconds: Duration) {
        self.change(|level| *level -= seconds.as_secs_f64());
    }
}

/// Quotas of one module.
pub struct Quotas {
    /// Bytes of the log.
    pub log: Bucket,
    /// Bytes of events and tasks: each is kept for days.
    pub background: Bucket,
}
impl Default for Quotas {
    fn default() -> Self {
        Quotas { log: Bucket::new(128.0 * 1024.0, 1024.0), background: Bucket::new(4.0 * 1024.0 * 1024.0, 8.0 * 1024.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_runs_dry_and_fills_again() {
        let b = Bucket::new(10.0, 1000.0);
        assert!(b.take(6) && !b.take(6));
        b.spend(Duration::from_secs(1000));
        assert!(b.is_empty() && !b.take(1));
        std::thread::sleep(Duration::from_millis(1100));
        assert!(b.take(10) && !b.take(10), "never more than the burst");
    }
}
