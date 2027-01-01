//! How a store sells: where it delivers and for how much, how it is paid, what else costs money, what it asks.
//!
//! All of it is one document that is saved as a whole: a charge mentions ways to pay, a way to pay mentions ways of
//! delivery, and half of such a change would sell for a wrong price.

use crate::access::{Permission, Scope};
use crate::catalog::{Labels, announce, diff, invalid, languages, no_repeats, read_labels};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_domain::quote::ChargeKind;
use rc_domain::quote::promotion::Amounts;
use rc_domain::quote::terms::{Area, Basis, Extra, Tariff, When, good_postcode};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

pub use rc_domain::quote::terms;

/// Of each kind. Nobody can choose from more.
const MOST: usize = 50;
/// How long goods wait for somebody who has gone to pay by card.
const HOLD_MINUTES: i32 = 60;
const MOST_AREAS: usize = 100;
const MOST_STEPS: usize = 50;
const MOST_POSTCODES: usize = 500;

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct Selling {
    #[serde(flatten)]
    pub input: SellingInput,
    /// Pass it back when saving.
    pub version: i32,
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SellingInput {
    /// `needed`, `optional` or `no`.
    pub ask_phone: String,
    /// A page with the conditions. Nobody can buy without agreeing to it.
    pub terms_page: Option<Uuid>,
    /// Goes before the number of an order: `UA-1001`.
    pub order_prefix: String,
    /// What is paid in countries that have no rates of their own: `home` for the tax of the store, `none` for nothing.
    pub tax_abroad: String,
    /// What stays the same where the tax is another one: `price` that the customer pays or `net` that is left without it.
    pub price_abroad: String,
    pub shippings: Vec<ShippingMethod>,
    pub payments: Vec<PaymentMethod>,
    pub extras: Vec<ExtraCharge>,
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ShippingMethod {
    /// A new one comes with a new id.
    pub id: Uuid,
    pub kind: ShippingKind,
    #[schema(value_type = BTreeMap<String, String>)]
    pub label: Labels,
    /// How long it takes. For a pickup: where to come and when.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub note: Labels,
    pub tax_class: Uuid,
    pub tariff: Tariff,
    #[serde(default)]
    pub when: When,
    pub enabled: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShippingKind {
    /// To the door.
    Address,
    /// To a post office: the customer writes which one.
    Branch,
    /// The customer comes.
    Pickup,
}
impl ShippingKind {
    pub fn key(self) -> &'static str {
        match self {
            ShippingKind::Address => "address",
            ShippingKind::Branch => "branch",
            ShippingKind::Pickup => "pickup",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentMethod {
    pub id: Uuid,
    pub kind: PaymentKind,
    #[schema(value_type = BTreeMap<String, String>)]
    pub label: Labels,
    /// Next to it in the checkout.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub note: Labels,
    /// What to do after the order: the bank account. Customers see it on the page of the order and in the letter.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, String>)]
    pub instructions: Labels,
    #[serde(default)]
    pub when: When,
    /// An order that has not been paid by then is cancelled, and its goods can be sold to others.
    #[serde(default)]
    pub hold_days: Option<i32>,
    /// Who takes the money: a module, or `core.trial` that only pretends. Only of the kind `module`.
    #[serde(default)]
    pub provider: Option<String>,
    /// One of the methods that the provider has.
    #[serde(default)]
    pub method: String,
    /// The same as `hold_days` for those who pay at once: how long the goods wait for them, in minutes.
    #[serde(default)]
    pub hold_minutes: Option<i32>,
    pub enabled: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaymentKind {
    /// When the goods come.
    Cod,
    /// To a bank account, before they are sent.
    Invoice,
    /// At once, on a page of somebody who takes cards.
    Module,
}
impl PaymentKind {
    pub fn key(self) -> &'static str {
        match self {
            PaymentKind::Cod => "cod",
            PaymentKind::Invoice => "invoice",
            PaymentKind::Module => "module",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtraCharge {
    pub id: Uuid,
    #[schema(value_type = BTreeMap<String, String>)]
    pub label: Labels,
    pub tax_class: Uuid,
    pub rule: Extra,
    pub enabled: bool,
}

/// `only_open`: without what is switched off, for customers.
pub(crate) async fn load(db: &mut PgConnection, store: Uuid, only_open: bool) -> Result<Selling> {
    let r = sqlx::query!(
        "select ask_phone, terms_page, order_prefix, tax_abroad, price_abroad, selling_version,
                (select coalesce(jsonb_agg(jsonb_build_object('id', id, 'kind', kind, 'label', label, 'note', note, 'tax_class', tax_class_id, 'tariff', tariff,
                            'when', conditions, 'enabled', enabled) order by position, id), '[]')
                 from shipping_method m where m.store_id = s.id and (m.enabled or not $2)) as \"shippings!\",
                (select coalesce(jsonb_agg(jsonb_build_object('id', id, 'kind', kind, 'label', label, 'note', note, 'instructions', instructions,
                            'when', conditions, 'hold_days', hold_days, 'provider', provider, 'method', method,
                            'hold_minutes', hold_minutes, 'enabled', enabled) order by position, id), '[]')
                 from payment_method m where m.store_id = s.id and (m.enabled or not $2)) as \"payments!\",
                (select coalesce(jsonb_agg(jsonb_build_object('id', id, 'label', label, 'tax_class', tax_class_id, 'rule', rule, 'enabled', enabled) order by position, id), '[]')
                 from charge_rule m where m.store_id = s.id and (m.enabled or not $2)) as \"extras!\"
         from store s where id = $1",
        store,
        only_open
    )
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("store"))?;
    Ok(Selling {
        version: r.selling_version,
        input: SellingInput {
            ask_phone: r.ask_phone,
            terms_page: r.terms_page,
            order_prefix: r.order_prefix,
            tax_abroad: r.tax_abroad,
            price_abroad: r.price_abroad,
            shippings: readable(r.shippings)?,
            payments: readable(r.payments)?,
            extras: readable(r.extras)?,
        },
    })
}
/// What a newer version has written is left out: the rest of the store goes on selling.
fn readable<T: for<'a> Deserialize<'a>>(all: serde_json::Value) -> Result<Vec<T>> {
    let all: Vec<serde_json::Value> = serde_json::from_value(all)?;
    let one = |v: serde_json::Value| serde_json::from_value(v).inspect_err(|e| tracing::warn!(error = %e, "a way to sell cannot be read"));
    Ok(all.into_iter().filter_map(|v| one(v).ok()).collect())
}

pub struct GetSelling {
    pub store: Uuid,
}
impl Query for GetSelling {
    type Output = Selling;
    const PERMISSION: Permission = Permission::StoreRead;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Selling> {
        load(&mut *ctx.db.acquire().await?, self.store, false).await
    }
}

/// Whatever is not in it any more is deleted. Orders keep the names of what they were made with.
pub struct SaveSelling {
    pub store: Uuid,
    pub version: Option<i32>,
    pub input: SellingInput,
}
impl Command for SaveSelling {
    type Output = ();
    const NAME: &'static str = "selling.update";
    const PERMISSION: Permission = Permission::CheckoutWrite;
    fn scope(&self) -> Scope {
        Scope::Store(self.store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let (store, i) = (self.store, &self.input);
        sqlx::query!("select id from store where id = $1 for no key update", store).fetch_optional(&mut *ctx.db).await?;
        let old = load(&mut *ctx.db, store, false).await?;
        if self.version.is_some_and(|v| v != old.version) {
            return Err(AppError::conflict("stale", "somebody else has changed how this store sells"));
        }
        let new = Checker::new(&mut *ctx.db, store).await?.check(i, &old.input)?;
        if let Some(page) = new.terms_page {
            let there = sqlx::query_scalar!("select exists (select from content_entry where id = $1) as \"e!\"", page);
            if !there.fetch_one(&mut *ctx.db).await? {
                return Err(invalid("unknown_page", "terms_page", "there is no such page"));
            }
        }
        let changes = diff(&serde_json::to_value(&old.input)?, &serde_json::to_value(&new)?);
        if changes.is_empty() {
            return ctx.nothing_changed();
        }
        sqlx::query!(
            "update store set ask_phone = $2, terms_page = $3, order_prefix = $4, tax_abroad = $5, price_abroad = $6, selling_version = selling_version + 1 where id = $1",
            store,
            new.ask_phone,
            new.terms_page,
            new.order_prefix,
            new.tax_abroad,
            new.price_abroad
        )
        .execute(&mut *ctx.db)
        .await?;
        write(ctx, store, &new).await?;
        announce(ctx, Self::NAME, ("store", store), changes).await
    }
}
async fn write(ctx: &mut Ctx<'_>, store: Uuid, new: &SellingInput) -> Result<()> {
    // An id of another store changes nothing there, and then there are fewer rows than asked for.
    let foreign = |n: u64| if n == 1 { Ok(()) } else { Err(AppError::conflict("taken", "this id belongs to something else")) };
    let class = |field: String| {
        move |e: sqlx::Error| match violated(&e) {
            Some(c) if c.ends_with("tax_class_id_fkey") => invalid("unknown_tax_class", field, "there is no such tax class"),
            _ => e.into(),
        }
    };
    let ids: Vec<Uuid> = new.shippings.iter().map(|m| m.id).collect();
    sqlx::query!("delete from shipping_method where store_id = $1 and id <> all($2)", store, &ids).execute(&mut *ctx.db).await?;
    for (n, m) in new.shippings.iter().enumerate() {
        let done = sqlx::query!(
            "insert into shipping_method (id, store_id, vendor_id, kind, label, note, tax_class_id, tariff, conditions, enabled, position)
             values ($1, $2, (select id from vendor where is_house), $3, $4, $5, $6, $7, $8, $9, $10)
             on conflict (id) do update set kind = excluded.kind, label = excluded.label, note = excluded.note, tax_class_id = excluded.tax_class_id,
                tariff = excluded.tariff, conditions = excluded.conditions, enabled = excluded.enabled, position = excluded.position
             where shipping_method.store_id = $2",
            m.id,
            store,
            m.kind.key(),
            serde_json::to_value(&m.label)?,
            serde_json::to_value(&m.note)?,
            m.tax_class,
            serde_json::to_value(&m.tariff)?,
            serde_json::to_value(&m.when)?,
            m.enabled,
            n as i32
        );
        foreign(done.execute(&mut *ctx.db).await.map_err(class(format!("shippings.{n}.tax_class")))?.rows_affected())?;
    }
    let ids: Vec<Uuid> = new.payments.iter().map(|m| m.id).collect();
    sqlx::query!("delete from payment_method where store_id = $1 and id <> all($2)", store, &ids).execute(&mut *ctx.db).await?;
    for (n, m) in new.payments.iter().enumerate() {
        let done = sqlx::query!(
            "insert into payment_method (id, store_id, kind, label, note, instructions, conditions, hold_days, enabled, position, provider, method, hold_minutes)
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             on conflict (id) do update set kind = excluded.kind, label = excluded.label, note = excluded.note, instructions = excluded.instructions,
                conditions = excluded.conditions, hold_days = excluded.hold_days, enabled = excluded.enabled, position = excluded.position,
                provider = excluded.provider, method = excluded.method, hold_minutes = excluded.hold_minutes
             where payment_method.store_id = $2",
            m.id,
            store,
            m.kind.key(),
            serde_json::to_value(&m.label)?,
            serde_json::to_value(&m.note)?,
            serde_json::to_value(&m.instructions)?,
            serde_json::to_value(&m.when)?,
            m.hold_days,
            m.enabled,
            n as i32,
            m.provider,
            m.method,
            m.hold_minutes
        );
        foreign(done.execute(&mut *ctx.db).await?.rows_affected())?;
    }
    let ids: Vec<Uuid> = new.extras.iter().map(|m| m.id).collect();
    sqlx::query!("delete from charge_rule where store_id = $1 and id <> all($2)", store, &ids).execute(&mut *ctx.db).await?;
    for (n, m) in new.extras.iter().enumerate() {
        let done = sqlx::query!(
            "insert into charge_rule (id, store_id, label, rule, tax_class_id, enabled, position) values ($1, $2, $3, $4, $5, $6, $7)
             on conflict (id) do update set label = excluded.label, rule = excluded.rule, tax_class_id = excluded.tax_class_id, enabled = excluded.enabled,
                position = excluded.position
             where charge_rule.store_id = $2",
            m.id,
            store,
            serde_json::to_value(&m.label)?,
            serde_json::to_value(&m.rule)?,
            m.tax_class,
            m.enabled,
            n as i32
        );
        foreign(done.execute(&mut *ctx.db).await.map_err(class(format!("extras.{n}.tax_class")))?.rows_affected())?;
    }
    Ok(())
}

/// Knows what may be written in this store.
struct Checker {
    languages: crate::catalog::Languages,
    currencies: BTreeMap<String, i16>,
    countries: Vec<String>,
}
impl Checker {
    async fn new(db: &mut PgConnection, store: Uuid) -> Result<Self> {
        let currencies = sqlx::query!(
            "select c.code as \"code!: String\", c.exponent from store_currency s join currency c on c.code = s.currency where s.store_id = $1",
            store
        );
        Ok(Checker {
            currencies: currencies.fetch_all(&mut *db).await?.into_iter().map(|c| (c.code, c.exponent)).collect(),
            countries: sqlx::query_scalar!("select code as \"c!: String\" from country").fetch_all(&mut *db).await?,
            languages: languages(&mut *db).await?,
        })
    }
    fn check(&self, i: &SellingInput, old: &SellingInput) -> Result<SellingInput> {
        let one_of = |field: &'static str, v: &str, all: &[&str]| {
            if all.contains(&v) { Ok(()) } else { Err(invalid("bad_value", field, all.join(", "))) }
        };
        one_of("ask_phone", &i.ask_phone, &["needed", "optional", "no"])?;
        one_of("tax_abroad", &i.tax_abroad, &["home", "none"])?;
        one_of("price_abroad", &i.price_abroad, &["price", "net"])?;
        let prefix = i.order_prefix.trim();
        if prefix.chars().count() > 10 || !prefix.chars().all(|c| c.is_alphanumeric() || "-_/".contains(c)) {
            return Err(invalid("bad_value", "order_prefix", "up to 10 letters, digits and - _ /"));
        }
        for (field, n) in [("shippings", i.shippings.len()), ("payments", i.payments.len()), ("extras", i.extras.len())] {
            if n > MOST {
                return Err(invalid("too_many", field, format!("up to {MOST}")));
            }
        }
        let (ships, pays): (Vec<Uuid>, Vec<Uuid>) = (i.shippings.iter().map(|m| m.id).collect(), i.payments.iter().map(|m| m.id).collect());
        no_repeats("shippings", &ships)?;
        no_repeats("payments", &pays)?;
        no_repeats("extras", &i.extras.iter().map(|m| m.id).collect::<Vec<_>>())?;
        let known = Known { shippings: &ships, payments: &pays };
        Ok(SellingInput {
            order_prefix: prefix.into(),
            shippings: i.shippings.iter().enumerate().map(|(n, m)| self.shipping(n, m, old, known)).collect::<Result<_>>()?,
            payments: i.payments.iter().enumerate().map(|(n, m)| self.payment(n, m, old, known)).collect::<Result<_>>()?,
            extras: i.extras.iter().enumerate().map(|(n, m)| self.extra(n, m, old, known)).collect::<Result<_>>()?,
            ..i.clone()
        })
    }
    fn shipping(&self, n: usize, m: &ShippingMethod, old: &SellingInput, known: Known) -> Result<ShippingMethod> {
        let at = |field: &str| format!("shippings.{n}.{field}");
        let was = old.shippings.iter().find(|o| o.id == m.id);
        if !m.when.shippings.is_empty() || !m.when.payments.is_empty() {
            return Err(invalid("bad_value", at("when"), "a way of delivery is chosen before the way to pay"));
        }
        let pickup = m.kind == ShippingKind::Pickup;
        let mut tariff = self.tariff(&at("tariff"), &m.tariff, pickup)?;
        if pickup {
            // The customer comes from anywhere.
            tariff.areas.iter_mut().for_each(|a| (a.countries, a.postcodes, a.closed) = (vec![], vec![], false));
        }
        Ok(ShippingMethod {
            label: self.languages.labels(&at("label"), &m.label, was.map(|o| &o.label), 100)?,
            note: self.optional(&at("note"), &m.note, was.map(|o| &o.note), 1000)?,
            tariff,
            when: self.when(&at("when"), &m.when, known)?,
            ..m.clone()
        })
    }
    fn payment(&self, n: usize, m: &PaymentMethod, old: &SellingInput, known: Known) -> Result<PaymentMethod> {
        let at = |field: &str| format!("payments.{n}.{field}");
        let was = old.payments.iter().find(|o| o.id == m.id);
        if !m.when.payments.is_empty() {
            return Err(invalid("bad_value", at("when"), "only ways of delivery"));
        }
        if m.hold_days.is_some_and(|d| !(1..=365).contains(&d)) {
            return Err(invalid("bad_number", at("hold_days"), "from 1 to 365"));
        }
        let by_module = m.kind == PaymentKind::Module;
        if m.hold_minutes.is_some_and(|d| !(30..=1440).contains(&d)) {
            return Err(invalid("bad_number", at("hold_minutes"), "from 30 to 1440"));
        }
        // Whether there is such a module is another question: it may be updated or switched off for a while.
        let named = |s: &str| !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if by_module && !(m.provider.as_deref().is_some_and(named) && named(&m.method)) {
            return Err(invalid("required", at("provider"), "who takes the money?"));
        }
        Ok(PaymentMethod {
            label: self.languages.labels(&at("label"), &m.label, was.map(|o| &o.label), 100)?,
            note: self.optional(&at("note"), &m.note, was.map(|o| &o.note), 1000)?,
            instructions: self.optional(&at("instructions"), &m.instructions, was.map(|o| &o.instructions), 2000)?,
            when: self.when(&at("when"), &m.when, known)?,
            // Nobody is late with money that is given to the courier.
            hold_days: m.hold_days.filter(|_| m.kind == PaymentKind::Invoice),
            hold_minutes: by_module.then(|| m.hold_minutes.unwrap_or(HOLD_MINUTES)),
            provider: m.provider.clone().filter(|_| by_module),
            method: if by_module { m.method.clone() } else { String::new() },
            ..m.clone()
        })
    }
    fn extra(&self, n: usize, m: &ExtraCharge, old: &SellingInput, known: Known) -> Result<ExtraCharge> {
        let at = |field: &str| format!("extras.{n}.{field}");
        let was = old.extras.iter().find(|o| o.id == m.id);
        if m.rule.kind == ChargeKind::Shipping {
            return Err(invalid("bad_value", at("rule.kind"), "delivery has tariffs of its own"));
        }
        if m.rule.percent.is_sign_negative() || m.rule.percent > Decimal::ONE_HUNDRED || m.rule.percent.normalize().scale() > 4 {
            return Err(invalid("bad_percent", at("rule.percent"), "from 0 to 100"));
        }
        self.amounts(&at("rule.amounts"), &m.rule.amounts, true)?;
        if m.rule.amounts.is_empty() && m.rule.percent.is_zero() {
            return Err(invalid("required", at("rule.amounts"), "how much?"));
        }
        Ok(ExtraCharge {
            label: self.languages.labels(&at("label"), &m.label, was.map(|o| &o.label), 100)?,
            rule: Extra { when: self.when(&at("rule.when"), &m.rule.when, known)?, ..m.rule.clone() },
            ..m.clone()
        })
    }

    /// The same as `Languages::labels`, but nothing at all is fine too.
    fn optional(&self, field: &str, given: &Labels, old: Option<&Labels>, max: usize) -> Result<Labels> {
        if given.values().all(|v| v.trim().is_empty()) { Ok(Labels::new()) } else { self.languages.labels(field, given, old, max) }
    }
    fn amounts(&self, field: &str, all: &Amounts, zero: bool) -> Result<()> {
        for (currency, a) in all {
            let at = format!("{field}.{currency}");
            let Some(exponent) = self.currencies.get(currency) else {
                return Err(invalid("bad_currency", at, "the store does not sell in this currency"));
            };
            let small = a.is_sign_negative() && !a.is_zero() || (!zero && a.is_zero());
            if small || a.normalize().scale() > *exponent as u32 || *a > Decimal::from(1_000_000_000_i64) {
                return Err(invalid("bad_number", at, "an amount of money"));
            }
        }
        Ok(())
    }
    fn known_countries(&self, field: &str, all: &[String]) -> Result<()> {
        no_repeats(field, &all.iter().map(String::as_str).collect::<Vec<_>>())?;
        match all.iter().find(|c| !self.countries.contains(c)) {
            Some(c) => Err(invalid("bad_country", field, format!("{c}: two letters, for example UA"))),
            None => Ok(()),
        }
    }
    fn when(&self, field: &str, w: &When, known: Known) -> Result<When> {
        self.amounts(&format!("{field}.from"), &w.from, false)?;
        self.amounts(&format!("{field}.below"), &w.below, false)?;
        if w.below.iter().any(|(c, below)| w.from.get(c).is_some_and(|from| from >= below)) {
            return Err(invalid("bad_range", format!("{field}.below"), "it has to be more than the lower limit"));
        }
        self.known_countries(&format!("{field}.countries"), &w.countries)?;
        // What has just been deleted is not waited for.
        let still = |ids: &[Uuid], all: &[Uuid]| ids.iter().copied().filter(|id| all.contains(id)).collect::<Vec<_>>();
        let (shippings, payments) = (still(&w.shippings, known.shippings), still(&w.payments, known.payments));
        for (name, was, now) in [("shippings", &w.shippings, &shippings), ("payments", &w.payments, &payments)] {
            if now.is_empty() && !was.is_empty() {
                return Err(invalid("nothing_left", format!("{field}.{name}"), "everything that it was for has been deleted"));
            }
        }
        Ok(When { shippings, payments, ..w.clone() })
    }
    fn tariff(&self, field: &str, t: &Tariff, pickup: bool) -> Result<Tariff> {
        self.amounts(&format!("{field}.free_from"), &t.free_from, false)?;
        if t.max_weight.is_some_and(|w| w <= Decimal::ZERO || w.normalize().scale() > 3 || w > Decimal::from(1_000_000)) {
            return Err(invalid("bad_number", format!("{field}.max_weight"), "kilograms"));
        }
        if t.areas.is_empty() || t.areas.len() > MOST_AREAS || (pickup && t.areas.len() > 1) {
            return Err(invalid("required", format!("{field}.areas"), "where does it go, and for how much?"));
        }
        let areas =
            t.areas.iter().enumerate().map(|(n, a)| self.area(&format!("{field}.areas.{n}"), a, t.by)).collect::<Result<Vec<_>>>()?;
        // Of two that are equally exact only the first would ever work, and the owner would look for a mistake in vain.
        let whole = |a: &Area| a.postcodes.is_empty();
        for (n, a) in areas.iter().enumerate().filter(|(_, a)| whole(a)) {
            let same = |b: &Area| (a.countries.is_empty() && b.countries.is_empty()) || a.countries.iter().any(|c| b.countries.contains(c));
            if areas[..n].iter().filter(|b| whole(b)).any(same) {
                return Err(invalid("repeated", format!("{field}.areas.{n}.countries"), "another area has it already"));
            }
        }
        if areas.iter().all(|a| a.closed) {
            return Err(invalid("required", format!("{field}.areas"), "it does not go anywhere"));
        }
        Ok(Tariff { areas, ..t.clone() })
    }
    fn area(&self, field: &str, a: &Area, by: Basis) -> Result<Area> {
        self.known_countries(&format!("{field}.countries"), &a.countries)?;
        let codes = || format!("{field}.postcodes");
        if a.postcodes.len() > MOST_POSTCODES {
            return Err(invalid("too_many", codes(), format!("up to {MOST_POSTCODES}, join some of them: 79*")));
        }
        if let Some(bad) = a.postcodes.iter().find(|p| p.len() > 40 || !good_postcode(p)) {
            return Err(invalid("bad_postcode", codes(), format!("{bad}: 79000, 79* or 01001..04999")));
        }
        if !a.postcodes.is_empty() && a.countries.is_empty() {
            return Err(invalid("required", format!("{field}.countries"), "postcodes of which country?"));
        }
        if a.closed {
            return Ok(Area { steps: vec![], ..a.clone() });
        }
        let steps = || format!("{field}.steps");
        if a.steps.first().is_none_or(|s| !s.from.is_zero()) || a.steps.len() > MOST_STEPS || (by == Basis::Flat && a.steps.len() > 1) {
            return Err(invalid("bad_steps", steps(), "the first one begins with zero"));
        }
        if !a.steps.is_sorted_by(|a, b| a.from < b.from) || a.steps.iter().any(|s| s.from.normalize().scale() > 3) {
            return Err(invalid("bad_steps", steps(), "each next one begins with more"));
        }
        for (n, s) in a.steps.iter().enumerate() {
            self.amounts(&format!("{field}.steps.{n}.amounts"), &s.amounts, true)?;
            self.amounts(&format!("{field}.steps.{n}.per_unit"), &s.per_unit, true)?;
            if s.amounts.is_empty() {
                return Err(invalid("required", format!("{field}.steps.{n}.amounts"), "how much? Zero if it is free"));
            }
        }
        Ok(a.clone())
    }
}
/// What a condition may mention.
#[derive(Clone, Copy)]
struct Known<'a> {
    shippings: &'a [Uuid],
    payments: &'a [Uuid],
}

/// Names of ways of delivery, for promotions that are for some of them.
#[derive(Serialize, utoipa::ToSchema)]
pub struct ShippingName {
    pub id: Uuid,
    pub store: Uuid,
    #[schema(value_type = BTreeMap<String, String>)]
    pub label: Labels,
}
pub struct ListShippingNames;
impl Query for ListShippingNames {
    type Output = Vec<ShippingName>;
    const PERMISSION: Permission = Permission::PromotionRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ShippingName>> {
        let all = sqlx::query!("select id, store_id, label from shipping_method order by store_id, position, id").fetch_all(ctx.db).await?;
        Ok(all.into_iter().map(|m| ShippingName { id: m.id, store: m.store_id, label: read_labels(m.label) }).collect())
    }
}

impl SellingInput {
    /// As it is in a store where nobody has written anything yet.
    pub fn empty() -> Self {
        SellingInput {
            ask_phone: "needed".into(),
            terms_page: None,
            order_prefix: String::new(),
            tax_abroad: "home".into(),
            price_abroad: "price".into(),
            shippings: vec![],
            payments: vec![],
            extras: vec![],
        }
    }
}
