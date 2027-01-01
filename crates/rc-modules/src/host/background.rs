//! Events and tasks.

use super::{State, trouble};
use crate::bindings::host::background;
use rc_app::queue::{NewJob, enqueue};
use rc_app::worker::MODULE_TASK;
use rc_app::{Command, Ctx, Event, Permission, Scope, Who};
use serde_json::json;
use uuid::Uuid;
use wasmtime::Result;

/// Of an event or a task.
const PAYLOAD: usize = 64 << 10;
/// What an event or a task takes in the database besides its payload.
const RECORD_COST: usize = 1 << 10;

impl State {
    /// Checks a payload and pays for keeping it.
    fn background(&self, payload: &str) -> std::result::Result<serde_json::Value, String> {
        if !self.env.manifest.permissions.events {
            return Err("denied: permissions.events is not granted".into());
        }
        if payload.len() > PAYLOAD {
            return Err(format!("the payload is larger than {} KB", PAYLOAD >> 10));
        }
        let value = serde_json::from_str(payload).map_err(|_| "the payload is not JSON")?;
        if !self.env.quotas.background.take(RECORD_COST + payload.len()) {
            return Err("too many events and tasks, slow down".into());
        }
        Ok(value)
    }
}

/// Events of modules have no entity of their own, so the module itself is one.
pub fn module_uuid(id: &str) -> Uuid {
    use sha2::{Digest, Sha256};
    let h: [u8; 32] = Sha256::digest(id.as_bytes()).into();
    uuid::Builder::from_custom_bytes(h[..16].try_into().expect("16 bytes")).into_uuid()
}

impl background::Host for State {
    async fn enqueue(
        &mut self,
        task: String,
        payload: String,
        delay: u32,
        unique: Option<String>,
    ) -> Result<std::result::Result<(), String>> {
        self.charge()?;
        if !self.env.manifest.provides.contains_key("scheduled-task") {
            return Ok(Err("the module has no scheduled-task".into()));
        }
        let payload = match self.background(&payload) {
            Ok(p) => p,
            Err(e) => return Ok(Err(e)),
        };
        let mut job = NewJob::new(MODULE_TASK, json!({ "module": self.id(), "task": task, "payload": payload }));
        job.delay = jiff::SignedDuration::from_secs(delay.into());
        job.unique_key = unique.map(|u| format!("{}:{u}", self.id()));
        // A module must not bury the queue of the shop under its own work.
        job.priority = 200;
        let (env, _permit) = self.core_db().await?;
        let mut c = env.app.db.acquire().await.map_err(trouble)?;
        let waiting = sqlx::query_scalar!(
            "select count(*) as \"n!\" from job where kind = 'module.task' and status = 'queued' and payload->>'module' = $1",
            env.manifest.id
        )
        .fetch_one(&mut *c)
        .await
        .map_err(trouble)?;
        if waiting >= 1_000 {
            return Ok(Err("a thousand tasks of this module are already waiting".into()));
        }
        enqueue(&mut c, job).await.map_err(trouble)?;
        Ok(Ok(()))
    }
    async fn publish(&mut self, kind: String, payload: String) -> Result<std::result::Result<(), String>> {
        self.charge()?;
        if kind.is_empty() || kind.len() > 100 || !kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        {
            return Ok(Err("the kind is lowercase letters, digits, dots and dashes, up to 100".into()));
        }
        let payload = match self.background(&payload) {
            Ok(p) => p,
            Err(e) => return Ok(Err(e)),
        };
        let c = Publish { module: self.id().into(), kind: format!("{}/{kind}", self.id()), payload };
        let (env, _permit) = self.core_db().await?;
        env.app.execute(&Who::system(), &c).await.map_err(trouble)?;
        Ok(Ok(()))
    }
    async fn invalidate(&mut self, tag: String) -> Result<()> {
        self.charge()?;
        // A block with such a tag has never been kept, so there is nothing to drop.
        if !crate::blocks::good_tag(&tag) {
            return Ok(());
        }
        // Old prices are worse than a slow block. Everything of the module is one record, however often it is written.
        let tag = if self.env.quotas.background.take(RECORD_COST) {
            tag
        } else {
            self.write_log("warn", "too many tags at once: all blocks of the module are forgotten".into(), json!({}));
            String::new()
        };
        let (env, _permit) = self.core_db().await?;
        // Every process reads it, this one too: see `Modules::refresh`.
        crate::blocks::drop_tag(&env.app.db, &env.manifest.id, &tag).await.map_err(trouble)?;
        Ok(())
    }
}
struct Publish {
    module: String,
    kind: String,
    payload: serde_json::Value,
}
impl Command for Publish {
    type Output = ();
    const NAME: &'static str = "module.publish";
    const PERMISSION: Permission = Permission::System;
    // The outbox itself is the record, and the audit log is kept for years.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> rc_app::Result<()> {
        ctx.emit(Event {
            kind: self.kind.clone().into(),
            entity: ("module", module_uuid(&self.module)),
            store: None,
            payload: self.payload.clone(),
        })
        .await
    }
}
