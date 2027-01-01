//! Modules loaded in this process, and their work in the background.

use super::{Live, Modules, bad, db_secret};
use crate::bindings::host::types::{CallContext, ModuleError};
use crate::runtime::{CallError, Module};
use futures::future::BoxFuture;
use rc_app::access::Mfa;
use rc_app::secrets::read_secret;
use rc_app::settings::Place;
use rc_app::worker::{EventRecord, JobError, Lease, MODULE_TASK, ModuleWork, Subscriber, Worker, who as background};
use rc_app::{Actor, App, AppError, Permission, Result, Scope, Who};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

impl Modules {
    /// Data for a table described in the manifest.
    pub async fn page(&self, who: &Who, id: &str, source: &str, ctx: CallContext, query: Value) -> Result<Value> {
        // Strangers must not learn which modules are installed.
        if matches!(who.actor, Actor::Anonymous | Actor::Staff { mfa: Mfa::Pending, .. }) {
            return Err(AppError::Unauthenticated);
        }
        let m = self.get(id).ok_or(AppError::NotFound("module"))?;
        let page = m.env.manifest.admin.page.iter().find(|p| p.source == source).ok_or(AppError::NotFound("page"))?;
        let scope = ctx.store_id.parse().map_or(Scope::All, Scope::Store);
        if !who.actor.may_key(&format!("module:{id}:{}", page.permission), scope) {
            return Err(AppError::Denied(Permission::ModuleRead));
        }
        let text = m.admin_fetch(who, ctx, source.into(), query.to_string()).await.0.map_err(call_error)?;
        serde_json::from_str(&text).map_err(|_| AppError::Unavailable("the module returned something that is not JSON".into()))
    }

    /// Forgets blocks that modules and owners have changed, whichever process it has happened in.
    async fn drop_old_blocks(&self) -> Result<()> {
        let since = self.0.tags.lock().expect("tags").since;
        // Transactions end later than they begin, so a little of what has been seen is read again.
        let rows = sqlx::query!(
            "select module_id, tag, dropped_at from module_tag where dropped_at > $1::timestamptz - interval '10 seconds'",
            since
        )
        .fetch_all(&self.0.app.db)
        .await?;
        let mut tags = self.0.tags.lock().expect("tags");
        for r in rows {
            tags.since = tags.since.max(r.dropped_at);
            let name = (r.module_id, r.tag);
            if tags.known.insert(name.clone(), r.dropped_at) != Some(r.dropped_at) {
                self.0.kept.drop_tag(&name.0, &name.1);
            }
        }
        let old = tags.since - jiff::SignedDuration::from_secs(60);
        tags.known.retain(|_, at| *at > old);
        Ok(())
    }

    /// Loads what has been switched on or updated and forgets the rest. Called often, so it reads one small query.
    pub async fn refresh(&self) -> Result<()> {
        self.drop_old_blocks().await?;
        let rows = sqlx::query!(
            "select m.id, m.version, m.updated_at, p.idle_memory from module m join module_package p on p.module_id = m.id and p.version = m.version
             where m.state in ('active', 'degraded')"
        )
        .fetch_all(&self.0.app.db)
        .await?;
        let mut next = HashMap::new();
        for r in rows {
            let same = self.0.live.read().expect("modules").get(&r.id).filter(|l| l.stamp == r.updated_at).cloned();
            if let Some(l) = same {
                next.insert(r.id, l);
                continue;
            }
            match self.start(&r.id, &r.version, r.idle_memory).await {
                Ok(module) => {
                    tracing::info!(module = r.id, version = r.version, "module loaded");
                    next.insert(r.id, Live { stamp: r.updated_at, module: Arc::new(module) });
                }
                // One broken module must not stop the others or the shop.
                Err(e) => {
                    tracing::error!(module = r.id, version = r.version, error = %e, "cannot load a module");
                    let text = format!("cannot be loaded: {e}");
                    sqlx::query!(
                        "update module set last_error = left($2, 2000) where id = $1 and last_error is distinct from left($2, 2000)",
                        r.id,
                        text
                    )
                    .execute(&self.0.app.db)
                    .await?;
                }
            }
        }
        let list = next
            .iter()
            .map(|(id, l)| ModuleWork {
                id: id.clone(),
                subscriber: l
                    .module
                    .env
                    .manifest
                    .provides
                    .contains_key("event-handler")
                    .then(|| Arc::new(Listener(l.module.clone())) as Arc<dyn Subscriber>),
            })
            .collect();
        let before = std::mem::replace(&mut *self.0.live.write().expect("modules"), next);
        for (id, old) in &before {
            if self.get(id).is_none_or(|now| !Arc::ptr_eq(&now, &old.module)) {
                self.0.kept.drop_module(id);
                self.0.offers.forget(id);
            }
        }
        self.0.running.set(list);
        Ok(())
    }
    async fn start(&self, id: &str, version: &str, idle_memory: i64) -> Result<Module> {
        let p = self.package(id, version).await?;
        let db = if p.manifest.permissions.db {
            let password = read_secret(&self.0.app.db, &self.0.app.keys, &db_secret(id), Place::default(), "password").await?;
            Some(self.guest_db(id, &password.ok_or(AppError::NotFound("database password of the module"))?))
        } else {
            None
        };
        let mut m = self.load(&p, db).await?;
        m.fit(idle_memory.max(0) as usize);
        Ok(m)
    }

    /// Keeps following the database until the process ends.
    pub async fn follow(self) {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = self.refresh().await {
                tracing::error!(error = %e, "cannot refresh modules");
            }
        }
    }

    /// Adds events and tasks of modules to a worker.
    pub fn register(&self, w: Worker) -> Worker {
        let me = self.clone();
        w.modules(self.0.running.clone()).job(MODULE_TASK, move |_, job, lease| {
            let me = me.clone();
            Box::pin(async move {
                let text = |k: &str| job.payload[k].as_str().unwrap_or_default().to_string();
                let id = text("module");
                // The module may have been switched off while the task was waiting.
                let Some(m) = me.get(&id) else { return Err(JobError::Retry(format!("{id} is not running"))) };
                let payload = job.payload.get("payload").unwrap_or(&Value::Null).to_string();
                m.task(&background(lease), text("task"), payload).await.0.map_err(work_error)
            })
        })
    }
}

fn call_error(e: CallError) -> AppError {
    match e {
        CallError::Module(ModuleError::InvalidInput(t)) => bad("module_refused", t),
        CallError::Module(ModuleError::NotConfigured(t)) => AppError::conflict("not_configured", t),
        CallError::Missing(c) => AppError::NotFound(c),
        e => AppError::Unavailable(e.to_string()),
    }
}
fn work_error(e: CallError) -> JobError {
    match &e {
        CallError::Module(ModuleError::InvalidInput(_) | ModuleError::Rejected(_)) => JobError::Fatal(e.to_string()),
        _ => JobError::Retry(e.to_string()),
    }
}

struct Listener(Arc<Module>);
impl Subscriber for Listener {
    fn name(&self) -> String {
        format!("module:{}", self.0.env.manifest.id)
    }
    fn deliver<'a>(&'a self, _: &'a App, event: &'a EventRecord, lease: &'a Lease) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async move {
            let who = background(lease);
            let ctx = CallContext {
                store_id: event.store_id.map(|s| s.to_string()).unwrap_or_default(),
                vendor_id: None,
                locale: "en".into(),
                currency: String::new(),
                request_id: who.request_id.clone(),
                sandbox: false,
            };
            self.0.event(&who, ctx, event).await.0.map_err(work_error)
        })
    }
}
