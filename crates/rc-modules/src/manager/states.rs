//! Switching on and off, going back, erasing.

use super::{Modules, bad};
use crate::commands::{Activate, Erase, ModuleView, SwitchOff};
use crate::guest_db::{self};
use rc_app::{AppError, Permission, Result, Scope, Who};

impl Modules {
    /// Switches on after configuring, after switching off, or brings an uninstalled module back with its data.
    pub async fn enable(&self, who: &Who, id: &str) -> Result<ModuleView> {
        self.0.app.authorize(who, Permission::ModuleManage, Scope::All, false).await?;
        let _lock = self.lock(id).await?;
        let old = self.installed(id).await?.ok_or(AppError::NotFound("module"))?;
        let p = self.package(id, &old.version.to_string()).await?;
        let db = if p.manifest.permissions.db { Some(self.prepare_db(&p).await?) } else { None };
        let module = self.load(&p, db).await?;
        let (health, stats) = module.health(who, self.some_store().await?).await;
        health.map_err(|e| bad("not_ready", e.to_string()))?;
        let c = Activate {
            manifest: p.manifest,
            state: "active",
            error: None,
            granted: old.granted,
            keep_previous: true,
            idle_memory: stats.peak_memory as i64,
            event: "module.enabled",
        };
        self.0.app.execute(who, &c).await?;
        self.refresh().await?;
        self.view(id).await
    }

    pub async fn disable(&self, who: &Who, id: &str) -> Result<()> {
        self.0.app.execute(who, &SwitchOff { id: id.into(), uninstall: false }).await?;
        self.refresh().await
    }

    /// Keeps settings, tables and packages: installing or enabling again continues from the same place.
    pub async fn uninstall(&self, who: &Who, id: &str) -> Result<()> {
        self.0.app.authorize(who, Permission::ModuleManage, Scope::All, true).await?;
        let _lock = self.lock(id).await?;
        self.0.app.execute(who, &SwitchOff { id: id.into(), uninstall: true }).await?;
        guest_db::lock(&self.0.app.db, id).await?;
        self.refresh().await
    }

    /// Back to the version before the last update.
    pub async fn rollback(&self, who: &Who, id: &str) -> Result<ModuleView> {
        self.0.app.authorize(who, Permission::ModuleManage, Scope::All, true).await?;
        let _lock = self.lock(id).await?;
        let old = self.installed(id).await?.ok_or(AppError::NotFound("module"))?;
        let previous = old.previous.ok_or(AppError::conflict("nothing_to_roll_back", "there is no previous version"))?;
        let p = self.package(id, &previous).await?;
        self.load(&p, None).await?;
        let c = Activate {
            manifest: p.manifest,
            state: "active",
            error: None,
            granted: old.granted,
            keep_previous: false,
            idle_memory: 0,
            event: "module.rolled_back",
        };
        self.0.app.execute(who, &c).await?;
        self.refresh().await?;
        self.view(id).await
    }

    /// Irreversible, so the name has to be typed, and only after uninstalling.
    pub async fn erase(&self, who: &Who, id: &str, typed: &str) -> Result<()> {
        self.0.app.authorize(who, Permission::ModuleManage, Scope::All, true).await?;
        let _lock = self.lock(id).await?;
        let old = self.installed(id).await?.ok_or(AppError::NotFound("module"))?;
        if typed != id {
            return Err(AppError::invalid("wrong_name", "confirm", "type the id of the module exactly"));
        }
        if old.state != "uninstalled" {
            return Err(AppError::conflict("still_installed", "uninstall the module first"));
        }
        self.erase_everything(who, id).await
    }
    pub(super) async fn erase_everything(&self, who: &Who, id: &str) -> Result<()> {
        guest_db::drop_role(&self.0.app.db, id).await?;
        for f in self.0.app.execute(who, &Erase { id: id.into() }).await? {
            self.0.app.files.delete(&f).await?;
        }
        Ok(())
    }
}
