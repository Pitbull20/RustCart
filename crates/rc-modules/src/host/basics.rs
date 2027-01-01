//! Log, texts and rights: things that need nothing but memory.

use super::{State, uuid};
use crate::bindings::host::{access, i18n, log};
use crate::bindings::js::jco::node::console;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use rc_app::{Actor, Scope};
use serde_json::json;
use std::collections::BTreeMap;
use wasmtime::Result;

impl log::Host for State {
    fn write(&mut self, level: log::Level, message: String, fields: Vec<(String, String)>) -> Result<()> {
        self.charge()?;
        let level = match level {
            log::Level::Debug => "debug",
            log::Level::Info => "info",
            log::Level::Warn => "warn",
            log::Level::Error => "error",
        };
        self.write_log(
            level,
            message,
            fields
                .into_iter()
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .map(|(k, v)| (k, json!(v)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        );
        Ok(())
    }
}
impl console::Host for State {
    fn write(&mut self, to: console::OutputDestination, value: String) -> Result<()> {
        self.charge()?;
        self.write_log(if matches!(to, console::OutputDestination::Stderr) { "error" } else { "info" }, value, json!({}));
        Ok(())
    }
    fn is_terminal(&mut self, _: console::OutputDestination) -> Result<bool> {
        Ok(false)
    }
    fn color_depth(&mut self, _: console::OutputDestination) -> Result<u8> {
        Ok(1)
    }
}

/// A text may repeat what it gets a hundred times.
const MOST_GIVEN: usize = 10 << 10;

pub fn load_locales(source: &BTreeMap<String, String>) -> std::result::Result<BTreeMap<String, FluentBundle<FluentResource>>, String> {
    source
        .iter()
        .map(|(lang, text)| {
            if rc_kernel::fluent::too_deep(text) {
                return Err(format!("locales/{lang}.ftl: too many braces in one text"));
            }
            let id = lang.parse::<unic_langid::LanguageIdentifier>().map_err(|_| format!("locales/{lang}.ftl: not a language"))?;
            let res = FluentResource::try_new(text.clone()).map_err(|(_, e)| format!("locales/{lang}.ftl: {e:?}"))?;
            let mut b = FluentBundle::new_concurrent(vec![id]);
            // Isolation marks around arguments break comparisons and look like garbage in plain text.
            b.set_use_isolating(false);
            b.add_resource(res).map_err(|e| format!("locales/{lang}.ftl: {e:?}"))?;
            Ok((lang.clone(), b))
        })
        .collect()
}
impl i18n::Host for State {
    fn text(&mut self, locale: String, key: String, args: Vec<(String, String)>) -> Result<String> {
        self.charge()?;
        if let Some((name, _)) = args.iter().find(|(_, v)| v.len() > MOST_GIVEN) {
            self.write_log("error", format!("the text \"{key}\": {name} is larger than {} KB", MOST_GIVEN >> 10), json!({}));
            return Ok(key);
        }
        let base = locale.split('-').next().unwrap_or_default().to_string();
        for lang in [locale.as_str(), &base, "en"] {
            let Some(b) = self.env.locales.get(lang) else { continue };
            let Some(pattern) = b.get_message(&key).and_then(|m| m.value()) else { continue };
            let args: FluentArgs<'_> = args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            return Ok(b.format_pattern(pattern, Some(&args), &mut Vec::new()).into_owned());
        }
        Ok(key)
    }
    fn format_money(&mut self, _locale: String, minor: i64, currency: String) -> Result<String> {
        self.charge()?;
        // Formatting by the rules of a language comes together with the storefront at stage E2.
        let sign = if minor < 0 { "-" } else { "" };
        let abs = minor.unsigned_abs();
        Ok(format!("{sign}{}.{:02} {currency}", abs / 100, abs % 100))
    }
}

impl access::Host for State {
    fn actor(&mut self) -> Result<Option<String>> {
        self.charge()?;
        Ok(match &self.who.actor {
            Actor::Staff { id, .. } => Some(json!({ "kind": "staff", "id": id }).to_string()),
            Actor::Api { id, .. } => Some(json!({ "kind": "api", "id": id }).to_string()),
            _ => None,
        })
    }
    /// Only the module's own permissions: what else this person may do is none of its business.
    fn allows(&mut self, permission: String, store: Option<String>, vendor: Option<String>) -> Result<bool> {
        self.charge()?;
        let scope = match (store.as_deref().map(uuid), vendor.as_deref().map(uuid)) {
            (None, None) => Scope::All,
            (_, Some(Some(v))) => Scope::Vendor(v),
            (Some(Some(s)), None) => Scope::Store(s),
            _ => return Ok(false),
        };
        Ok(self.who.actor.may_key(&format!("module:{}:{permission}", self.id()), scope))
    }
}
