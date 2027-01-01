//! Stores. One installation has one owner and any number of stores.

use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Event, Query, ReadCtx};
use jiff::tz::TimeZone;
use rc_kernel::Locale;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct StoreView {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    /// `draft`, `live`, `maintenance` or `closed`.
    pub status: String,
    pub default_locale: String,
    pub default_currency: String,
    pub timezone: String,
    /// The first one is primary.
    pub domains: Vec<String>,
    /// Languages of the store, the default one goes first.
    pub locales: Vec<String>,
    /// Currencies of the store, the default one goes first.
    pub currencies: Vec<String>,
    /// Where the store sells from. Its taxes are in the prices that strangers see.
    pub country: Option<String>,
    pub show_prices_with_tax: bool,
    /// `line`: the tax is rounded in every line of an order, `document`: once for all of it.
    pub tax_rounding: String,
}

/// Only stores the reader has access to.
pub struct ListStores;
impl Query for ListStores {
    type Output = Vec<StoreView>;
    const PERMISSION: Permission = Permission::StoreRead;
    fn scope(&self) -> Scope {
        Scope::Filtered
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<StoreView>> {
        let visible = ctx.who.actor.visible_stores(Self::PERMISSION);
        Ok(sqlx::query_as!(
            StoreView,
            "select id, code, name, status, default_locale as \"default_locale: String\", default_currency as \"default_currency: String\", timezone,
                    array(select host from store_domain d where d.store_id = s.id order by is_primary desc, host) as \"domains!\",
                    array(select locale from store_locale l where l.store_id = s.id order by locale <> s.default_locale, position, locale) as \"locales!: Vec<String>\",
                    array(select currency from store_currency c where c.store_id = s.id order by currency <> s.default_currency, currency) as \"currencies!: Vec<String>\",
                    country as \"country: String\", show_prices_with_tax, tax_rounding
             from store s where $1::uuid[] is null or id = any($1) order by code",
            visible.as_deref()
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

fn check_text(field: &'static str, v: &str, max: usize) -> Result<String> {
    let v = v.trim();
    if v.is_empty() || v.chars().count() > max {
        Err(AppError::invalid("bad_value", field, format!("1 to {max} characters")))
    } else {
        Ok(v.into())
    }
}

pub struct CreateStore {
    pub code: String,
    pub name: String,
    pub locale: String,
    pub currency: String,
    pub timezone: String,
    pub country: Option<String>,
}
impl Command for CreateStore {
    type Output = Uuid;
    const NAME: &'static str = "store.create";
    const PERMISSION: Permission = Permission::StoreWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let id = Uuid::now_v7();
        let code = self.code.trim();
        if code.is_empty() || code.len() > 40 || !code.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err(AppError::invalid("bad_store_code", "code", "lowercase letters, digits and dashes, up to 40"));
        }
        let name = check_text("name", &self.name, 200)?;
        let locale: Locale = self.locale.parse().map_err(|_| AppError::invalid("bad_locale", "locale", "for example uk or pt-BR"))?;
        TimeZone::get(&self.timezone).map_err(|_| AppError::invalid("bad_timezone", "timezone", "for example Europe/Kyiv"))?;
        let known = sqlx::query!("update currency set enabled = true where code = $1", &self.currency as _).execute(&mut *ctx.db).await?;
        if known.rows_affected() == 0 {
            return Err(AppError::invalid("bad_currency", "currency", "for example UAH"));
        }
        if let Some(c) = &self.country {
            crate::tax::check_country(&mut *ctx.db, c).await?;
        }
        sqlx::query(
            "insert into store (id, code, name, default_locale, default_currency, timezone, country) values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(code)
        .bind(&name)
        .bind(locale.as_str())
        .bind(&self.currency)
        .bind(&self.timezone)
        .bind(&self.country)
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| match violated(&e) {
            Some("store_code_key") => AppError::invalid("code_taken", "code", "a store with this code exists"),
            _ => e.into(),
        })?;
        sqlx::query("insert into store_locale (store_id, locale) values ($1, $2)")
            .bind(id)
            .bind(locale.as_str())
            .execute(&mut *ctx.db)
            .await?;
        sqlx::query("insert into store_currency (store_id, currency) values ($1, $2)")
            .bind(id)
            .bind(&self.currency)
            .execute(&mut *ctx.db)
            .await?;
        crate::catalog::price::ensure_list(&mut *ctx.db, &self.currency).await?;
        // Every shop has a house vendor, a marketplace just has more of them.
        sqlx::query!(
            "insert into vendor (id, code, name, is_house, status) values ($1, 'house', $2, true, 'active') on conflict do nothing",
            Uuid::now_v7(),
            name
        )
        .execute(&mut *ctx.db)
        .await?;
        // Brands are in every store, so they need addresses in this one.
        ctx.enqueue(crate::queue::NewJob::new(crate::catalog::ready::MEND, json!({})).unique("all")).await?;
        ctx.audit(Self::NAME, Some(("store", id.to_string())), Some(json!({ "code": code, "name": name }))).await?;
        ctx.emit(Event { kind: "store.created".into(), entity: ("store", id), store: Some(id), payload: json!({ "code": code }) }).await?;
        Ok(id)
    }
}

/// `None` leaves the field as it is.
#[derive(Default)]
pub struct UpdateStore {
    pub id: Uuid,
    pub name: Option<String>,
    pub status: Option<String>,
    pub timezone: Option<String>,
    /// Replaces the whole list; the first one becomes primary.
    pub domains: Option<Vec<String>>,
    /// Replaces the whole list; the default one cannot be removed.
    pub locales: Option<Vec<String>>,
    /// Replaces the whole list; the default one cannot be removed.
    pub currencies: Option<Vec<String>>,
    /// `Some(None)` forgets it, and prices are shown as they are written.
    pub country: Option<Option<String>>,
    pub show_prices_with_tax: Option<bool>,
    pub tax_rounding: Option<String>,
}
impl Command for UpdateStore {
    type Output = ();
    const NAME: &'static str = "store.update";
    const PERMISSION: Permission = Permission::StoreWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.id)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = sqlx::query!("select name, status, timezone, default_locale as \"locale: String\", default_currency as \"currency: String\", country as \"country: String\", show_prices_with_tax, tax_rounding from store where id = $1 for update", self.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("store"))?;
        let mut diff = serde_json::Map::new();
        if let Some(n) = &self.name {
            let n = check_text("name", n, 200)?;
            sqlx::query!("update store set name = $2 where id = $1", self.id, n).execute(&mut *ctx.db).await?;
            diff.insert("name".into(), json!({ "from": old.name, "to": n }));
        }
        if let Some(s) = &self.status {
            if !["draft", "live", "maintenance", "closed"].contains(&s.as_str()) {
                return Err(AppError::invalid("bad_value", "status", "draft, live, maintenance or closed"));
            }
            sqlx::query!("update store set status = $2 where id = $1", self.id, s).execute(&mut *ctx.db).await?;
            diff.insert("status".into(), json!({ "from": old.status, "to": s }));
        }
        if let Some(t) = &self.timezone {
            TimeZone::get(t).map_err(|_| AppError::invalid("bad_timezone", "timezone", "for example Europe/Kyiv"))?;
            sqlx::query!("update store set timezone = $2 where id = $1", self.id, t).execute(&mut *ctx.db).await?;
            diff.insert("timezone".into(), json!({ "from": old.timezone, "to": t }));
        }
        if let Some(c) = &self.country {
            if let Some(c) = c {
                crate::tax::check_country(&mut *ctx.db, c).await?;
            }
            sqlx::query!("update store set country = $2 where id = $1", self.id, c.as_deref() as _).execute(&mut *ctx.db).await?;
            diff.insert("country".into(), json!({ "from": old.country, "to": c }));
        }
        if let Some(yes) = self.show_prices_with_tax {
            sqlx::query!("update store set show_prices_with_tax = $2 where id = $1", self.id, yes).execute(&mut *ctx.db).await?;
            diff.insert("show_prices_with_tax".into(), json!({ "from": old.show_prices_with_tax, "to": yes }));
        }
        if let Some(by) = &self.tax_rounding {
            if !["line", "document"].contains(&by.as_str()) {
                return Err(AppError::invalid("bad_value", "tax_rounding", "line or document"));
            }
            sqlx::query!("update store set tax_rounding = $2 where id = $1", self.id, by).execute(&mut *ctx.db).await?;
            diff.insert("tax_rounding".into(), json!({ "from": old.tax_rounding, "to": by }));
        }
        if let Some(domains) = &self.domains {
            sqlx::query!("delete from store_domain where store_id = $1", self.id).execute(&mut *ctx.db).await?;
            for (i, d) in domains.iter().enumerate() {
                let host = d.trim().to_lowercase();
                let ok = !host.is_empty()
                    && host.len() <= 253
                    && host.split('.').all(|l| {
                        !l.is_empty()
                            && l.len() <= 63
                            && !l.starts_with('-')
                            && !l.ends_with('-')
                            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    });
                if !ok {
                    return Err(AppError::invalid("bad_domain", "domains", format!("{d} is not a domain name")));
                }
                sqlx::query!("insert into store_domain (host, store_id, is_primary) values ($1, $2, $3)", host, self.id, i == 0)
                    .execute(&mut *ctx.db)
                    .await
                    .map_err(|e| match violated(&e) {
                        Some("store_domain_pkey") => AppError::invalid("domain_taken", "domains", format!("{host} is already used")),
                        _ => e.into(),
                    })?;
            }
            diff.insert("domains".into(), json!(domains));
        }
        if let Some(all) = &self.locales {
            set_locales(ctx, self.id, &old.locale, all).await?;
            diff.insert("locales".into(), json!(all));
        }
        if let Some(all) = &self.currencies {
            set_currencies(ctx, self.id, &old.currency, all).await?;
            diff.insert("currencies".into(), json!(all));
        }
        if diff.is_empty() {
            return Ok(());
        }
        let fields: Vec<_> = diff.keys().cloned().collect();
        ctx.audit(Self::NAME, Some(("store", self.id.to_string())), Some(diff.into())).await?;
        ctx.emit(Event {
            kind: "store.updated".into(),
            entity: ("store", self.id),
            store: Some(self.id),
            payload: json!({ "fields": fields }),
        })
        .await
    }
}

/// Translations into a removed language stay where they are: it may come back.
async fn set_locales(ctx: &mut Ctx<'_>, id: Uuid, default: &str, all: &[String]) -> Result<()> {
    if !all.iter().any(|l| l == default) {
        return Err(AppError::invalid("default_is_needed", "locales", format!("{default} is the default language of the store")));
    }
    crate::catalog::no_repeats("locales", &all.iter().map(String::as_str).collect::<Vec<_>>())?;
    if let Some(bad) = all.iter().find(|l| l.parse::<Locale>().is_err()) {
        return Err(AppError::invalid("bad_locale", "locales", format!("{bad}: for example uk or pt-BR")));
    }
    let prefixes: Vec<String> = all.iter().filter(|l| *l != default).map(|l| l.to_lowercase()).collect();
    let busy = sqlx::query_scalar!(
        "select c.path from url_canonical c join page_store s on s.entity_id = c.entity_id and s.store_id = c.store_id
         where c.store_id = $1 and split_part(c.path, '/', 1) = any($2) limit 1",
        id,
        &prefixes
    )
    .fetch_optional(&mut *ctx.db)
    .await?;
    if let Some(path) = busy {
        return Err(AppError::invalid("prefix_taken", "locales", format!("/{path} is a page now: change its address first")));
    }
    // Nobody uses the rest any more, and the language would hide them anyway.
    for table in ["url_canonical", "url_path"] {
        let old = format!("delete from {table} where store_id = $1 and split_part(path, '/', 1) = any($2)");
        sqlx::query(sqlx::AssertSqlSafe(old)).bind(id).bind(&prefixes).execute(&mut *ctx.db).await?;
    }
    sqlx::query!("delete from store_locale where store_id = $1 and locale::text <> all($2)", id, all).execute(&mut *ctx.db).await?;
    // The default language lives at the root, others under a prefix: /en/…
    sqlx::query!(
        "insert into store_locale (store_id, locale, url_prefix, position)
         select $1, l, case when l = $3::text then '' else lower(l) end, n from unnest($2::text[]) with ordinality x(l, n)
         on conflict (store_id, locale) do update set position = excluded.position",
        id,
        all,
        default
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(())
}
async fn set_currencies(ctx: &mut Ctx<'_>, id: Uuid, default: &str, all: &[String]) -> Result<()> {
    if !all.iter().any(|c| c == default) {
        return Err(AppError::invalid("default_is_needed", "currencies", format!("{default} is the default currency of the store")));
    }
    crate::catalog::no_repeats("currencies", &all.iter().map(String::as_str).collect::<Vec<_>>())?;
    let known = sqlx::query!("update currency set enabled = true where code::text = any($1)", all).execute(&mut *ctx.db).await?;
    if known.rows_affected() != all.len() as u64 {
        return Err(AppError::invalid("bad_currency", "currencies", "for example UAH"));
    }
    sqlx::query!("delete from store_currency where store_id = $1 and currency::text <> all($2)", id, all).execute(&mut *ctx.db).await?;
    for c in all {
        sqlx::query!("insert into store_currency (store_id, currency) values ($1, $2) on conflict do nothing", id, c as _)
            .execute(&mut *ctx.db)
            .await?;
        crate::catalog::price::ensure_list(&mut *ctx.db, c).await?;
    }
    Ok(())
}
