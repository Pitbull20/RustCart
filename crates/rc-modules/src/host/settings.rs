//! Settings and secrets.

use super::{State, trouble, uuid};
use crate::bindings::host::settings;
use rc_app::secrets::read_secret;
use rc_app::settings::{Place, effective};
use rc_app::{Command, Ctx, Permission, Scope, Who};
use serde_json::json;
use std::time::{Duration, Instant};
use wasmtime::Result;

impl settings::Host for State {
    async fn get(&mut self, store: String, vendor: Option<String>) -> Result<String> {
        let (env, _permit) = self.core_db().await?;
        let place = Place { store: uuid(&store), vendor: vendor.as_deref().and_then(uuid) };
        let namespace = self.namespace();
        let v = effective(&env.app.db, &namespace, place).await.map_err(trouble)?;
        Ok(serde_json::Value::Object(v).to_string())
    }
    async fn secret(&mut self, store: String, vendor: Option<String>, key: String) -> Result<Option<String>> {
        let (env, _permit) = self.core_db().await?;
        let place = Place { store: uuid(&store), vendor: vendor.as_deref().and_then(uuid) };
        let namespace = self.namespace();
        let value = read_secret(&env.app.db, &env.app.keys, &namespace, place, &key).await.map_err(trouble)?;
        if value.is_some() {
            let hour = Duration::from_secs(3600);
            let slot = format!("{store}|{vendor:?}|{key}");
            let fresh = {
                let mut seen = env.secret_reads.lock().expect("secret reads");
                let fresh = seen.get(&slot).is_none_or(|t| t.elapsed() > hour);
                if fresh {
                    seen.insert(slot, Instant::now());
                }
                fresh
            };
            if fresh {
                let c = SecretRead { module: env.manifest.id.clone(), key };
                env.app.execute(&Who::system(), &c).await.map_err(trouble)?;
            }
        }
        Ok(value)
    }
}
struct SecretRead {
    module: String,
    key: String,
}
impl Command for SecretRead {
    type Output = ();
    const NAME: &'static str = "secret.read";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> rc_app::Result<()> {
        ctx.audit(Self::NAME, Some(("module", self.module.clone())), Some(json!({ "key": self.key }))).await
    }
}
