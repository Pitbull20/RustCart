//! Discounts of the owner: automatic ones and those that a code switches on. What they do is counted by
//! `rc_domain::quote`; here they are written down, and found for a basket.

use crate::access::{Permission, Scope};
use crate::catalog::{Labels, announce, check_stores, diff, in_use, invalid, languages, no_repeats, read_labels, text};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_db::Time;
use rc_domain::quote::promotion::{Amounts, Conditions, Effect, Promotion as Rule, Selection};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use uuid::Uuid;

pub use rc_domain::quote::promotion;

const MAX_CODE: usize = 50;
/// Products, sections and brands that are named one by one.
const MAX_CHOSEN: usize = 500;

#[derive(Serialize, utoipa::ToSchema)]
pub struct PromotionRow {
    pub id: Uuid,
    pub name: String,
    /// `draft`, `active` or `archived`.
    pub status: String,
    pub requires_code: bool,
    /// One of the codes.
    pub code: Option<String>,
    pub codes: i64,
    #[schema(value_type = Effect)]
    pub effect: serde_json::Value,
    pub starts_at: Option<Time>,
    pub ends_at: Option<Time>,
    pub used: i32,
    pub limit_total: Option<i32>,
}
pub struct ListPromotions;
impl Query for ListPromotions {
    type Output = Vec<PromotionRow>;
    const PERMISSION: Permission = Permission::PromotionRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<PromotionRow>> {
        Ok(sqlx::query_as!(
            PromotionRow,
            "select p.id, p.name, p.status, p.requires_code, p.effect, p.starts_at as \"starts_at: Time\", p.ends_at as \"ends_at: Time\", p.used_total as used, p.limit_total,
                    (select code from promotion_code c where c.promotion_id = p.id order by c.main desc, c.id limit 1) as code,
                    (select count(*) from promotion_code c where c.promotion_id = p.id) as \"codes!\"
             from promotion p order by p.status = 'archived', p.id desc limit 1000"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct Promotion {
    pub id: Uuid,
    #[serde(flatten)]
    pub input: PromotionInput,
    /// How many codes there are besides `code`.
    pub more_codes: i64,
    pub used: i32,
    /// Pass it back when saving.
    pub version: i32,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PromotionInput {
    /// For the owner.
    pub name: String,
    /// What customers see next to the discount.
    #[schema(value_type = BTreeMap<String, String>)]
    pub label: Labels,
    /// `draft`, `active` or `archived`.
    pub status: String,
    /// It works only for those who have typed a code.
    pub requires_code: bool,
    /// The one that is written here by hand; many others may be made besides it. While the promotion works by itself,
    /// codes only wait, and `null` leaves this one as it is. An empty text takes it away, and another promotion can have it.
    pub code: Option<String>,
    pub conditions: Conditions,
    pub effect: Option<Effect>,
    /// Those with a higher one are counted first.
    pub priority: i32,
    /// Does not work together with others like this one: the customer gets the best of them.
    pub alone: bool,
    pub starts_at: Option<Time>,
    pub ends_at: Option<Time>,
    /// How many orders may use it.
    pub limit_total: Option<i32>,
    pub limit_per_customer: Option<i32>,
    /// None: in every store.
    pub stores: Vec<Uuid>,
}
/// The only group so far. Several of them would need a person to explain how they live together.
const ALONE: &str = "alone";

async fn load(db: &mut PgConnection, id: Uuid) -> Result<Promotion> {
    let p = sqlx::query!(
        "select name, label, status, requires_code, conditions, effect, priority, exclusive_group is not null as \"alone!\", starts_at as \"starts_at: Time\",
                ends_at as \"ends_at: Time\", limit_total, limit_per_customer, used_total, version,
                array(select store_id from promotion_store s where s.promotion_id = p.id order by 1) as \"stores!\",
                (select code from promotion_code c where c.promotion_id = p.id and c.main) as code,
                (select count(*) from promotion_code c where c.promotion_id = p.id and not c.main) as \"more_codes!\"
         from promotion p where id = $1",
        id
    )
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("promotion"))?;
    Ok(Promotion {
        id,
        input: PromotionInput {
            name: p.name,
            label: read_labels(p.label),
            status: p.status,
            requires_code: p.requires_code,
            code: p.code,
            conditions: serde_json::from_value(p.conditions)?,
            effect: serde_json::from_value(p.effect)?,
            priority: p.priority,
            alone: p.alone,
            starts_at: p.starts_at,
            ends_at: p.ends_at,
            limit_total: p.limit_total,
            limit_per_customer: p.limit_per_customer,
            stores: p.stores,
        },
        more_codes: p.more_codes,
        used: p.used_total,
        version: p.version,
    })
}
pub struct GetPromotion {
    pub id: Uuid,
}
impl Query for GetPromotion {
    type Output = Promotion;
    const PERMISSION: Permission = Permission::PromotionRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Promotion> {
        load(&mut *ctx.db.acquire().await?, self.id).await
    }
}

// ---------- Writing ----------

/// Creates one, or replaces everything in it if `id` is given.
pub struct SavePromotion {
    pub id: Option<Uuid>,
    pub version: Option<i32>,
    pub input: PromotionInput,
}
impl Command for SavePromotion {
    type Output = Uuid;
    const NAME: &'static str = "promotion.save";
    const PERMISSION: Permission = Permission::PromotionWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let i = &self.input;
        let old = match self.id {
            None => None,
            Some(id) => {
                sqlx::query!("select id from promotion where id = $1 for update", id).fetch_optional(&mut *ctx.db).await?;
                Some(load(&mut *ctx.db, id).await?)
            }
        };
        if let (Some(o), Some(v)) = (&old, self.version)
            && o.version != v
        {
            return Err(AppError::conflict("stale", "somebody else has changed this promotion"));
        }
        let name = text("name", &i.name, 200)?;
        let label = languages(&mut *ctx.db).await?.labels("label", &i.label, old.as_ref().map(|o| &o.input.label), 200)?;
        let status = if i.status.is_empty() { "draft" } else { &i.status };
        if !["draft", "active", "archived"].contains(&status) {
            return Err(invalid("bad_value", "status", "draft, active or archived"));
        }
        let effect = i.effect.as_ref().ok_or_else(|| invalid("required", "effect", "what does it give?"))?;
        let conditions = check(&mut *ctx.db, &i.conditions, effect).await?;
        if let (Some(from), Some(to)) = (i.starts_at, i.ends_at)
            && to <= from
        {
            return Err(invalid("bad_dates", "ends_at", "it must end after it begins"));
        }
        for (field, n) in [("limit_total", i.limit_total), ("limit_per_customer", i.limit_per_customer)] {
            if n.is_some_and(|n| n < 1) {
                return Err(invalid("bad_number", field, "one or more"));
            }
        }
        if i.limit_total.is_some_and(|n| old.as_ref().is_some_and(|o| n < o.used)) {
            return Err(invalid("already_used_more", "limit_total", "more orders have used it already"));
        }
        if !(-1000..=1000).contains(&i.priority) {
            return Err(invalid("bad_number", "priority", "from -1000 to 1000"));
        }
        check_stores(&mut *ctx.db, "stores", &i.stores).await?;
        no_repeats("stores", &i.stores)?;
        let id = self.id.unwrap_or_else(Uuid::now_v7);
        sqlx::query!(
            "insert into promotion (id, name, label, status, requires_code, conditions, effect, priority, exclusive_group, starts_at, ends_at, limit_total, limit_per_customer)
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             on conflict (id) do update set name = excluded.name, label = excluded.label, status = excluded.status, requires_code = excluded.requires_code,
                conditions = excluded.conditions, effect = excluded.effect, priority = excluded.priority, exclusive_group = excluded.exclusive_group,
                starts_at = excluded.starts_at, ends_at = excluded.ends_at, limit_total = excluded.limit_total, limit_per_customer = excluded.limit_per_customer",
            id,
            name,
            serde_json::to_value(&label)?,
            status,
            i.requires_code,
            serde_json::to_value(&conditions)?,
            serde_json::to_value(effect)?,
            i.priority,
            i.alone.then_some(ALONE),
            i.starts_at as _,
            i.ends_at as _,
            i.limit_total,
            i.limit_per_customer
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("delete from promotion_store where promotion_id = $1", id).execute(&mut *ctx.db).await?;
        sqlx::query!("insert into promotion_store (promotion_id, store_id) select $1, s from unnest($2::uuid[]) s", id, &i.stores)
            .execute(&mut *ctx.db)
            .await?;
        keep_code(ctx, id, old.as_ref(), i).await?;
        if i.requires_code && status == "active" {
            let there = sqlx::query_scalar!("select exists (select from promotion_code where promotion_id = $1) as \"e!\"", id);
            if !there.fetch_one(&mut *ctx.db).await? {
                return Err(invalid("required", "code", "nobody can use it without a code"));
            }
        }
        let now = load(&mut *ctx.db, id).await?;
        let before = old.as_ref().map_or(Ok(json!({})), |o| serde_json::to_value(&o.input))?;
        let changes = diff(&before, &serde_json::to_value(&now.input)?);
        if changes.is_empty() {
            ctx.nothing_changed()?;
            return Ok(id);
        }
        if old.is_some() {
            sqlx::query!("update promotion set version = version + 1 where id = $1", id).execute(&mut *ctx.db).await?;
        }
        announce(ctx, if old.is_none() { "promotion.create" } else { "promotion.update" }, ("promotion", id), changes).await?;
        Ok(id)
    }
}
/// Two codes are the same if they differ only in capitals.
pub(crate) fn lookup(code: &str) -> String {
    code.to_uppercase()
}
/// The main code is a field of the form. Others may be printed on paper already, and nothing here touches them.
async fn keep_code(ctx: &mut Ctx<'_>, id: Uuid, old: Option<&Promotion>, i: &PromotionInput) -> Result<()> {
    let (was, new) = (old.and_then(|o| o.input.code.as_deref()), i.code.as_deref().map(str::trim));
    if new.is_none() && !i.requires_code {
        return Ok(());
    }
    let new = new.filter(|c| !c.is_empty());
    if was == new {
        return Ok(());
    }
    let taken = |e: sqlx::Error| {
        if violated(&e) == Some("promotion_code_value") {
            invalid("promo_code_taken", "code", "another promotion has this code")
        } else {
            e.into()
        }
    };
    match (was, new) {
        (_, None) => {
            sqlx::query!("delete from promotion_code where promotion_id = $1 and main", id).execute(&mut *ctx.db).await?;
        }
        (Some(_), Some(new)) => {
            let new = good_code("code", new)?;
            sqlx::query!("update promotion_code set code = $2, lookup = $3 where promotion_id = $1 and main", id, new, lookup(&new))
                .execute(&mut *ctx.db)
                .await
                .map_err(taken)?;
        }
        (None, Some(new)) => {
            let new = good_code("code", new)?;
            sqlx::query!(
                "insert into promotion_code (id, promotion_id, code, lookup, main) values ($1, $2, $3, $4, true)",
                Uuid::now_v7(),
                id,
                new,
                lookup(&new)
            )
            .execute(&mut *ctx.db)
            .await
            .map_err(taken)?;
        }
    }
    Ok(())
}
/// People dictate codes over the phone and write them on paper.
fn good_code(field: &str, code: &str) -> Result<String> {
    let code = text(field, code, MAX_CODE)?;
    if code.chars().any(|c| !(c.is_alphanumeric() || "-_%+.".contains(c))) {
        return Err(invalid("bad_promo_code", field, "letters, digits and - _ % + ."));
    }
    Ok(code)
}

/// Gives the conditions back without what means nothing.
async fn check(db: &mut PgConnection, c: &Conditions, effect: &Effect) -> Result<Conditions> {
    let currencies: Vec<String> =
        sqlx::query_scalar!("select distinct currency as \"c!: String\" from store_currency").fetch_all(&mut *db).await?;
    let amounts = |field: &str, all: &Amounts| {
        for (currency, a) in all {
            let at = format!("{field}.{currency}");
            if !currencies.contains(currency) {
                return Err(invalid("bad_currency", at, "no store sells in this currency"));
            }
            if *a <= Decimal::ZERO || a.normalize().scale() > 4 || *a > Decimal::from(10_000_000_000_i64) {
                return Err(invalid("bad_number", at, "more than zero"));
            }
        }
        Ok(())
    };
    match effect {
        Effect::Percent { percent } if *percent <= Decimal::ZERO || *percent > Decimal::ONE_HUNDRED || percent.normalize().scale() > 4 => {
            return Err(invalid("bad_percent", "effect.percent", "from 0 to 100"));
        }
        Effect::Amount { amounts: a } | Effect::Each { amounts: a } => {
            if a.is_empty() {
                return Err(invalid("required", "effect.amounts", "an amount at least in one currency"));
            }
            amounts("effect.amounts", a)?;
        }
        Effect::FreeDelivery { methods } => {
            let known = sqlx::query_scalar!("select id from shipping_method where id = any($1)", methods).fetch_all(&mut *db).await?;
            if methods.iter().any(|m| !known.contains(m)) {
                return Err(invalid("unknown_thing", "effect.methods", "there is no such way of delivery any more"));
            }
        }
        Effect::Free { take, free } if !(2..=100).contains(take) || *free < 1 || free >= take => {
            return Err(invalid("bad_number", "effect.take", "three for the price of two: take 3, free 1"));
        }
        _ => {}
    }
    amounts("conditions.min_total", &c.min_total)?;
    if c.min_qty.is_some_and(|q| q <= Decimal::ZERO || q.normalize().scale() > 3) {
        return Err(invalid("bad_number", "conditions.min_qty", "more than zero"));
    }
    for (field, s) in [("conditions.goods", &c.goods), ("conditions.except", &c.except)] {
        check_selection(&mut *db, field, s).await?;
    }
    Ok(c.clone())
}
async fn check_selection(db: &mut PgConnection, field: &str, s: &Selection) -> Result<()> {
    if s.products.len() + s.categories.len() + s.brands.len() > MAX_CHOSEN {
        return Err(invalid("too_many", field, format!("up to {MAX_CHOSEN} things, choose a category instead")));
    }
    let known = sqlx::query!(
        "select array(select id from product where id = any($1)) as \"products!\", array(select id from category where id = any($2)) as \"categories!\",
                array(select id from brand where id = any($3)) as \"brands!\"",
        &s.products,
        &s.categories,
        &s.brands
    )
    .fetch_one(db)
    .await?;
    for (name, asked, known) in
        [("products", &s.products, known.products), ("categories", &s.categories, known.categories), ("brands", &s.brands, known.brands)]
    {
        if let Some(n) = asked.iter().position(|id| !known.contains(id)) {
            return Err(invalid("unknown_thing", format!("{field}.{name}.{n}"), "it is not in the shop any more"));
        }
    }
    Ok(())
}

pub struct DeletePromotion {
    pub id: Uuid,
}
impl Command for DeletePromotion {
    type Output = ();
    const NAME: &'static str = "promotion.delete";
    const PERMISSION: Permission = Permission::PromotionWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let gone = sqlx::query!("delete from promotion where id = $1 and used_total = 0 returning name", self.id)
            .fetch_optional(&mut *ctx.db)
            .await
            .map_err(in_use("promotion_in_use", "some orders have it, archive it instead"))?;
        let Some(gone) = gone else {
            load(&mut *ctx.db, self.id).await?;
            return Err(AppError::conflict("promotion_in_use", "some orders have it, archive it instead"));
        };
        announce(ctx, Self::NAME, ("promotion", self.id), diff(&json!({ "name": gone.name }), &json!({}))).await
    }
}

// ---------- Many codes ----------

/// Each works once: for a letter to everybody, or for cards in parcels.
pub struct MakeCodes {
    pub promotion: Uuid,
    pub count: u32,
    pub prefix: String,
}
impl Command for MakeCodes {
    type Output = Vec<String>;
    const NAME: &'static str = "promotion.make_codes";
    const PERMISSION: Permission = Permission::PromotionWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Vec<String>> {
        /// Without those that look alike on paper.
        const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
        if !(1..=10_000).contains(&self.count) {
            return Err(invalid("bad_number", "count", "up to 10000 at once"));
        }
        let prefix = if self.prefix.trim().is_empty() { String::new() } else { good_code("prefix", &self.prefix)? };
        if prefix.chars().count() > 20 {
            return Err(invalid("too_long", "prefix", "up to 20 characters"));
        }
        load(&mut *ctx.db, self.promotion).await?;
        let mut made = Vec::new();
        // 31⁸ of them: somebody who tries one after another needs years, and a repetition is a rare accident.
        for _ in 0..5 {
            let missing = self.count as usize - made.len();
            let one = || (0..8).map(|_| char::from(LETTERS[rand::random_range(0..LETTERS.len())])).collect::<String>();
            let codes: Vec<String> = (0..missing).map(|_| format!("{prefix}{}", one())).collect();
            let ids: Vec<Uuid> = codes.iter().map(|_| Uuid::now_v7()).collect();
            let lookups: Vec<String> = codes.iter().map(|c| lookup(c)).collect();
            made.extend(
                sqlx::query_scalar!(
                    "insert into promotion_code (id, promotion_id, code, lookup, limit_total)
                     select i, $1, c, l, 1 from unnest($2::uuid[], $3::text[], $4::text[]) x(i, c, l)
                     on conflict do nothing returning code",
                    self.promotion,
                    &ids,
                    &codes,
                    &lookups
                )
                .fetch_all(&mut *ctx.db)
                .await?,
            );
            if made.len() == self.count as usize {
                break;
            }
        }
        let changes = [("codes".to_string(), json!({ "from": null, "to": made.len() }))].into_iter().collect();
        announce(ctx, Self::NAME, ("promotion", self.promotion), changes).await?;
        Ok(made)
    }
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct CodeRow {
    pub code: String,
    pub used: i32,
    pub limit_total: Option<i32>,
}
/// All of them, to be saved into a file.
pub struct ListCodes {
    pub promotion: Uuid,
}
impl Query for ListCodes {
    type Output = Vec<CodeRow>;
    const PERMISSION: Permission = Permission::PromotionRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<CodeRow>> {
        let all = sqlx::query_as!(
            CodeRow,
            "select code, used_total as used, limit_total from promotion_code where promotion_id = $1 order by main desc, id limit 100000",
            self.promotion
        );
        Ok(all.fetch_all(ctx.db).await?)
    }
}

// ---------- For a basket ----------

/// Why a code does not work, besides what the basket itself can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeTrouble {
    /// There is no such code, or it is not for this store. Which of them is nobody's business.
    Unknown,
    NotYet,
    Over,
    UsedUp,
}
#[derive(Default)]
pub(crate) struct Found {
    /// What may work.
    pub rules: Vec<Rule>,
    /// Names for customers.
    pub labels: BTreeMap<Uuid, Labels>,
    pub troubles: Vec<(String, CodeTrouble)>,
}
/// How a customer is known to the counter. The address itself is not written there.
pub(crate) fn customer_key(email: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(email.trim().to_lowercase()))
}
/// Automatic ones, and those of the codes that have been typed. `customer` is a key of whoever buys, once it is known.
pub(crate) async fn find(db: &mut PgConnection, store: Uuid, codes: &[String], customer: Option<&str>, now: Time) -> Result<Found> {
    let wanted: Vec<String> = codes.iter().map(|c| lookup(c)).collect();
    let rows = sqlx::query!(
        "select p.id, p.label, p.conditions, p.effect, p.priority, p.exclusive_group, c.code as \"code?\",
                coalesce(p.starts_at > $3, false) as \"early!\", coalesce(p.ends_at <= $3, false) as \"over!\",
                coalesce(p.used_total >= p.limit_total, false) or (p.requires_code and coalesce(c.used_total >= c.limit_total, false))
                    or coalesce((select u.used from promotion_usage u where u.promotion_id = p.id and u.customer_key = $4) >= p.limit_per_customer, false) as \"used_up!\"
         from promotion p left join promotion_code c on c.promotion_id = p.id and c.lookup = any($2)
         where p.status = 'active' and (c.id is not null or not p.requires_code)
           and (not exists (select from promotion_store s where s.promotion_id = p.id)
                or exists (select from promotion_store s where s.promotion_id = p.id and s.store_id = $1))
         order by p.id, c.id",
        store,
        &wanted,
        now as _,
        customer
    )
    .fetch_all(db)
    .await?;
    let mut out = Found::default();
    let typed = |code: &str| codes.iter().find(|c| lookup(c) == lookup(code)).cloned();
    let mut known: Vec<String> = Vec::new();
    for r in rows {
        let code = r.code.as_deref().and_then(typed);
        known.extend(code.clone());
        let trouble = match () {
            () if r.early => Some(CodeTrouble::NotYet),
            () if r.over => Some(CodeTrouble::Over),
            () if r.used_up => Some(CodeTrouble::UsedUp),
            () => None,
        };
        if let Some(t) = trouble {
            out.troubles.extend(code.map(|c| (c, t)));
            continue;
        }
        // Two codes of one promotion are still one discount.
        if out.labels.contains_key(&r.id) {
            continue;
        }
        // Written by a newer version, or broken by hand: the basket is more important.
        let (Ok(conditions), Ok(effect)) = (serde_json::from_value(r.conditions), serde_json::from_value(r.effect)) else {
            tracing::warn!(promotion = %r.id, "a promotion cannot be read and does not work");
            continue;
        };
        out.labels.insert(r.id, read_labels(r.label));
        out.rules.push(Rule { id: r.id, code, priority: r.priority, exclusive_group: r.exclusive_group, conditions, effect });
    }
    out.troubles.extend(codes.iter().filter(|c| !known.contains(c)).map(|c| (c.clone(), CodeTrouble::Unknown)));
    Ok(out)
}
