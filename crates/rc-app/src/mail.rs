//! Which mail server letters go through, and in whose name. A store may have a server of its own.

use crate::access::{Permission, Scope};
use crate::catalog::{invalid, optional_text};
use crate::error::Result;
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use crate::secrets::{put_secret, read_own_secret};
use crate::settings::{self, Layers, Place, layers};
use rc_infra::mail::good_address;
use rc_infra::{MailServer, Security};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const NAMESPACE: &str = "core.mail";
/// These belong together: a password of one server is never sent to another.
const OF_SERVER: [&str; 4] = ["host", "port", "security", "user"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MailInput {
    /// Empty: no letters are sent. For a store: through the common server.
    pub host: String,
    pub port: Option<u16>,
    /// `tls`, `starttls` or `none`.
    pub security: String,
    pub user: String,
    /// The address that letters come from. Mail servers usually want it to be the one of the account.
    pub from: String,
    /// Where new orders are told about. Several addresses are separated by commas.
    pub notify: String,
}
#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct MailView {
    /// What is written here.
    pub own: MailInput,
    /// For a store: what is common for all of them and works where it has nothing of its own.
    pub common: Option<MailInput>,
    /// There is a password. It is never shown.
    pub has_password: bool,
    /// Letters can be sent.
    pub ready: bool,
    pub version: i64,
}
fn read(all: &Map<String, Value>) -> MailInput {
    let text = |k: &str| all.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    MailInput {
        host: text("host"),
        port: all.get("port").and_then(Value::as_u64).and_then(|p| p.try_into().ok()),
        security: text("security"),
        user: text("user"),
        from: text("from"),
        notify: text("notify"),
    }
}
fn place(store: Option<Uuid>) -> Place {
    Place { store, vendor: None }
}

/// Everything that is needed to send a letter.
#[derive(Clone, Debug)]
pub struct Mail {
    pub server: MailServer,
    pub from: String,
    pub notify: Vec<String>,
}
/// For a store, or what is common for all of them. `None` if the owner has not written it yet.
pub async fn load(app: &App, store: Option<Uuid>) -> Result<Option<Mail>> {
    let Layers { inherited, own } = layers(&app.db, NAMESPACE, place(store)).await?;
    let (common, mine) = (read(&inherited), read(&own));
    let (server, of) = if mine.host.is_empty() { (&common, None) } else { (&mine, store) };
    let from = if mine.from.is_empty() { &common.from } else { &mine.from };
    if server.host.is_empty() || from.is_empty() {
        return Ok(None);
    }
    let password = read_own_secret(&app.db, &app.keys, NAMESPACE, place(of), "password").await?;
    let security = security(&server.security);
    let notify = if mine.notify.is_empty() { &common.notify } else { &mine.notify };
    Ok(Some(Mail {
        server: MailServer {
            host: server.host.clone(),
            port: server.port.unwrap_or(usual_port(security)),
            security,
            login: (!server.user.is_empty()).then(|| (server.user.clone(), password.unwrap_or_default())),
        },
        from: from.clone(),
        notify: addresses(notify),
    }))
}
fn security(text: &str) -> Security {
    match text {
        "starttls" => Security::Starttls,
        "none" => Security::None,
        _ => Security::Tls,
    }
}
fn usual_port(s: Security) -> u16 {
    match s {
        Security::Tls => 465,
        Security::Starttls => 587,
        Security::None => 25,
    }
}
fn addresses(text: &str) -> Vec<String> {
    text.split([',', ';']).map(str::trim).filter(|a| !a.is_empty()).map(str::to_string).collect()
}

pub struct GetMail {
    pub store: Option<Uuid>,
}
impl Query for GetMail {
    type Output = MailView;
    const PERMISSION: Permission = Permission::SettingRead;
    fn scope(&self) -> Scope {
        place(self.store).scope()
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<MailView> {
        let Layers { inherited, own } = layers(ctx.db, NAMESPACE, place(self.store)).await?;
        let has_password = sqlx::query_scalar!(
            "select exists (select from secret where namespace = $1 and key = 'password' and store_id is not distinct from $2 and vendor_id is null) as \"e!\"",
            NAMESPACE,
            self.store
        )
        .fetch_one(ctx.db)
        .await?;
        let (common, mine) = (read(&inherited), read(&own));
        let set = |f: fn(&MailInput) -> &String| !f(&mine).is_empty() || !f(&common).is_empty();
        Ok(MailView {
            ready: set(|m| &m.host) && set(|m| &m.from),
            common: self.store.map(|_| common),
            own: mine,
            has_password,
            version: settings::version(&own),
        })
    }
}

/// Whoever can change the server reads all letters, so it takes a strong right and the password.
pub struct SaveMail {
    pub store: Option<Uuid>,
    pub input: MailInput,
    /// `None` leaves the one that is there.
    pub password: Option<String>,
    pub version: Option<i64>,
}
impl Command for SaveMail {
    type Output = ();
    const NAME: &'static str = "mail.update";
    const PERMISSION: Permission = Permission::SecretWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        place(self.store).scope()
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let (i, at) = (&self.input, place(self.store));
        let host = optional_text("host", &i.host, 253)?;
        if !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]_".contains(c)) {
            return Err(invalid("bad_value", "host", "for example smtp.example.com"));
        }
        if i.port == Some(0) {
            return Err(invalid("bad_number", "port", "from 1 to 65535"));
        }
        if !["", "tls", "starttls", "none"].contains(&i.security.as_str()) {
            return Err(invalid("bad_value", "security", "tls, starttls or none"));
        }
        let (user, from) = (optional_text("user", &i.user, 320)?, optional_text("from", &i.from, 320)?);
        let notify = addresses(&optional_text("notify", &i.notify, 1000)?);
        if !from.is_empty() && !good_address(&from) {
            return Err(invalid("bad_email", "from", "not an e-mail address"));
        }
        if notify.iter().any(|a| !good_address(a)) {
            return Err(invalid("bad_email", "notify", "not an e-mail address"));
        }
        if !host.is_empty() && from.is_empty() && self.store.is_none() {
            return Err(invalid("required", "from", "whom are letters from?"));
        }
        let old = layers(&mut *ctx.db, NAMESPACE, at).await?.own;
        let or_null = |text: &str| if text.is_empty() { Value::Null } else { json!(text) };
        let server = !host.is_empty();
        let new: Map<String, Value> = [
            ("host", or_null(&host)),
            ("port", i.port.filter(|_| server).map_or(Value::Null, |p| json!(p))),
            ("security", if server { or_null(&i.security) } else { Value::Null }),
            ("user", if server { or_null(&user) } else { Value::Null }),
            ("from", or_null(&from)),
            ("notify", or_null(&notify.join(", "))),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let moved = OF_SERVER.iter().any(|k| old.get(*k).unwrap_or(&Value::Null) != &new[*k]);
        let there = read_own_secret(&mut *ctx.db, ctx.keys, NAMESPACE, at, "password").await?.is_some();
        // Otherwise whoever gets into the admin panel would have the password sent to a server of their own.
        if moved && there && server && !user.is_empty() && self.password.is_none() {
            return Err(invalid("password_again", "password", "the server has changed, so type the password again"));
        }
        settings::save(ctx, Self::NAME, NAMESPACE, at, &new, self.version).await?;
        let password = match &self.password {
            Some(p) if p.len() > 1000 => return Err(invalid("too_long", "password", "up to 1000 characters")),
            // As it has been typed: a space may be a part of it.
            Some(p) if !p.is_empty() => Some(p),
            _ => None,
        };
        let forget = there && (!server || user.is_empty() || self.password.as_deref() == Some(""));
        if password.is_some() || forget {
            put_secret(&mut *ctx.db, ctx.keys, NAMESPACE, at, "password", password.map(String::as_str)).await?;
            let what = json!({ "key": "password", "set": password.is_some() });
            ctx.audit(Self::NAME, Some(("secret", NAMESPACE.into())), Some(what)).await?;
        }
        Ok(())
    }
}
