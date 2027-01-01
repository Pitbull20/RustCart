//! Writing variants: the whole list at once, so that no intermediate state can be seen.

use super::super::price::{self, NewPrice, Prices};
use super::super::{in_use, invalid, no_repeats, number, text};
use super::{Product, Variant};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result, violated};
use crate::exec::Ctx;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

const MAX_OPTIONS: usize = 5;
const MAX_VARIANTS: usize = 500;

/// Everything about the variant: what is missing here is removed from it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct VariantInput {
    /// Without it the variant is looked for by its SKU, and if there is none, it is new.
    pub id: Option<Uuid>,
    /// Given by the shop if empty.
    pub sku: Option<String>,
    /// One value of every option of the product.
    pub values: Vec<Uuid>,
    /// `active` if empty.
    pub status: Option<String>,
    pub weight_g: Option<String>,
    pub length_mm: Option<String>,
    pub width_mm: Option<String>,
    pub height_mm: Option<String>,
    pub codes: BTreeMap<String, String>,
    #[schema(value_type = BTreeMap<String, super::PriceView>)]
    pub prices: Prices,
    pub media: Vec<Uuid>,
}
impl From<Variant> for VariantInput {
    fn from(v: Variant) -> Self {
        VariantInput {
            id: Some(v.id),
            sku: Some(v.sku),
            values: v.values,
            status: Some(v.status),
            weight_g: v.weight_g,
            length_mm: v.length_mm,
            width_mm: v.width_mm,
            height_mm: v.height_mm,
            codes: v.codes,
            prices: v.prices,
            media: v.media,
        }
    }
}

/// The next number that nobody has taken by hand.
async fn free_sku(ctx: &mut Ctx<'_>) -> Result<String> {
    loop {
        let n = sqlx::query_scalar!("select nextval('sku_number')::text as \"n!\"").fetch_one(&mut *ctx.db).await?;
        let taken =
            sqlx::query_scalar!("select exists (select from variant where lower(sku) = $1) as \"e!\"", n).fetch_one(&mut *ctx.db).await?;
        if !taken {
            return Ok(n);
        }
    }
}

fn measure(at: String, v: &Option<String>, places: u32) -> Result<Option<String>> {
    let v = v.as_deref().map(str::trim).filter(|v| !v.is_empty());
    v.map(|v| number(at, v, places, 1_000_000_000).map(|n| n.to_string())).transpose()
}

/// Checks the list and gives it the form in which it will be read back, so that it can be compared with the old one.
async fn check(ctx: &mut Ctx<'_>, old: &Product, options: &[Uuid], media: &[Uuid], given: &[VariantInput]) -> Result<Vec<Variant>> {
    no_repeats("options", options)?;
    if options.len() > MAX_OPTIONS {
        return Err(invalid("too_many", "options", format!("up to {MAX_OPTIONS} options")));
    }
    if given.is_empty() || given.len() > MAX_VARIANTS || (options.is_empty() && given.len() > 1) {
        return Err(invalid("bad_variants", "variants", format!("one without options, 1 to {MAX_VARIANTS} with them")));
    }
    let used: Vec<Uuid> = given.iter().flat_map(|v| v.values.iter().copied()).collect();
    let type_of: HashMap<Uuid, Uuid> = if used.is_empty() {
        HashMap::new()
    } else {
        let rows = sqlx::query!("select id, option_type_id from option_value where id = any($1)", &used).fetch_all(&mut *ctx.db).await?;
        rows.into_iter().map(|r| (r.id, r.option_type_id)).collect()
    };
    let named: Vec<Uuid> = given.iter().filter_map(|v| v.id).collect();
    no_repeats("variants", &named)?;
    let mut out: Vec<Variant> = Vec::with_capacity(given.len());
    let mut combinations: HashMap<Vec<Uuid>, usize> = HashMap::new();
    let mut skus: HashMap<String, usize> = HashMap::new();
    for (n, v) in given.iter().enumerate() {
        let at = |f: &str| format!("variants.{n}.{f}");
        let before = match v.id {
            // Integrations know SKUs, not our ids. A new row in place of the old one would lose its price and history.
            None => v
                .sku
                .as_deref()
                .and_then(|s| old.variants.iter().find(|o| !named.contains(&o.id) && o.sku.to_lowercase() == s.trim().to_lowercase())),
            Some(id) => Some(
                old.variants
                    .iter()
                    .find(|o| o.id == id)
                    .ok_or_else(|| invalid("unknown_variant", at("id"), "not a variant of this product"))?,
            ),
        };
        let mut values = Vec::with_capacity(options.len());
        for o in options {
            let own: Vec<Uuid> = v.values.iter().copied().filter(|x| type_of.get(x) == Some(o)).collect();
            match own[..] {
                [one] => values.push(one),
                _ => return Err(invalid("bad_combination", at("values"), "exactly one value of every option")),
            }
        }
        if values.len() != v.values.len() {
            return Err(invalid("bad_combination", at("values"), "a value of an option that the product does not have"));
        }
        if combinations.insert(values.clone(), n).is_some() {
            return Err(invalid("same_combination", at("values"), "there is already a variant with these values"));
        }
        let sku = match (v.sku.as_deref().map(str::trim).filter(|s| !s.is_empty()), before) {
            (Some(s), _) => text(at("sku"), s, 64)?,
            (None, Some(b)) => b.sku.clone(),
            (None, None) => free_sku(ctx).await?,
        };
        if skus.insert(sku.to_lowercase(), n).is_some() {
            return Err(invalid("sku_taken", at("sku"), format!("{sku} is already used")));
        }
        let status = v.status.clone().unwrap_or_else(|| "active".into());
        if !["active", "hidden"].contains(&status.as_str()) {
            return Err(invalid("bad_value", at("status"), "active or hidden"));
        }
        let mut codes = BTreeMap::new();
        for (kind, value) in &v.codes {
            if kind.is_empty() || kind.len() > 20 || !kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                return Err(invalid("bad_code_format", at("codes"), "kinds are lowercase letters, digits and underscores, up to 20"));
            }
            if !value.trim().is_empty() {
                codes.insert(kind.clone(), text(at(&format!("codes.{kind}")), value, 100)?);
            }
        }
        let mut prices = Prices::new();
        for (currency, p) in &v.prices {
            let (amount, compare_at) = price::parse(&at(&format!("prices.{currency}")), p)?;
            prices.insert(currency.clone(), price::PriceView { amount: amount.to_string(), compare_at: compare_at.map(|c| c.to_string()) });
        }
        if let Some(i) = v.media.iter().position(|m| !media.contains(m)) {
            return Err(invalid("bad_picture", at(&format!("media.{i}")), "add the picture to the product first"));
        }
        out.push(Variant {
            id: before.map_or_else(Uuid::now_v7, |b| b.id),
            sku,
            values,
            status,
            weight_g: measure(at("weight_g"), &v.weight_g, 3)?,
            length_mm: measure(at("length_mm"), &v.length_mm, 2)?,
            width_mm: measure(at("width_mm"), &v.width_mm, 2)?,
            height_mm: measure(at("height_mm"), &v.height_mm, 2)?,
            codes,
            prices,
            // In the order of the gallery.
            media: media.iter().copied().filter(|m| v.media.contains(m)).collect(),
        });
    }
    Ok(out)
}

pub(super) async fn write(ctx: &mut Ctx<'_>, old: &Product, options: &[Uuid], media: &[Uuid], given: &[VariantInput]) -> Result<()> {
    let new = check(ctx, old, options, media, given).await?;
    let same_options = options == old.options;
    if new == old.variants && same_options {
        return Ok(());
    }
    let product = old.id;
    let ids: Vec<Uuid> = new.iter().map(|v| v.id).collect();
    let was: HashMap<Uuid, &Variant> = old.variants.iter().map(|v| (v.id, v)).collect();
    let differs = |f: fn(&Variant, &Variant) -> bool| new.iter().any(|v| was.get(&v.id).is_none_or(|o| f(v, o)));

    if old.variants.iter().any(|v| !ids.contains(&v.id)) {
        sqlx::query!("delete from variant where product_id = $1 and id <> all($2)", product, &ids)
            .execute(&mut *ctx.db)
            .await
            .map_err(in_use("sold", "an order has it: hide it instead"))?;
    }
    let combinations = !same_options || differs(|a, b| a.values != b.values);
    if combinations {
        if !old.options.is_empty() {
            sqlx::query!("delete from variant_option_value where product_id = $1", product).execute(&mut *ctx.db).await?;
            sqlx::query!("delete from product_option where product_id = $1 and option_type_id <> all($2)", product, options)
                .execute(&mut *ctx.db)
                .await?;
        }
        sqlx::query!(
            "insert into product_option (product_id, option_type_id, position) select $1, o, n from unnest($2::uuid[]) with ordinality x(o, n)
             on conflict (product_id, option_type_id) do update set position = excluded.position",
            product,
            options
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| if violated(&e).is_some() { invalid("unknown_option", "options", "no such option") } else { e.into() })?;
    }
    // Prices, codes and pictures have tables of their own, and most changes are changes of prices.
    if !ctx.who.actor.may(Permission::PriceWrite, Scope::All) && prices_change(&old.variants, &new) {
        return Err(AppError::Denied(Permission::PriceWrite));
    }
    let row = |v: &Variant| Variant { codes: BTreeMap::new(), prices: Prices::new(), media: vec![], ..v.clone() };
    if !same_options || new.iter().map(row).ne(old.variants.iter().map(row)) {
        write_rows(ctx, product, &new, &was).await?;
    }

    if combinations {
        let (v, o): (Vec<Uuid>, Vec<Uuid>) = new.iter().flat_map(|v| v.values.iter().map(|x| (v.id, *x))).unzip();
        let linked = sqlx::query!(
            "insert into variant_option_value (product_id, variant_id, option_type_id, option_value_id)
             select $1, x.v, ov.option_type_id, ov.id from unnest($2::uuid[], $3::uuid[]) x(v, o) join option_value ov on ov.id = x.o",
            product,
            &v,
            &o
        )
        .execute(&mut *ctx.db)
        .await?;
        if linked.rows_affected() != v.len() as u64 {
            return Err(invalid("unknown_value", "variants", "a value of an option has just been deleted"));
        }
    }
    if differs(|a, b| a.codes != b.codes) {
        sqlx::query!("delete from variant_code where variant_id = any($1)", &ids).execute(&mut *ctx.db).await?;
        let mut rows: (Vec<Uuid>, Vec<String>, Vec<String>) = Default::default();
        for (v, k, x) in new.iter().flat_map(|v| v.codes.iter().map(|(k, x)| (v.id, k, x))) {
            rows.0.push(v);
            rows.1.push(k.clone());
            rows.2.push(x.clone());
        }
        sqlx::query!("insert into variant_code select * from unnest($1::uuid[], $2::text[], $3::text[])", &rows.0, &rows.1, &rows.2)
            .execute(&mut *ctx.db)
            .await?;
    }
    if differs(|a, b| a.media != b.media) {
        sqlx::query!("delete from variant_media where variant_id = any($1)", &ids).execute(&mut *ctx.db).await?;
        let (v, m): (Vec<Uuid>, Vec<Uuid>) = new.iter().flat_map(|v| v.media.iter().map(|x| (v.id, *x))).unzip();
        sqlx::query!("insert into variant_media select $1, v, m from unnest($2::uuid[], $3::uuid[]) x(v, m)", product, &v, &m)
            .execute(&mut *ctx.db)
            .await?;
    }
    write_prices(ctx, &new, &was).await
}

/// Whether something begins to cost another amount. Removing a variant that has a price, or giving its price to
/// another combination, is a way to change prices too.
fn prices_change(old: &[Variant], new: &[Variant]) -> bool {
    let priced = |v: &&Variant| !v.prices.is_empty();
    let stays = |o: &Variant| new.iter().any(|n| n.id == o.id && n.values == o.values && n.prices == o.prices);
    !old.iter().filter(priced).all(stays)
        || new.iter().filter(priced).any(|n| !old.iter().any(|o| o.id == n.id))
        || new.iter().any(|n| old.iter().any(|o| o.id == n.id && o.prices != n.prices))
}

async fn write_rows(ctx: &mut Ctx<'_>, product: Uuid, new: &[Variant], was: &HashMap<Uuid, &Variant>) -> Result<()> {
    // Two variants may swap their SKUs, so the old ones get out of the way first.
    let renamed: Vec<Uuid> = new.iter().filter(|v| was.get(&v.id).is_some_and(|o| o.sku != v.sku)).map(|v| v.id).collect();
    if !renamed.is_empty() {
        sqlx::query!("update variant set sku = '~' || id where id = any($1)", &renamed).execute(&mut *ctx.db).await?;
    }
    let column = |f: fn(&Variant) -> Option<String>| new.iter().map(f).collect::<Vec<_>>();
    let signatures: Vec<String> = new
        .iter()
        .map(|v| {
            let mut ids: Vec<String> = v.values.iter().map(ToString::to_string).collect();
            ids.sort();
            ids.join(",")
        })
        .collect();
    let skus: Vec<String> = new.iter().map(|v| v.sku.clone()).collect();
    let statuses: Vec<String> = new.iter().map(|v| v.status.clone()).collect();
    sqlx::query!(
        "insert into variant (product_id, id, sku, option_signature, status, weight_g, length_mm, width_mm, height_mm, position)
         select $1, i, s, o, t, w::numeric, l::numeric, d::numeric, h::numeric, n - 1
         from unnest($2::uuid[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::text[], $9::text[]) with ordinality x(i, s, o, t, w, l, d, h, n)
         on conflict (id) do update set sku = excluded.sku, option_signature = excluded.option_signature, status = excluded.status,
            weight_g = excluded.weight_g, length_mm = excluded.length_mm, width_mm = excluded.width_mm, height_mm = excluded.height_mm,
            position = excluded.position",
        product,
        &new.iter().map(|v| v.id).collect::<Vec<_>>(),
        &skus,
        &signatures,
        &statuses,
        &column(|v| v.weight_g.clone()) as _,
        &column(|v| v.length_mm.clone()) as _,
        &column(|v| v.width_mm.clone()) as _,
        &column(|v| v.height_mm.clone()) as _
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(|e| if violated(&e) == Some("variant_sku") { taken(&e, new) } else { e.into() })?;
    Ok(())
}

async fn write_prices(ctx: &mut Ctx<'_>, new: &[Variant], was: &HashMap<Uuid, &Variant>) -> Result<()> {
    let none = Prices::new();
    if new.iter().all(|v| v.prices == *was.get(&v.id).map_or(&none, |o| &o.prices)) {
        return Ok(());
    }
    let lists = price::lists(&mut *ctx.db).await?;
    let mut changed = Vec::new();
    for (n, v) in new.iter().enumerate() {
        let before = was.get(&v.id).map_or(&none, |o| &o.prices);
        for currency in v.prices.keys().chain(before.keys().filter(|c| !v.prices.contains_key(*c))) {
            if v.prices.get(currency) == before.get(currency) {
                continue;
            }
            let at = format!("variants.{n}.prices.{currency}");
            let list = *lists.get(currency).ok_or_else(|| invalid("unknown_currency", at.clone(), "no store sells in this currency"))?;
            let price = v.prices.get(currency).map(|p| price::parse(&at, p)).transpose()?;
            changed.push(NewPrice { variant: v.id, list, price });
        }
    }
    price::set(&mut *ctx.db, ctx.now, &changed).await
}

/// Which of the SKUs is busy. The database names it in the details of the error.
fn taken(e: &sqlx::Error, new: &[Variant]) -> AppError {
    let detail = e
        .as_database_error()
        .and_then(|d| d.try_downcast_ref::<sqlx::postgres::PgDatabaseError>())
        .and_then(|d| d.detail())
        .unwrap_or_default()
        .to_string();
    let n = new.iter().position(|v| detail.contains(&format!("=({})", v.sku.to_lowercase()))).unwrap_or(0);
    invalid("sku_taken", format!("variants.{n}.sku"), format!("{} is already used by another product", new[n].sku))
}
