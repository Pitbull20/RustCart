//! Settings of a module, checked by its own schema.

use super::{Modules, bad};
use crate::blocks::drop_tag;
use crate::package::{is_secret, settings_validator};
use jsonschema::error::ValidationErrorKind;
use rc_app::settings::{Layers, MODULE, Place, PutSettings, PutSettingsWithSecrets, layers};
use rc_app::{AppError, Permission, Result, Who};
use serde_json::{Map, Value, json};

impl Modules {
    /// Checks values against the module's schema and saves them. Fields marked `x-secret` become secrets.
    /// `null` removes a value, and the inherited one is in force again.
    pub async fn put_settings(&self, who: &Who, id: &str, place: Place, given: Map<String, Value>, version: Option<i64>) -> Result<()> {
        let app = &self.0.app;
        app.authorize(who, Permission::SettingWrite, place.scope(), false).await?;
        let schema = sqlx::query_scalar!(
            "select p.settings_schema from module m join module_package p on p.module_id = m.id and p.version = m.version where m.id = $1",
            id
        )
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::NotFound("module"))?
        .unwrap_or(json!({ "type": "object", "properties": {} }));
        let namespace = format!("{MODULE}{id}");
        let known = |key: &str| schema["properties"].get(key).is_some();
        let (secrets, values): (Map<_, _>, Map<_, _>) = given.into_iter().partition(|(k, _)| is_secret(&schema["properties"][k.as_str()]));

        let Layers { inherited, mut own } = layers(&app.db, &namespace, place).await?;
        for (key, value) in &values {
            if value.is_null() {
                own.remove(key);
            } else if known(key) {
                own.insert(key.clone(), value.clone());
            } else {
                return Err(invalid("unknown_setting", key, format!("the module has no setting {key}")));
            }
        }
        // What an older version of the module has left does not concern this one.
        let mut all: Map<String, Value> = inherited.into_iter().chain(own).filter(|(k, _)| known(k)).collect();
        all.extend(secrets.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())));
        let saved = sqlx::query_scalar!(
            "select key from secret where namespace = $1 and (store_id is null or store_id = $2) and (vendor_id is null or vendor_id = $3)",
            namespace,
            place.store,
            place.vendor
        )
        .fetch_all(&app.db)
        .await?;
        check(&schema, &saved, all)?;

        let secrets = secrets
            .into_iter()
            .map(|(key, v)| match v {
                Value::Null => Ok((key, None)),
                Value::String(s) => Ok((key, Some(s))),
                _ => Err(invalid("bad_value", &key, "a secret is a string")),
            })
            .collect::<Result<Vec<_>>>()?;
        let c = PutSettings { namespace, place, values, expected_version: version };
        // Secrets ask for the password, ordinary settings do not. Everything is saved, or nothing is.
        if secrets.is_empty() {
            app.execute(who, &c).await?;
        } else {
            app.execute(who, &PutSettingsWithSecrets { settings: c, secrets }).await?;
        }
        // What blocks say depends on them, and the owner is going to look right away.
        self.kept().drop_tag(id, "");
        self.offer_memory().forget(id);
        Ok(drop_tag(&app.db, id, "").await?)
    }
}

fn invalid(code: &'static str, field: &str, detail: impl Into<String>) -> AppError {
    AppError::Invalid { code, field: Some(field.into()), detail: detail.into() }
}

/// `saved` are secrets that already have a value. They are not decrypted for this, only known to exist.
pub(crate) fn check(schema: &Value, saved: &[String], values: Map<String, Value>) -> Result<()> {
    let mut schema = schema.clone();
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|r| !r.as_str().is_some_and(|r| saved.iter().any(|s| s == r)));
    }
    let v = settings_validator(&schema).map_err(|e| bad("bad_package", e))?;
    let values = Value::Object(values);
    let Some(e) = v.iter_errors(&values).next() else { return Ok(()) };
    let mut path: Vec<String> = e.instance_path().to_string().split('/').filter(|p| !p.is_empty()).map(Into::into).collect();
    let code = match e.kind() {
        // The path leads to the object, but it is the missing field that has to be shown.
        ValidationErrorKind::Required { property } => {
            path.extend(property.as_str().map(Into::into));
            "required"
        }
        _ => "bad_value",
    };
    Err(AppError::Invalid { code, field: (!path.is_empty()).then(|| path.join(".")), detail: e.to_string() })
}
