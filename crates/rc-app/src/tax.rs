//! Tax rates by country. The shop does not know the laws: the owner writes the rates and answers for them.

use crate::access::{Permission, Scope};
use crate::catalog::{BaseCurrency, TaxClass, diff, in_use, invalid, no_repeats, number, text};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgExecutor};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct TaxRate {
    pub id: Uuid,
    /// As it is written in a receipt: `VAT 20%`.
    pub name: String,
    pub country: String,
    pub percent: String,
    /// What it is taken from.
    pub classes: Vec<Uuid>,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct Taxes {
    pub rates: Vec<TaxRate>,
    /// The standard one goes first. Every product belongs to one of them.
    pub classes: Vec<TaxClass>,
    /// How prices of the catalogue are written, for each currency.
    pub prices: Vec<BaseCurrency>,
}

pub struct GetTaxes;
impl Query for GetTaxes {
    type Output = Taxes;
    const PERMISSION: Permission = Permission::SettingRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Taxes> {
        let mut db = ctx.db.acquire().await?;
        Ok(Taxes {
            rates: sqlx::query_as!(
                TaxRate,
                "select r.id, r.name, trim_scale(r.percent)::text as \"percent!\", (select min(country) from zone_rule z where z.zone_id = r.zone_id) as \"country!\",
                        array(select tax_class_id from tax_rule t where t.tax_rate_id = r.id order by 1) as \"classes!\"
                 from tax_rate r order by 4, r.percent desc, r.name"
            )
            .fetch_all(&mut *db)
            .await?,
            classes: crate::catalog::tax_classes(&mut db).await?,
            prices: crate::catalog::base_currencies(&mut db).await?,
        })
    }
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TaxRateInput {
    pub name: String,
    pub country: String,
    pub percent: String,
    pub classes: Vec<Uuid>,
}
/// `None` creates a new one.
pub struct SaveTaxRate {
    pub id: Option<Uuid>,
    pub input: TaxRateInput,
}
impl Command for SaveTaxRate {
    type Output = Uuid;
    const NAME: &'static str = "tax_rate.save";
    const PERMISSION: Permission = Permission::TaxWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let TaxRateInput { name, country, percent, classes } = &self.input;
        let name = text("name", name, 100)?;
        let amount = number("percent", percent, 6, 999)?;
        no_repeats("classes", classes)?;
        let zone = zone_of(&mut *ctx.db, country).await?;
        let id = self.id.unwrap_or_else(Uuid::now_v7);
        let before = rate(&mut *ctx.db, id).await?;
        let known = if self.id.is_some() {
            sqlx::query!("update tax_rate set name = $2, percent = $3, zone_id = $4 where id = $1", id, name, amount as Decimal, zone)
                .execute(&mut *ctx.db)
                .await?
                .rows_affected()
        } else {
            sqlx::query!("insert into tax_rate (id, name, percent, zone_id) values ($1, $2, $3, $4)", id, name, amount as Decimal, zone)
                .execute(&mut *ctx.db)
                .await?
                .rows_affected()
        };
        if known == 0 {
            return Err(AppError::NotFound("tax rate"));
        }
        sqlx::query!("delete from tax_rule where tax_rate_id = $1", id).execute(&mut *ctx.db).await?;
        sqlx::query!("insert into tax_rule (tax_rate_id, tax_class_id) select $1, c from unnest($2::uuid[]) c", id, classes)
            .execute(&mut *ctx.db)
            .await
            .map_err(|e| if violated(&e).is_some() { invalid("bad_value", "classes", "no such tax class") } else { e.into() })?;
        let after = rate(&mut *ctx.db, id).await?;
        record(ctx, Self::NAME, ("tax_rate", id.to_string()), &before, &after).await?;
        Ok(id)
    }
}
/// For the audit log. Empty if there is no such rate.
async fn rate(db: &mut PgConnection, id: Uuid) -> Result<Value> {
    let found = sqlx::query_scalar!(
        "select jsonb_build_object('name', r.name, 'percent', trim_scale(r.percent)::text, 'country', (select min(country) from zone_rule z where z.zone_id = r.zone_id),
                'classes', (select coalesce(jsonb_agg(c.name order by c.name), '[]') from tax_rule t join tax_class c on c.id = t.tax_class_id where t.tax_rate_id = r.id))
         from tax_rate r where r.id = $1",
        id
    );
    Ok(found.fetch_optional(db).await?.flatten().unwrap_or_else(|| json!({})))
}
/// Saving a form without changes is not news.
async fn record(ctx: &mut Ctx<'_>, action: &str, target: (&str, String), before: &Value, after: &Value) -> Result<()> {
    let changes = diff(before, after);
    if changes.is_empty() { ctx.nothing_changed() } else { ctx.audit(action, Some(target), Some(changes.into())).await }
}
/// The zone that is exactly this country. Regions and postcodes will have zones of their own.
async fn zone_of(db: &mut PgConnection, country: &str) -> Result<Uuid> {
    let there = sqlx::query_scalar!(
        "select r.zone_id from zone_rule r where r.country = $1 and r.region_id is null and r.postcode_from is null and not r.is_exclusion
           and not exists (select from zone_rule x where x.zone_id = r.zone_id and x.id <> r.id) order by r.zone_id limit 1",
        country as _
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some(id) = there {
        return Ok(id);
    }
    check_country(&mut *db, country).await?;
    let id = Uuid::now_v7();
    sqlx::query!("insert into zone (id, name) values ($1, $2)", id, country).execute(&mut *db).await?;
    sqlx::query!("insert into zone_rule (id, zone_id, country) values ($1, $2, $3)", Uuid::now_v7(), id, country as _).execute(db).await?;
    Ok(id)
}
pub(crate) async fn check_country(db: impl PgExecutor<'_>, code: &str) -> Result<()> {
    let known = sqlx::query_scalar!("select exists (select from country where code::text = $1) as \"e!\"", code).fetch_one(db).await?;
    if known { Ok(()) } else { Err(invalid("bad_country", "country", "two letters, for example UA")) }
}

pub struct DeleteTaxRate {
    pub id: Uuid,
}
impl Command for DeleteTaxRate {
    type Output = ();
    const NAME: &'static str = "tax_rate.delete";
    const PERMISSION: Permission = Permission::TaxWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let before = rate(&mut *ctx.db, self.id).await?;
        if sqlx::query!("delete from tax_rate where id = $1", self.id).execute(&mut *ctx.db).await?.rows_affected() == 0 {
            return Err(AppError::NotFound("tax rate"));
        }
        record(ctx, Self::NAME, ("tax_rate", self.id.to_string()), &before, &json!({})).await
    }
}

/// `None` creates a new one.
pub struct SaveTaxClass {
    pub id: Option<Uuid>,
    pub name: String,
}
impl Command for SaveTaxClass {
    type Output = Uuid;
    const NAME: &'static str = "tax_class.save";
    const PERMISSION: Permission = Permission::TaxWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let name = text("name", &self.name, 100)?;
        let id = self.id.unwrap_or_else(Uuid::now_v7);
        let old = sqlx::query_scalar!("select name from tax_class where id = $1 for update", id).fetch_optional(&mut *ctx.db).await?;
        let done = if self.id.is_some() {
            sqlx::query!("update tax_class set name = $2 where id = $1", id, name).execute(&mut *ctx.db).await?
        } else {
            // The code is for programs, and people never see it.
            sqlx::query!("insert into tax_class (id, code, name) values ($1, $1::uuid::text, $2)", id, name).execute(&mut *ctx.db).await?
        };
        if done.rows_affected() == 0 {
            return Err(AppError::NotFound("tax class"));
        }
        record(ctx, Self::NAME, ("tax_class", id.to_string()), &json!({ "name": old }), &json!({ "name": name })).await?;
        Ok(id)
    }
}
pub struct DeleteTaxClass {
    pub id: Uuid,
}
impl Command for DeleteTaxClass {
    type Output = ();
    const NAME: &'static str = "tax_class.delete";
    const PERMISSION: Permission = Permission::TaxWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let gone = sqlx::query!("delete from tax_class where id = $1 and code <> 'standard' returning name", self.id)
            .fetch_optional(&mut *ctx.db)
            .await
            .map_err(in_use("tax_class_in_use", "some products belong to this class"))?
            .ok_or_else(|| AppError::conflict("standard_tax_class", "new products get the standard class, so it stays"))?;
        record(ctx, Self::NAME, ("tax_class", self.id.to_string()), &json!({ "name": gone.name }), &json!({ "name": null })).await
    }
}

/// How prices in this currency are written in the catalogue. Amounts themselves do not change.
pub struct SetPricesIncludeTax {
    pub currency: String,
    pub include: bool,
}
impl Command for SetPricesIncludeTax {
    type Output = ();
    const NAME: &'static str = "price_list.tax";
    const PERMISSION: Permission = Permission::TaxWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = sqlx::query_scalar!(
            "select prices_include_tax from price_list where kind = 'base' and currency = $1 for update",
            &self.currency as _
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or_else(|| invalid("bad_currency", "currency", "no store sells in this currency"))?;
        sqlx::query!(
            "update price_list set prices_include_tax = $2 where kind = 'base' and currency = $1",
            &self.currency as _,
            self.include
        )
        .execute(&mut *ctx.db)
        .await?;
        let of = |yes: bool| json!({ "prices_include_tax": yes });
        record(ctx, Self::NAME, ("price_list", self.currency.clone()), &of(old), &of(self.include)).await
    }
}

/// The sum of rates for each class in this country, for people whose address is not known.
pub(crate) async fn percents(db: impl PgExecutor<'_>, country: Option<&str>) -> Result<HashMap<Uuid, Decimal>> {
    Ok(sqlx::query!(
        "select t.tax_class_id, sum(r.percent) as \"percent!: Decimal\" from tax_rule t join tax_rate r on r.id = t.tax_rate_id
         where exists (select from zone_rule z where z.zone_id = r.zone_id and z.country = $1 and z.region_id is null and z.postcode_from is null and not z.is_exclusion)
         group by 1",
        country as _
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|r| (r.tax_class_id, r.percent))
    .collect())
}
