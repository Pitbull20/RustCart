//! Work of modules, and how much of it may run at once.

use super::Subscriber;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

/// A module that runs in this process.
#[derive(Clone)]
pub struct ModuleWork {
    pub id: String,
    /// `None` if it does not listen to events.
    pub subscriber: Option<Arc<dyn Subscriber>>,
}

/// Which modules this worker can serve. Who gets an event is decided by `module_hook` in the database,
/// so an event is never lost because some process has not noticed a new module yet.
#[derive(Clone, Default)]
pub struct RunningModules(Arc<RwLock<Vec<ModuleWork>>>);
impl RunningModules {
    pub fn set(&self, list: Vec<ModuleWork>) {
        *self.0.write().expect("modules") = list;
    }
    pub(super) fn all(&self) -> Vec<ModuleWork> {
        self.0.read().expect("modules").clone()
    }
}

/// Jobs of this kind belong to the module named in the payload.
pub const MODULE_TASK: &str = "module.task";

/// How many slots each module takes right now.
#[derive(Default)]
pub(super) struct Slots(Mutex<HashMap<String, usize>>);
pub(super) struct Slot {
    of: Arc<Slots>,
    module: String,
}
impl Slots {
    pub(super) fn take(self: &Arc<Self>, module: &str) -> Slot {
        *self.0.lock().expect("slots").entry(module.into()).or_default() += 1;
        Slot { of: self.clone(), module: module.into() }
    }
    pub(super) fn used(&self, module: &str) -> usize {
        self.0.lock().expect("slots").get(module).copied().unwrap_or(0)
    }
    pub(super) fn total(&self) -> usize {
        self.0.lock().expect("slots").values().sum()
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(n) = self.of.0.lock().expect("slots").get_mut(&self.module) {
            *n -= 1;
        }
    }
}
