//! What is written to the database about modules. Slow work is done by [`crate::manager`] before this.

use crate::host::module_uuid;
use crate::manifest::Manifest;
use rc_app::{AppError, Command, Ctx, Event, Permission, Query, ReadCtx, Result, Scope, Time};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ModuleView {
    pub id: String,
    pub version: String,
    /// `installed` (waits for settings), `active`, `degraded` (fails, will be tried again), `disabled`,
    /// `uninstalled` (the data is kept).
    pub state: String,
    #[schema(value_type = Object)]
    pub manifest: Value,
    #[schema(value_type = Option<Object>)]
    pub settings_schema: Option<Value>,
    /// There is a version to go back to.
    pub previous_version: Option<String>,
    pub signed: bool,
    pub last_error: Option<String>,
    /// Disk space of the module's own tables.
    pub tables_bytes: i64,
    pub updated_at: Time,
}

pub struct ListModules;
impl Query for ListModules {
    type Output = Vec<ModuleView>;
    const PERMISSION: Permission = Permission::ModuleRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ModuleView>> {
        Ok(sqlx::query_as!(
            ModuleView,
            "select m.id, m.version, m.state, m.manifest, p.settings_schema, m.previous_version, m.publisher_key is not null as \"signed!\", m.last_error, m.updated_at,
                (select coalesce(sum(pg_total_relation_size(c.oid)), 0)::bigint from pg_class c join pg_namespace n on n.oid = c.relnamespace
                 where c.relkind = 'r' and n.nspname = 'mod_' || replace(replace(m.id, '.', '__'), '-', '_')) as \"tables_bytes!\"
             from module m join module_package p on p.module_id = m.id and p.version = m.version order by m.id"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct LogView {
    pub id: Uuid,
    pub at: Time,
    pub level: String,
    pub message: String,
    #[schema(value_type = Object)]
    pub fields: Value,
}
pub struct ReadLog {
    pub id: String,
    pub before: Option<Uuid>,
}
impl Query for ReadLog {
    type Output = Vec<LogView>;
    const PERMISSION: Permission = Permission::ModuleRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<LogView>> {
        Ok(sqlx::query_as!(
            LogView,
            "select id, at, level, message, fields from module_log where module_id = $1 and ($2::uuid is null or id < $2) order by id desc limit 100",
            self.id,
            self.before
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

/// A package the owner has uploaded at some point.
#[derive(Clone)]
pub struct PackageView {
    pub manifest: Manifest,
    pub sha256: [u8; 32],
    pub storage_key: String,
    pub settings_schema: Option<Value>,
    pub signed_by: Option<[u8; 32]>,
}

/// First step of installing: remembers the package and, for a new module, creates its row.
pub struct Register(pub PackageView);
impl Command for Register {
    /// Whether the module did not exist at all before.
    type Output = bool;
    const NAME: &'static str = "module.upload";
    const PERMISSION: Permission = Permission::ModuleManage;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<bool> {
        let (p, m) = (&self.0, &self.0.manifest);
        let version = m.version.to_string();
        let known = sqlx::query_scalar!("select sha256 from module_package where module_id = $1 and version = $2", m.id, version)
            .fetch_optional(&mut *ctx.db)
            .await?;
        if known.is_some_and(|k| k != p.sha256) {
            return Err(AppError::conflict(
                "version_exists",
                format!("another package with version {version} has already been uploaded; change the version"),
            ));
        }
        sqlx::query!(
            "insert into module_package (module_id, version, sha256, storage_key, manifest, settings_schema, signed_by) values ($1, $2, $3, $4, $5, $6, $7)
             on conflict do nothing",
            m.id,
            version,
            &p.sha256[..],
            p.storage_key,
            serde_json::to_value(m)?,
            p.settings_schema,
            p.signed_by.map(|k| k.to_vec())
        )
        .execute(&mut *ctx.db)
        .await?;
        let new = sqlx::query!(
            "insert into module (id, version, api_version, state, manifest, publisher_key) values ($1, $2, $3, 'installed', $4, $5) on conflict do nothing",
            m.id,
            version,
            m.api,
            serde_json::to_value(m)?,
            p.signed_by.map(|k| k.to_vec())
        )
        .execute(&mut *ctx.db)
        .await?;
        ctx.audit(Self::NAME, Some(("module", m.id.clone())), Some(json!({ "version": version, "sha256": hex::encode(p.sha256) }))).await?;
        Ok(new.rows_affected() == 1)
    }
}

/// Switches to a version: one transaction, so nobody sees a half-updated module.
pub struct Activate {
    pub manifest: Manifest,
    pub state: &'static str,
    pub error: Option<String>,
    pub granted: Vec<String>,
    /// Remember the current version to go back to.
    pub keep_previous: bool,
    pub idle_memory: i64,
    /// What subscribers are told, e.g. `module.updated`.
    pub event: &'static str,
}
impl Command for Activate {
    type Output = ();
    const NAME: &'static str = "module.switch";
    const PERMISSION: Permission = Permission::ModuleManage;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let m = &self.manifest;
        let version = m.version.to_string();
        let old = sqlx::query!("select version from module where id = $1 for update", m.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("module"))?;
        sqlx::query!(
            "update module m set version = $2, api_version = $3, state = $4, manifest = $5, granted_permissions = $6, last_error = $7, updated_at = clock_timestamp(),
                previous_version = case when $8 and m.version <> $2 then m.version when m.version <> $2 then null else m.previous_version end,
                publisher_key = coalesce(m.publisher_key, (select signed_by from module_package p where p.module_id = m.id and p.version = $2))
             where id = $1",
            m.id,
            version,
            m.api,
            self.state,
            serde_json::to_value(m)?,
            json!(self.granted),
            self.error,
            self.keep_previous
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("update module_package set idle_memory = $3 where module_id = $1 and version = $2", m.id, version, self.idle_memory)
            .execute(&mut *ctx.db)
            .await?;
        write_hooks(ctx, m).await?;
        ctx.audit(Self::NAME, Some(("module", m.id.clone())), Some(json!({ "from": old.version, "to": version, "state": self.state })))
            .await?;
        let payload = json!({ "module": m.id, "version": version });
        ctx.emit(Event { kind: self.event.into(), entity: ("module", module_uuid(&m.id)), store: None, payload }).await
    }
}

/// Where the core looks for modules at run time.
async fn write_hooks(ctx: &mut Ctx<'_>, m: &Manifest) -> Result<()> {
    let mut wanted: Vec<(String, &str)> = Vec::new();
    for (cap, p) in &m.provides {
        let policy = p.on_error.as_deref().unwrap_or(match cap.as_str() {
            "checkout-guard" => "block",
            "event-handler" | "scheduled-task" => "retry",
            _ => "skip",
        });
        if cap == "event-handler" {
            wanted.extend(p.events.iter().map(|e| (format!("event-handler:{e}"), policy)));
        } else {
            wanted.push((cap.clone(), policy));
        }
    }
    let names: Vec<String> = wanted.iter().map(|w| w.0.clone()).collect();
    sqlx::query!("delete from module_hook where module_id = $1 and capability <> all($2)", m.id, &names).execute(&mut *ctx.db).await?;
    for (cap, policy) in wanted {
        // What the owner has changed (order, policy, switched off) survives an update.
        sqlx::query!(
            "insert into module_hook (module_id, capability, failure_policy) values ($1, $2, $3) on conflict do nothing",
            m.id,
            cap,
            policy
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    let tasks: Vec<String> = m.schedule.iter().map(|s| s.task.clone()).collect();
    sqlx::query!("delete from schedule where module_id = $1 and kind <> all($2)", m.id, &tasks).execute(&mut *ctx.db).await?;
    for s in &m.schedule {
        rc_app::worker::schedule(&mut *ctx.db, &s.task, Some(&m.id), &s.cron, "UTC").await?;
    }
    Ok(())
}

/// `disabled` or `uninstalled`. Nothing is deleted in either case.
pub struct SwitchOff {
    pub id: String,
    pub uninstall: bool,
}
impl Command for SwitchOff {
    type Output = ();
    const NAME: &'static str = "module.switch_off";
    const PERMISSION: Permission = Permission::ModuleManage;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let state = if self.uninstall { "uninstalled" } else { "disabled" };
        let n = sqlx::query!(
            "update module set state = $2, updated_at = clock_timestamp(), last_error = null where id = $1 and state <> 'uninstalled'",
            self.id,
            state
        )
        .execute(&mut *ctx.db)
        .await?;
        if n.rows_affected() == 0 {
            return Err(AppError::NotFound("module"));
        }
        if self.uninstall {
            sqlx::query!("delete from module_hook where module_id = $1", self.id).execute(&mut *ctx.db).await?;
            sqlx::query!(
                "update event_delivery set status = 'done', finished_at = now(), last_error = 'the module is uninstalled' where subscriber = 'module:' || $1::text and status = 'pending'",
                self.id
            )
            .execute(&mut *ctx.db)
            .await?;
        }
        sqlx::query!("delete from schedule where module_id = $1", self.id).execute(&mut *ctx.db).await?;
        ctx.audit(Self::NAME, Some(("module", self.id.clone())), Some(json!({ "state": state }))).await
    }
}

/// Written by the breaker, both ways.
pub struct MarkDegraded {
    pub id: String,
    pub degraded: bool,
    pub error: Option<String>,
}
impl Command for MarkDegraded {
    type Output = ();
    const NAME: &'static str = "module.health_changed";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let error = self.error.as_ref().map(|e| e.replace('\0', ""));
        let (from, to) = if self.degraded { ("active", "degraded") } else { ("degraded", "active") };
        // updated_at stays: the module itself is the same and must not be reloaded.
        let n = sqlx::query!(
            "update module set state = $3, last_error = left($4, 2000) where id = $1 and state = $2",
            self.id,
            from,
            to,
            error
        )
        .execute(&mut *ctx.db)
        .await?;
        if n.rows_affected() == 1 {
            ctx.audit(Self::NAME, Some(("module", self.id.clone())), Some(json!({ "state": to, "error": error }))).await?;
        } else {
            ctx.audit(Self::NAME, Some(("module", self.id.clone())), None).await?;
        }
        Ok(())
    }
}

/// Everything the module has ever stored. The schema and the user are removed by the manager.
pub struct Erase {
    pub id: String,
}
impl Command for Erase {
    /// Files to delete.
    type Output = Vec<String>;
    const NAME: &'static str = "module.erase";
    const PERMISSION: Permission = Permission::ModuleManage;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Vec<String>> {
        let ns = format!("{}{}", rc_app::settings::MODULE, self.id);
        sqlx::query!("delete from setting where namespace = $1", ns).execute(&mut *ctx.db).await?;
        sqlx::query!("delete from secret where namespace = $1 or namespace = 'module-db.' || $2::text", ns, self.id)
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query!("delete from metafield where namespace = $1", self.id).execute(&mut *ctx.db).await?;
        sqlx::query!("delete from schedule where module_id = $1", self.id).execute(&mut *ctx.db).await?;
        // Hooks, log, storage and migrations go with the row.
        sqlx::query!("delete from module where id = $1", self.id).execute(&mut *ctx.db).await?;
        let files = sqlx::query_scalar!("delete from module_package where module_id = $1 returning storage_key", self.id)
            .fetch_all(&mut *ctx.db)
            .await?;
        ctx.audit(Self::NAME, Some(("module", self.id.clone())), None).await?;
        Ok(files)
    }
}
