//! From a package to a working module.

use super::{Modules, bad, db_secret, store_password};
use crate::bindings::host::types::ModuleError;
use crate::commands::{Activate, ModuleView, PackageView, Register};
use crate::guest_db::{self, GuestDb};
use crate::package::Package;
use crate::runtime::CallError;
use bytes::Bytes;
use rc_app::secrets::read_secret;
use rc_app::settings::Place;
use rc_app::{AppError, Permission, Result, Scope, Who};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// One thing the module asks for.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Asked {
    /// `net:example.com`, `db`, `customers.pii`…
    pub key: String,
    /// The author's explanation, if any.
    pub reason: Option<String>,
    /// Already allowed for the installed version.
    pub granted: bool,
}
/// Shown to the owner before anything is installed.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Inspection {
    #[schema(value_type = Object)]
    pub manifest: Value,
    pub asks: Vec<Asked>,
    pub signed: bool,
    pub installed_version: Option<String>,
    /// Reasons why it cannot be installed.
    pub problems: Vec<Obstacle>,
}
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Obstacle {
    /// `not_newer`, `other_publisher` or `db_closed`.
    pub code: &'static str,
    pub detail: String,
}
#[derive(Debug, Default, Clone)]
pub struct InstallOptions {
    /// Permission keys the owner has agreed to.
    pub accept: Vec<String>,
    pub allow_unsigned: bool,
}

pub(super) struct Installed {
    pub(super) version: semver::Version,
    pub(super) state: String,
    pub(super) granted: Vec<String>,
    pub(super) publisher: Option<Vec<u8>>,
    pub(super) previous: Option<String>,
}

impl Modules {
    pub(super) async fn installed(&self, id: &str) -> Result<Option<Installed>> {
        let row = sqlx::query!("select version, state, granted_permissions, publisher_key, previous_version from module where id = $1", id)
            .fetch_optional(&self.0.app.db)
            .await?;
        row.map(|r| {
            Ok(Installed {
                version: r.version.parse().map_err(AppError::internal)?,
                state: r.state,
                granted: serde_json::from_value(r.granted_permissions)?,
                publisher: r.publisher_key,
                previous: r.previous_version,
            })
        })
        .transpose()
    }

    /// Everything that can be said about a package without running it.
    fn judge(&self, p: &Package, old: Option<&Installed>) -> Vec<Obstacle> {
        let mut out = Vec::new();
        if let Some(old) = old {
            if old.publisher.as_deref().is_some_and(|k| p.signed_by.is_none_or(|s| s != k)) {
                out.push(Obstacle { code: "other_publisher", detail: "the installed module is signed by another publisher".into() });
            }
            if old.state != "uninstalled" && p.manifest.version <= old.version {
                out.push(Obstacle { code: "not_newer", detail: format!("version {} is already installed", old.version) });
            }
        }
        if let Some(why) = self.0.db_closed.filter(|_| p.manifest.permissions.db) {
            out.push(Obstacle { code: "db_closed", detail: format!("the module needs its own tables, but {why}") });
        }
        out
    }

    pub async fn inspect(&self, who: &Who, bytes: &[u8]) -> Result<Inspection> {
        self.0.app.authorize(who, Permission::ModuleManage, Scope::All, false).await?;
        let p = Package::open(bytes).map_err(|e| bad("bad_package", e))?;
        let old = self.installed(&p.manifest.id).await?;
        let granted = old.as_ref().map(|o| o.granted.clone()).unwrap_or_default();
        Ok(Inspection {
            asks: p
                .manifest
                .permissions
                .keys()
                .into_iter()
                .map(|key| Asked {
                    reason: p.manifest.permissions.pii.clone().filter(|_| key == "customers.pii"),
                    granted: granted.contains(&key),
                    key,
                })
                .collect(),
            signed: p.signed_by.is_some(),
            installed_version: old.as_ref().map(|o| o.version.to_string()),
            problems: self.judge(&p, old.as_ref()),
            manifest: serde_json::to_value(&p.manifest)?,
        })
    }

    /// Installs a new module or updates an existing one. The old version keeps working until the new one is ready.
    /// If anything fails, everything stays as it was.
    pub async fn install(&self, who: &Who, bytes: Bytes, o: InstallOptions) -> Result<ModuleView> {
        let app = &self.0.app;
        app.authorize(who, Permission::ModuleManage, Scope::All, true).await?;
        let p = Package::open(&bytes).map_err(|e| bad("bad_package", e))?;
        let id = p.manifest.id.clone();
        let _lock = self.lock(&id).await?;
        let old = self.installed(&id).await?;
        if let Some(o) = self.judge(&p, old.as_ref()).into_iter().next() {
            return Err(AppError::conflict(o.code, o.detail));
        }
        if p.signed_by.is_none() && !o.allow_unsigned {
            return Err(bad("unsigned", "the package is not signed; allow it explicitly if you trust its origin"));
        }
        let asked = p.manifest.permissions.keys();
        let allowed = |k: &String| o.accept.contains(k) || old.as_ref().is_some_and(|i| i.granted.contains(k));
        let missing: Vec<&str> = asked.iter().filter(|k| !allowed(k)).map(String::as_str).collect();
        if !missing.is_empty() {
            return Err(bad("consent_required", missing.join(", ")));
        }
        // Compile before anything is written: most broken packages end here.
        self.0.cache.get(&p.wasm).await.map_err(|e| bad("bad_module", e))?;

        let storage_key = format!("modules/{id}/{}.rcm", hex::encode(p.sha256));
        app.files.put(&storage_key, bytes).await?;
        let view = PackageView {
            manifest: p.manifest.clone(),
            sha256: p.sha256,
            storage_key,
            settings_schema: p.settings_schema.clone(),
            signed_by: p.signed_by,
        };
        let new = app.execute(who, &Register(view)).await?;
        let was_active = old.as_ref().is_some_and(|o| ["active", "degraded"].contains(&o.state.as_str()));
        match self.bring_up(who, &p, asked, old.as_ref(), was_active).await {
            Ok(()) => {}
            Err(e) => {
                self.undo(who, &id, &p, new).await;
                return Err(e);
            }
        }
        self.refresh().await?;
        self.view(&id).await
    }

    async fn bring_up(&self, who: &Who, p: &Package, granted: Vec<String>, old: Option<&Installed>, was_active: bool) -> Result<()> {
        let id = &p.manifest.id;
        let db = if p.manifest.permissions.db { Some(self.prepare_db(p).await?) } else { None };
        let module = self.load(p, db).await?;
        let previous = old.map(|o| o.version.to_string());
        let (ready, first) = module.setup(who, previous).await;
        ready.map_err(|e| bad("setup_failed", format!("{id}: {e}")))?;
        let (health, second) = module.health(who, self.some_store().await?).await;
        let error = health.err();
        // A broken update must not replace a working version. Missing settings or a silent outside
        // service are not the module's fault.
        let broken = matches!(&error, Some(CallError::Stopped(_) | CallError::Crashed(_) | CallError::Module(ModuleError::Internal(_))));
        if let Some(e) = error.as_ref().filter(|_| broken) {
            return Err(bad("health_failed", format!("{id}: {e}")));
        }
        let state = if error.is_none() || was_active { "active" } else { "installed" };
        let c = Activate {
            manifest: p.manifest.clone(),
            state,
            error: error.map(|e| e.to_string()),
            granted,
            keep_previous: old.is_some_and(|o| o.state != "uninstalled"),
            idle_memory: first.peak_memory.max(second.peak_memory) as i64,
            event: if old.is_none_or(|o| o.state == "uninstalled") { "module.installed" } else { "module.updated" },
        };
        self.0.app.execute(who, &c).await
    }

    /// Removes the traces of a failed installation. A failed update leaves only migrations, which by the
    /// rules must suit the old version as well.
    async fn undo(&self, who: &Who, id: &str, p: &Package, new: bool) {
        let result: Result<()> = async {
            if new {
                self.erase_everything(who, id).await?;
            } else {
                let version = p.manifest.version.to_string();
                let key = sqlx::query_scalar!(
                    "delete from module_package p where module_id = $1 and version = $2
                     and not exists (select from module m where m.id = p.module_id and $2 in (m.version, m.previous_version)) returning storage_key",
                    id,
                    version
                )
                .fetch_optional(&self.0.app.db)
                .await?;
                if let Some(k) = key {
                    self.0.app.files.delete(&k).await?;
                }
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            tracing::error!(module = id, error = %e, "cannot clean up after a failed installation");
        }
    }

    pub(super) fn guest_db(&self, id: &str, password: &str) -> GuestDb {
        GuestDb::new(&self.0.database, id, password, self.0.tables)
    }

    /// The user, the schema and new migrations.
    pub(super) async fn prepare_db(&self, p: &Package) -> Result<GuestDb> {
        let (app, id) = (&self.0.app, &p.manifest.id);
        let failed = |name: &str, e: String| bad("migration_failed", format!("{name}: {e}"));
        let known = read_secret(&app.db, &app.keys, &db_secret(id), Place::default(), "password").await?;
        let known = known.map(|password| self.guest_db(id, &password));
        // The password is useless if the user was locked by uninstalling.
        let (db, applied) = match known {
            Some(db) if let Ok(applied) = db.applied().await => (db, applied),
            _ => {
                let db = self.new_password(id).await?;
                let applied = db.applied().await.map_err(|e| failed("the schema", e))?;
                (db, applied)
            }
        };
        let mut fresh = Vec::new();
        for (name, sql) in &p.migrations {
            let sum: [u8; 32] = Sha256::digest(sql.as_bytes()).into();
            match applied.get(name) {
                Some(s) if s[..] != sum => {
                    return Err(bad(
                        "migration_changed",
                        format!("migration {name} has been applied with other contents; add a new one instead"),
                    ));
                }
                Some(_) => {}
                None => fresh.push((name, sql, sum)),
            }
        }
        if fresh.is_empty() {
            guest_db::check_schema(&app.db, id).await.map_err(|e| failed("the schema", e))?;
            return Ok(db);
        }
        guest_db::allow_big_sorts(&app.db, id).await?;
        let result: Result<()> = async {
            for (name, sql, sum) in fresh {
                db.migrate(name, sql, &sum).await.map_err(|e| failed(name, e))?;
                guest_db::check_schema(&app.db, id).await.map_err(|e| failed(name, e))?;
            }
            Ok(())
        }
        .await;
        // Even a failed migration could have changed the password of its own user, so it is set again
        // in any case, and the running version is told to connect anew.
        let db = self.new_password(id).await?;
        sqlx::query!("update module set updated_at = clock_timestamp() where id = $1", id).execute(&app.db).await?;
        if result.is_err() {
            self.refresh().await?;
        }
        result.map(|()| db)
    }
    async fn new_password(&self, id: &str) -> Result<GuestDb> {
        let app = &self.0.app;
        let password = guest_db::provision(&app.db, id).await?;
        store_password(app, id, &password).await?;
        Ok(self.guest_db(id, &password))
    }
}
