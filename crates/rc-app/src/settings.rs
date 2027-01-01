//! Settings and secrets. A value of a vendor overrides that of the store, the store's overrides the common one.

use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Event, Query, ReadCtx};
use crate::secrets::put_secret;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// A setting of the core. Unknown keys are rejected, so a typo cannot silently do nothing.
struct Def {
    namespace: &'static str,
    key: &'static str,
    default: fn() -> Value,
    valid: fn(&Value) -> bool,
}
const CORE: &[Def] = &[
    // Whether strong permissions demand a second factor.
    Def { namespace: "core.security", key: "mfa_required", default: || json!(true), valid: Value::is_boolean },
    // Empty string turns scheduled backups off.
    Def { namespace: "core.backup", key: "schedule", default: || json!("30 3 * * *"), valid: |v| v.as_str().is_some_and(valid_cron) },
    Def { namespace: "core.backup", key: "keep", default: || json!(7), valid: |v| v.as_u64().is_some_and(|n| (1..=365).contains(&n)) },
    Def {
        namespace: "core.audit",
        key: "keep_days",
        default: || json!(730),
        valid: |v| v.as_u64().is_some_and(|n| (30..=3650).contains(&n)),
    },
];
fn valid_cron(s: &str) -> bool {
    s.is_empty() || crate::worker::next_run(s, "UTC", rc_db::Time::now()).is_ok()
}
pub const MODULE: &str = "module.";

/// Which copy of a setting: common, of a store, of a vendor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub store: Option<Uuid>,
    pub vendor: Option<Uuid>,
}
impl Place {
    pub fn scope(self) -> Scope {
        match (self.store, self.vendor) {
            (_, Some(v)) => Scope::Vendor(v),
            (Some(s), None) => Scope::Store(s),
            (None, None) => Scope::All,
        }
    }
}

/// Effective values of a namespace: common, then the store's, then the vendor's on top.
pub async fn effective(db: impl PgExecutor<'_>, namespace: &str, place: Place) -> Result<Map<String, Value>> {
    let Layers { mut inherited, own } = layers(db, namespace, place).await?;
    inherited.extend(own);
    Ok(inherited)
}
pub struct Layers {
    /// What is in force if nothing is set exactly here.
    pub inherited: Map<String, Value>,
    pub own: Map<String, Value>,
}
pub async fn layers(db: impl PgExecutor<'_>, namespace: &str, place: Place) -> Result<Layers> {
    let defaults = CORE.iter().filter(|d| d.namespace == namespace).map(|d| (d.key.to_string(), (d.default)()));
    let mut out = Layers { inherited: defaults.collect(), own: Map::new() };
    let rows = sqlx::query!(
        "select key, value, store_id is not distinct from $2 and vendor_id is not distinct from $3 as \"own!\"
         from setting where namespace = $1 and (store_id is null or store_id = $2) and (vendor_id is null or vendor_id = $3)
         order by vendor_id nulls first, store_id nulls first",
        namespace,
        place.store,
        place.vendor
    )
    .fetch_all(db)
    .await?;
    for r in rows {
        let layer = if r.own { &mut out.own } else { &mut out.inherited };
        layer.insert(r.key, r.value);
    }
    Ok(out)
}
/// A fingerprint of the values: if it is the same, nothing has been overwritten. Counters of separate rows
/// would not do, because removing one value and changing another may leave their sum as it was.
pub(crate) fn version(own: &Map<String, Value>) -> i64 {
    if own.is_empty() {
        return 0;
    }
    let hash = Sha256::digest(Value::Object(own.clone()).to_string());
    // 53 bits survive the trip through JavaScript.
    (u64::from_be_bytes(hash[..8].try_into().expect("8 bytes")) >> 11) as i64
}

pub(crate) async fn mfa_required(db: impl PgExecutor<'_>) -> Result<bool> {
    Ok(effective(db, "core.security", Place::default()).await?["mfa_required"] != json!(false))
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct SettingsView {
    /// Values set exactly here, not inherited.
    #[schema(value_type = Object)]
    pub own: Map<String, Value>,
    /// What is really in force.
    #[schema(value_type = Object)]
    pub effective: Map<String, Value>,
    /// Pass it back when saving, so that two people do not overwrite each other.
    pub version: i64,
    /// Names of secrets that have a value here. The values themselves are never shown.
    pub secrets: Vec<String>,
}

pub struct GetSettings {
    pub namespace: String,
    pub place: Place,
}
impl Query for GetSettings {
    type Output = SettingsView;
    const PERMISSION: Permission = Permission::SettingRead;
    fn scope(&self) -> Scope {
        self.place.scope()
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<SettingsView> {
        let Layers { inherited, own } = layers(ctx.db, &self.namespace, self.place).await?;
        let secrets = sqlx::query_scalar!(
            "select key from secret where namespace = $1 and store_id is not distinct from $2 and vendor_id is not distinct from $3 order by key",
            self.namespace,
            self.place.store,
            self.place.vendor
        )
        .fetch_all(ctx.db)
        .await?;
        Ok(SettingsView { version: version(&own), effective: inherited.into_iter().chain(own.clone()).collect(), own, secrets })
    }
}

/// Saves several values of a module at once. `null` removes the value, so the inherited one shows through.
/// The module manager checks them against the module's schema before this.
pub struct PutSettings {
    pub namespace: String,
    pub place: Place,
    pub values: Map<String, Value>,
    pub expected_version: Option<i64>,
}
impl Command for PutSettings {
    type Output = ();
    const NAME: &'static str = "setting.update";
    const PERMISSION: Permission = Permission::SettingWrite;
    fn scope(&self) -> Scope {
        self.place.scope()
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        if !self.namespace.starts_with(MODULE) {
            return Err(AppError::invalid("unknown_setting", None, "not a namespace of a module"));
        }
        save(ctx, Self::NAME, &self.namespace, self.place, &self.values, self.expected_version).await
    }
}

/// The same together with secrets: either everything is saved or nothing.
pub struct PutSettingsWithSecrets {
    pub settings: PutSettings,
    /// `None` removes the secret.
    pub secrets: Vec<(String, Option<String>)>,
}
impl Command for PutSettingsWithSecrets {
    type Output = ();
    const NAME: &'static str = "secret.update";
    const PERMISSION: Permission = Permission::SecretWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        self.settings.scope()
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let s = &self.settings;
        if !s.values.is_empty() && !ctx.who.actor.may(PutSettings::PERMISSION, s.scope()) {
            return Err(AppError::Denied(PutSettings::PERMISSION));
        }
        s.run(ctx).await?;
        for (key, value) in &self.secrets {
            if key.is_empty() || key.len() > 100 || value.as_ref().is_some_and(|v| v.is_empty() || v.len() > 16 << 10) {
                return Err(AppError::Invalid {
                    code: "bad_value",
                    field: Some(key.clone()),
                    detail: "a secret is 1 to 16384 bytes long".into(),
                });
            }
            put_secret(&mut *ctx.db, ctx.keys, &s.namespace, s.place, key, value.as_deref()).await?;
            let what = json!({ "key": key, "set": value.is_some() });
            ctx.audit(Self::NAME, Some(("secret", s.namespace.clone())), Some(what)).await?;
        }
        Ok(())
    }
}

/// Settings of the core. They turn protection on and off: the second factor, backups, the audit log.
/// So this takes a strong permission and the password.
pub struct PutCoreSettings {
    pub namespace: String,
    pub values: Map<String, Value>,
    pub expected_version: Option<i64>,
}
impl Command for PutCoreSettings {
    type Output = ();
    const NAME: &'static str = "setting.update_core";
    const PERMISSION: Permission = Permission::SystemManage;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        for (key, value) in &self.values {
            let invalid = |code, detail| AppError::Invalid { code, field: Some(key.clone()), detail };
            let def = CORE
                .iter()
                .find(|d| d.namespace == self.namespace && d.key == key)
                .ok_or_else(|| invalid("unknown_setting", format!("no setting {}.{key}", self.namespace)))?;
            if !value.is_null() && !(def.valid)(value) {
                return Err(invalid("bad_value", format!("{value} does not fit {key}")));
            }
        }
        save(ctx, Self::NAME, &self.namespace, Place::default(), &self.values, self.expected_version).await?;
        if self.namespace == "core.backup" { schedule_backup(&mut *ctx.db).await } else { Ok(()) }
    }
}

pub(crate) async fn save(
    ctx: &mut Ctx<'_>,
    action: &str,
    namespace: &str,
    place: Place,
    values: &Map<String, Value>,
    expected_version: Option<i64>,
) -> Result<()> {
    let Place { store, vendor } = place;
    // Serializes concurrent saves of the same namespace, including those that add new keys.
    sqlx::query!("select pg_advisory_xact_lock(hashtextextended($1, 0))", format!("{namespace}|{store:?}|{vendor:?}"))
        .execute(&mut *ctx.db)
        .await?;
    let old = layers(&mut *ctx.db, namespace, place).await?.own;
    if expected_version.is_some_and(|v| v != version(&old)) {
        return Err(AppError::conflict("stale", "someone else has changed these settings"));
    }
    let mut diff = Map::new();
    for (key, value) in values {
        let before = old.get(key);
        if before == Some(value) || (before.is_none() && value.is_null()) {
            continue;
        }
        diff.insert(key.clone(), json!({ "from": before, "to": value }));
        if value.is_null() {
            sqlx::query!(
                "delete from setting where namespace = $1 and key = $2 and store_id is not distinct from $3 and vendor_id is not distinct from $4",
                namespace,
                key,
                store,
                vendor
            )
            .execute(&mut *ctx.db)
            .await?;
        } else {
            sqlx::query!(
                "insert into setting (namespace, key, store_id, vendor_id, value, updated_at, updated_by) values ($1, $2, $3, $4, $5, $6, $7)
                 on conflict (store_id, vendor_id, namespace, key) do update
                 set value = excluded.value, version = setting.version + 1, updated_at = excluded.updated_at, updated_by = excluded.updated_by",
                namespace,
                key,
                store,
                vendor,
                value,
                ctx.now,
                ctx.who.actor.staff_id()
            )
            .execute(&mut *ctx.db)
            .await?;
        }
    }
    if diff.is_empty() {
        return Ok(());
    }
    let keys: Vec<_> = diff.keys().cloned().collect();
    ctx.audit(action, Some(("setting", namespace.into())), Some(Value::Object(diff))).await?;
    if let Some(store) = store {
        // Values may be private, so the event names only what has changed.
        let payload = json!({ "namespace": namespace, "keys": keys });
        ctx.emit(Event { kind: "setting.changed".into(), entity: ("store", store), store: Some(store), payload }).await?;
    }
    Ok(())
}

/// Brings the schedule in line with the setting.
pub async fn schedule_backup(db: &mut PgConnection) -> Result<()> {
    let cron = effective(&mut *db, "core.backup", Place::default()).await?["schedule"].as_str().unwrap_or_default().to_string();
    if cron.is_empty() {
        sqlx::query!("delete from schedule where kind = 'core.backup' and module_id is null").execute(db).await?;
        return Ok(());
    }
    crate::worker::schedule(db, "core.backup", None, &cron, "UTC").await
}
