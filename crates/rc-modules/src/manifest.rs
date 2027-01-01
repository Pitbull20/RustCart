//! module.toml: what a module can do and what it may touch.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the contract this host speaks.
pub const API: &str = "0.2";

/// Interfaces a module may export.
pub const CAPABILITIES: &[&str] = &[
    "shipping-rates",
    "shipping-suggest",
    "shipping-labels",
    "shipping-tracking",
    "payment-checkout",
    "payment-operations",
    "payment-webhooks",
    "tax-provider",
    "price-adjuster",
    "checkout-guard",
    "event-handler",
    "scheduled-task",
    "data-feed",
    "rates-source",
    "http-handler",
    "storefront-block",
    "admin-source",
    "notification-channel",
    "human-check",
];

pub type Text = BTreeMap<String, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: semver::Version,
    /// Contract version the module was built for, e.g. `0.2`.
    pub api: String,
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub provides: BTreeMap<String, Provide>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub schedule: Vec<Schedule>,
    #[serde(default)]
    pub admin: Admin,
    /// Blocks for pages of the storefront.
    #[serde(default)]
    pub block: Vec<BlockInfo>,
    /// Ways to pay that the owner may offer.
    #[serde(default)]
    pub payment: Vec<PaymentInfo>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaymentInfo {
    pub code: String,
    pub title: Text,
}
/// Its settings are described in `blocks/<code>.schema.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockInfo {
    pub code: String,
    pub title: Text,
    #[serde(default)]
    pub about: Text,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provide {
    /// `skip`, `block` or `retry`. The owner may change it.
    pub on_error: Option<String>,
    pub timeout_ms: Option<u64>,
    /// For `event-handler`: kinds of events.
    #[serde(default)]
    pub events: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// Exact domains.
    #[serde(default)]
    pub net: Vec<String>,
    /// Where customers go to pay. Exact domains too.
    #[serde(default)]
    pub send_to: Vec<String>,
    #[serde(default)]
    pub kv: bool,
    /// An own schema in the database.
    #[serde(default)]
    pub db: bool,
    /// Publishing events and queueing own tasks.
    #[serde(default)]
    pub events: bool,
    pub catalog: Option<Access>,
    pub orders: Option<Access>,
    pub shipments: Option<Access>,
    /// An explanation for the owner; its presence asks for personal data.
    #[serde(rename = "customers.pii")]
    pub pii: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub task: String,
    pub cron: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Admin {
    #[serde(default)]
    pub page: Vec<AdminPage>,
}
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminPage {
    #[schema(value_type = std::collections::HashMap<String, String>)]
    pub title: Text,
    /// Only `table` for now.
    pub kind: String,
    /// Passed to `admin-source.fetch`.
    pub source: String,
    /// The owner gives it to roles as `module:<id>:<permission>`.
    pub permission: String,
}

fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn domain(d: &str) -> bool {
    // No addresses, ports, masks or single-label names: only complete domains.
    d.contains('.')
        && d.parse::<std::net::IpAddr>().is_err()
        && !d.split('.').next_back().unwrap_or_default().bytes().all(|c| c.is_ascii_digit())
        && d.split('.')
            .all(|l| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        let m: Manifest = toml::from_str(text).map_err(|e| e.to_string())?;
        m.check()?;
        Ok(m)
    }
    fn check(&self) -> Result<(), String> {
        // Schema names in PostgreSQL are limited to 63 bytes.
        match self.id.split_once('.') {
            Some((a, b)) if slug(a) && slug(b) && self.id.len() <= 50 => {}
            _ => {
                return Err(format!(
                    "id '{}': expected publisher.name of lowercase letters, digits and single dashes, up to 50 characters",
                    self.id
                ));
            }
        }
        if self.api != API {
            return Err(format!("the module is built for contract {}, this RustCart supports {API}", self.api));
        }
        if !self.name.contains_key("en") {
            return Err("name.en is required".into());
        }
        for (cap, p) in &self.provides {
            if !CAPABILITIES.contains(&cap.as_str()) {
                return Err(format!("provides: unknown capability '{cap}'"));
            }
            if p.on_error.as_deref().is_some_and(|e| !["skip", "block", "retry"].contains(&e)) {
                return Err(format!("provides.{cap}.on_error: skip, block or retry"));
            }
            if (cap == "event-handler") == p.events.is_empty() {
                return Err(format!("provides.{cap}.events: only event-handler has it, and there it cannot be empty"));
            }
        }
        if let Some(d) = self.permissions.net.iter().find(|d| !domain(d)) {
            return Err(format!("permissions.net: '{d}' is not a domain"));
        }
        if let Some(d) = self.permissions.send_to.iter().find(|d| !domain(d)) {
            return Err(format!("permissions.send_to: '{d}' is not a domain"));
        }
        for s in &self.schedule {
            if !slug(&s.task) {
                return Err(format!("schedule: '{}' is not a task name", s.task));
            }
            rc_app::worker::next_run(&s.cron, "UTC", rc_app::Time::now()).map_err(|e| format!("schedule.{}: {e}", s.task))?;
        }
        if !self.schedule.is_empty() && !self.provides.contains_key("scheduled-task") {
            return Err("schedule needs provides.scheduled-task".into());
        }
        for p in &self.admin.page {
            if p.kind != "table"
                || !p.permission.bytes().all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_')
                || p.permission.is_empty()
            {
                return Err(format!("admin.page.{}: kind must be table, permission lowercase letters and dots", p.source));
            }
        }
        if !self.admin.page.is_empty() && !self.provides.contains_key("admin-source") {
            return Err("admin.page needs provides.admin-source".into());
        }
        for (n, b) in self.block.iter().enumerate() {
            if !slug(&b.code) || b.code.len() > 50 || self.block[..n].iter().any(|other| other.code == b.code) {
                return Err(format!("block '{}': a code is lowercase letters, digits and single dashes, each its own", b.code));
            }
            if !b.title.contains_key("en") {
                return Err(format!("block.{}: title.en is required", b.code));
            }
        }
        // The other way round nothing is shown, and that is how modules of the time before blocks may look.
        if !self.block.is_empty() && !self.provides.contains_key("storefront-block") {
            return Err("[[block]] needs provides.storefront-block".into());
        }
        for (n, p) in self.payment.iter().enumerate() {
            if !slug(&p.code) || p.code.len() > 50 || self.payment[..n].iter().any(|other| other.code == p.code) {
                return Err(format!("payment '{}': a code is lowercase letters, digits and single dashes, each its own", p.code));
            }
            if !p.title.contains_key("en") {
                return Err(format!("payment.{}: title.en is required", p.code));
            }
        }
        if self.payment.is_empty() == self.provides.contains_key("payment-checkout") {
            return Err("[[payment]] and provides.payment-checkout need each other".into());
        }
        Ok(())
    }

    /// `acme.nova-post` → `mod_acme__nova_post`. Different ids give different names, because an id
    /// has one dot and no double dashes.
    pub fn schema_name(id: &str) -> String {
        format!("mod_{}", id.replace('.', "__").replace('-', "_"))
    }
}

impl Permissions {
    /// One key per permission, to compare what is asked with what has been allowed.
    pub fn keys(&self) -> Vec<String> {
        let access = |n: &str, a: Option<Access>| a.map(|a| format!("{n}:{}", if a == Access::Write { "write" } else { "read" }));
        let mut k: Vec<String> = self.net.iter().map(|d| format!("net:{d}")).collect();
        k.extend(self.send_to.iter().map(|d| format!("send_to:{d}")));
        k.extend(self.kv.then(|| "kv".into()));
        k.extend(self.db.then(|| "db".into()));
        k.extend(self.events.then(|| "events".into()));
        k.extend(
            [access("catalog", self.catalog), access("orders", self.orders), access("shipments", self.shipments)].into_iter().flatten(),
        );
        k.extend(self.pii.is_some().then(|| "customers.pii".into()));
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(extra: &str) -> Result<Manifest, String> {
        Manifest::parse(&format!("id = 'acme.x'\nversion = '1.0.0'\napi = '0.2'\nname = {{ en = 'X' }}\n{extra}"))
    }

    #[test]
    fn accepts_the_real_ones() {
        for m in [include_str!("../../../modules/nova-post/module.toml"), include_str!("../tests/hostile/module.toml")] {
            Manifest::parse(m).unwrap();
        }
    }
    #[test]
    fn explains_mistakes() {
        for (extra, why) in [
            ("[permissions]\nnet = ['*.example.com']", "not a domain"),
            ("[permissions]\nnet = ['10.0.0.1']", "not a domain"),
            ("[permissions]\nnet = ['localhost']", "not a domain"),
            ("[permissions]\nnet = ['example.com:8080']", "not a domain"),
            ("[permissions]\nroot = true", "unknown field"),
            ("[provides]\nmagic = {}", "unknown capability"),
            ("[[block]]\ncode = 'x'\ntitle = { en = 'X' }", "needs provides.storefront-block"),
            ("[provides]\nstorefront-block = {}\n[[block]]\ncode = 'x'\ntitle = { uk = 'X' }", "title.en"),
            ("[provides]\nstorefront-block = {}\n[[block]]\ncode = '../x'\ntitle = { en = 'X' }", "a code is"),
            ("[permissions]\nsend_to = ['https://pay.example.com']", "send_to"),
            ("[provides]\npayment-checkout = {}", "need each other"),
            ("[[payment]]\ncode = 'card'\ntitle = { en = 'X' }", "need each other"),
            ("[provides]\npayment-checkout = {}\n[[payment]]\ncode = 'card'\ntitle = { uk = 'X' }", "title.en"),
            ("[provides]\nevent-handler = {}", "cannot be empty"),
            ("[[schedule]]\ntask = 'a'\ncron = '* * * * *'", "needs provides.scheduled-task"),
            ("[provides]\nscheduled-task = {}\n[[schedule]]\ntask = 'a'\ncron = 'daily'", "schedule.a"),
        ] {
            let e = with(extra).unwrap_err();
            assert!(e.contains(why), "{extra}: {e}");
        }
        assert!(with("[provides]\nstorefront-block = {}").is_ok(), "older modules may say so and show nothing");
        for id in ["acme", "Acme.x", "acme.x.y", "acme.-x", "a--b.c", "acme.x_y", "acme.; drop"] {
            assert!(Manifest::parse(&format!("id = '{id}'\nversion = '1.0.0'\napi = '0.2'\nname = {{ en = 'X' }}")).is_err(), "{id}");
        }
        assert!(Manifest::parse("id = 'a.b'\nversion = '1.0.0'\napi = '9.0'\nname = { en = 'X' }").unwrap_err().contains("contract 9.0"));
    }
    #[test]
    fn schema_names_do_not_collide() {
        let ids = ["a-b.c", "a.b-c", "ab.c", "a.bc"];
        let names: std::collections::HashSet<_> = ids.iter().map(|i| Manifest::schema_name(i)).collect();
        assert_eq!(names.len(), ids.len());
    }
}
