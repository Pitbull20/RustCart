//! Creating and changing products. The form, bulk actions and the import all go through `write`, so a rule
//! that is kept in one of them is kept in all.

use super::around::{Relations, Tags, write_relations, write_tags};
use super::variants::{self, VariantInput};
use super::{AttributeValue, Product, ProductText, load, nothing, refresh};
use crate::access::{Permission, Scope};
use crate::catalog::address::{self, NewAddresses};
use crate::catalog::{
    Languages, announce, check_stores, diff, given, html, in_use, invalid, languages, no_repeats, number, optional_text, removable,
    removable_text, signed_number, text,
};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Missing fields stay as they are.
#[derive(Clone, Debug, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ProductChanges {
    pub kind: Option<String>,
    pub status: Option<String>,
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<Uuid>)]
    pub brand_id: Option<Option<Uuid>>,
    pub tax_class_id: Option<Uuid>,
    pub min_qty: Option<String>,
    pub qty_step: Option<String>,
    #[serde(deserialize_with = "given")]
    #[schema(value_type = Option<String>)]
    pub max_qty: Option<Option<String>>,
    /// Languages that are not mentioned stay as they are; `null` removes one.
    #[schema(schema_with = removable::<ProductText>)]
    pub translations: Option<BTreeMap<String, Option<ProductText>>>,
    /// Addresses that are not mentioned stay as they are; `null` makes a new one out of the name. The old one
    /// leads to the new one.
    #[schema(schema_with = removable_text)]
    pub addresses: Option<NewAddresses>,
    pub stores: Option<Vec<Uuid>>,
    /// The first one is the main one.
    pub categories: Option<Vec<Uuid>>,
    /// Pictures and videos in their order.
    pub media: Option<Vec<Uuid>>,
    /// Attributes that are not mentioned stay as they are; `null` removes one.
    #[schema(schema_with = removable::<AttributeValue>)]
    pub attributes: Option<BTreeMap<Uuid, Option<AttributeValue>>>,
    /// Changing the set of options needs `variants` too.
    pub options: Option<Vec<Uuid>>,
    /// All variants in their order; those that are not here are removed.
    pub variants: Option<Vec<VariantInput>>,
    /// Reasons that are not mentioned stay as they are.
    #[schema(value_type = Option<BTreeMap<String, Vec<Uuid>>>)]
    pub relations: Option<Relations>,
    /// Languages that are not mentioned stay as they are.
    #[schema(value_type = Option<BTreeMap<String, Vec<String>>>)]
    pub tags: Option<Tags>,
}

const MAX_MEDIA: usize = 100;
const MAX_CATEGORIES: usize = 50;

/// Applies the changes to one product. `old` is what it is now; only what really differs is written.
pub(crate) async fn write(ctx: &mut Ctx<'_>, l: &Languages, old: &Product, c: &ProductChanges) -> Result<()> {
    let id = old.id;
    let mut named: Vec<&String> = old.translations.keys().collect();
    for (locale, t) in c.translations.iter().flatten() {
        named.retain(|n| *n != locale);
        named.extend(t.is_some().then_some(locale));
    }
    if named.is_empty() {
        return Err(invalid("required", format!("translations.{}.name", l.main), "name it at least in one language"));
    }
    write_columns(ctx, old, c).await?;
    for (locale, t) in c.translations.iter().flatten() {
        write_text(ctx, l, old, locale, t.as_ref()).await?;
    }
    if let Some(stores) = c.stores.as_ref().filter(|s| !same_set(s, &old.stores)) {
        no_repeats("stores", stores)?;
        check_stores(&mut *ctx.db, "stores", stores).await?;
        sqlx::query!("delete from product_store where product_id = $1 and store_id <> all($2)", id, stores).execute(&mut *ctx.db).await?;
        sqlx::query!(
            "insert into product_store (product_id, store_id, available_from) select $1, s, $3 from unnest($2::uuid[]) s on conflict do nothing",
            id,
            stores,
            ctx.now
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    write_addresses(ctx, old, c).await?;
    if let Some(categories) = &c.categories {
        write_categories(ctx, old, categories).await?;
    }
    let media = c.media.as_ref().unwrap_or(&old.media);
    if *media != old.media {
        write_media(ctx, id, media).await?;
    }
    if let Some(attributes) = &c.attributes {
        write_attributes(ctx, l, old, attributes).await?;
    }
    let options = c.options.as_ref().unwrap_or(&old.options);
    match &c.variants {
        Some(v) => variants::write(ctx, old, options, media, v).await?,
        None if options != &old.options => return Err(invalid("required", "variants", "a new set of options needs new variants")),
        None => {}
    }
    if let Some(relations) = &c.relations {
        write_relations(ctx, old, relations).await?;
    }
    if let Some(tags) = &c.tags {
        write_tags(ctx, l, old, tags).await?;
    }
    Ok(())
}
fn same_set(a: &[Uuid], b: &[Uuid]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

async fn write_columns(ctx: &mut Ctx<'_>, old: &Product, c: &ProductChanges) -> Result<()> {
    let one_of = |field: &'static str, v: &Option<String>, old: &str, all: &[&str]| match v {
        None => Ok(old.to_string()),
        Some(v) if all.contains(&v.as_str()) => Ok(v.clone()),
        Some(_) => Err(invalid("bad_value", field, all.join(", "))),
    };
    let quantity = |field: &'static str, v: &str| {
        let n = number(field, v, 3, 10_000_000_000)?;
        if n.is_zero() { Err(invalid("bad_number", field, "must be more than zero")) } else { Ok(n) }
    };
    let kind = one_of("kind", &c.kind, &old.kind, &["physical", "digital", "service"])?;
    let status = one_of("status", &c.status, &old.status, &["draft", "active", "archived"])?;
    let brand = c.brand_id.unwrap_or(old.brand_id);
    let tax = c.tax_class_id.unwrap_or(old.tax_class_id);
    let min = quantity("min_qty", c.min_qty.as_ref().unwrap_or(&old.min_qty))?;
    let step = quantity("qty_step", c.qty_step.as_ref().unwrap_or(&old.qty_step))?;
    let max = match c.max_qty.as_ref().unwrap_or(&old.max_qty).as_deref().map(str::trim) {
        None | Some("") => None,
        Some(m) => Some(quantity("max_qty", m)?),
    };
    if max.is_some_and(|m| m < min) {
        return Err(invalid("bad_number", "max_qty", "not less than the smallest quantity"));
    }
    let same = (&kind, &status, brand, tax) == (&old.kind, &old.status, old.brand_id, old.tax_class_id)
        && (min.to_string(), step.to_string(), max.map(|m| m.to_string()))
            == (old.min_qty.clone(), old.qty_step.clone(), old.max_qty.clone());
    if same {
        return Ok(());
    }
    sqlx::query!(
        "update product set kind = $2, status = $3, brand_id = $4, tax_class_id = $5, min_qty = $6, qty_step = $7, max_qty = $8 where id = $1",
        old.id,
        kind,
        status,
        brand,
        tax,
        min as Decimal,
        step as Decimal,
        max as Option<Decimal>
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(|e| match violated(&e) {
        Some("product_brand_id_fkey") => invalid("unknown_brand", "brand_id", "no such brand"),
        Some("product_tax_class_id_fkey") => invalid("bad_value", "tax_class_id", "no such tax class"),
        _ => e.into(),
    })?;
    Ok(())
}

async fn write_text(ctx: &mut Ctx<'_>, l: &Languages, old: &Product, locale: &str, t: Option<&ProductText>) -> Result<()> {
    let at = |f: &str| format!("translations.{locale}.{f}");
    let Some(t) = t else {
        sqlx::query!("delete from product_translation where product_id = $1 and locale = $2", old.id, locale as _)
            .execute(&mut *ctx.db)
            .await?;
        return Ok(());
    };
    if old.translations.get(locale) == Some(t) {
        return Ok(());
    }
    l.check("translations", locale)?;
    let new = ProductText {
        name: text(at("name"), &t.name, 255)?,
        summary: optional_text(at("summary"), &t.summary, 1000)?,
        description_html: html(at("description_html"), &t.description_html)?,
        meta_title: optional_text(at("meta_title"), &t.meta_title, 300)?,
        meta_description: optional_text(at("meta_description"), &t.meta_description, 1000)?,
    };
    if old.translations.get(locale) == Some(&new) {
        return Ok(());
    }
    sqlx::query!(
        "insert into product_translation (product_id, locale, name, summary, description_html, meta_title, meta_description)
         values ($1, $2, $3, $4, $5, $6, $7)
         on conflict (product_id, locale) do update set name = excluded.name, summary = excluded.summary,
            description_html = excluded.description_html, meta_title = excluded.meta_title, meta_description = excluded.meta_description",
        old.id,
        locale as _,
        new.name,
        new.summary,
        new.description_html,
        new.meta_title,
        new.meta_description
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(())
}

async fn write_addresses(ctx: &mut Ctx<'_>, old: &Product, c: &ProductChanges) -> Result<()> {
    let mut names: BTreeMap<&str, &str> = old.translations.iter().map(|(l, t)| (l.as_str(), t.name.as_str())).collect();
    let mut new = c.addresses.clone().unwrap_or_default();
    for (locale, t) in c.translations.iter().flatten() {
        let Some(t) = t else {
            names.remove(locale.as_str());
            continue;
        };
        let name = t.name.trim();
        let before = names.insert(locale, name);
        // Nobody has seen a draft yet, so its address follows the name, unless a person has written it.
        let own = |b: &str| b != name && old.addresses.get(locale).is_some_and(|a| address::made_from(a, b, locale));
        if old.status == "draft" && before.is_some_and(own) {
            new.entry(locale.clone()).or_insert(None);
        }
    }
    let stores = c.stores.as_ref().unwrap_or(&old.stores);
    let nothing_new = new.is_empty() && names.keys().eq(old.addresses.keys()) && stores.iter().all(|s| old.stores.contains(s));
    if nothing_new {
        return Ok(());
    }
    address::keep(&mut *ctx.db, &address::Page { kind: address::PRODUCT, id: old.id, stores, names }, &new).await
}

async fn write_categories(ctx: &mut Ctx<'_>, old: &Product, new: &[Uuid]) -> Result<()> {
    // Only the main one has a place of its own, the rest are a set.
    if new.first() == old.categories.first() && same_set(new, &old.categories) {
        return Ok(());
    }
    no_repeats("categories", new)?;
    if new.len() > MAX_CATEGORIES {
        return Err(invalid("too_many", "categories", format!("up to {MAX_CATEGORIES} categories")));
    }
    // The unique index allows one main category at every moment, so the old one steps down first.
    sqlx::query!("update product_category set is_primary = false where product_id = $1 and is_primary", old.id)
        .execute(&mut *ctx.db)
        .await?;
    sqlx::query!("delete from product_category where product_id = $1 and category_id <> all($2)", old.id, new)
        .execute(&mut *ctx.db)
        .await?;
    sqlx::query!(
        "insert into product_category (product_id, category_id, is_primary) select $1, c, n = 1 from unnest($2::uuid[]) with ordinality x(c, n)
         on conflict (product_id, category_id) do update set is_primary = excluded.is_primary",
        old.id,
        new
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(|e| if violated(&e).is_some() { invalid("unknown_category", "categories", "no such category") } else { e.into() })?;
    Ok(())
}

async fn write_media(ctx: &mut Ctx<'_>, id: Uuid, new: &[Uuid]) -> Result<()> {
    no_repeats("media", new)?;
    if new.len() > MAX_MEDIA {
        return Err(invalid("too_many", "media", format!("up to {MAX_MEDIA} pictures")));
    }
    let good = sqlx::query_scalar!("select id from media where id = any($1) and kind in ('image', 'video') and visibility = 'public'", new)
        .fetch_all(&mut *ctx.db)
        .await?;
    if let Some(n) = new.iter().position(|m| !good.contains(m)) {
        return Err(invalid("bad_picture", format!("media.{n}"), "not a public picture or video"));
    }
    sqlx::query!("delete from product_media where product_id = $1 and media_id <> all($2)", id, new).execute(&mut *ctx.db).await?;
    sqlx::query!(
        "insert into product_media (product_id, media_id, position) select $1, m, n - 1 from unnest($2::uuid[]) with ordinality x(m, n)
         on conflict (product_id, media_id) do update set position = excluded.position",
        id,
        new
    )
    .execute(&mut *ctx.db)
    .await
    .map_err(|e| if violated(&e).is_some() { invalid("bad_picture", "media", "a picture has just been deleted") } else { e.into() })?;
    Ok(())
}

async fn write_attributes(ctx: &mut Ctx<'_>, l: &Languages, old: &Product, new: &BTreeMap<Uuid, Option<AttributeValue>>) -> Result<()> {
    let changed: Vec<(&Uuid, &Option<AttributeValue>)> = new.iter().filter(|(id, v)| old.attributes.get(id) != v.as_ref()).collect();
    if changed.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = changed.iter().map(|c| *c.0).collect();
    let kinds: HashMap<Uuid, String> = sqlx::query!("select id, kind from attribute where id = any($1)", &ids)
        .fetch_all(&mut *ctx.db)
        .await?
        .into_iter()
        .map(|r| (r.id, r.kind))
        .collect();
    sqlx::query!("delete from product_attribute where product_id = $1 and attribute_id = any($2)", old.id, &ids)
        .execute(&mut *ctx.db)
        .await?;
    for (id, value) in changed {
        let at = format!("attributes.{id}");
        let kind = kinds.get(id).ok_or_else(|| invalid("unknown_attribute", at.clone(), "no such attribute"))?;
        let Some(value) = value else { continue };
        let own = match value {
            AttributeValue::Text(_) => "text",
            AttributeValue::Number(_) => "number",
            AttributeValue::Bool(_) => "bool",
            AttributeValue::Date(_) => "date",
            AttributeValue::Enum(_) => "enum",
        };
        if own != kind {
            return Err(invalid("bad_value", at, format!("the attribute is of type {kind}")));
        }
        let (mut locales, mut texts, mut choices) = (vec![], vec![], vec![]);
        let (mut num, mut flag, mut date) = (None, None, None);
        match value {
            AttributeValue::Text(t) => {
                let before = match old.attributes.get(id) {
                    Some(AttributeValue::Text(b)) => Some(b),
                    _ => None,
                };
                // Unlike a label, a text of an attribute may be removed in all languages.
                if t.values().any(|v| !v.trim().is_empty()) {
                    (locales, texts) = l.labels(&at, t, before, 1000)?.into_iter().unzip();
                }
            }
            AttributeValue::Number(n) => num = Some(signed_number(&at[..], n, 6, 10_000_000_000_000)?),
            AttributeValue::Bool(b) => flag = Some(*b),
            AttributeValue::Date(d) => {
                let d: jiff::civil::Date = d.trim().parse().map_err(|_| invalid("bad_date", at.clone(), "for example 2026-12-31"))?;
                // The calendar of PostgreSQL begins with the year 1.
                if d.year() < 1 {
                    return Err(invalid("bad_date", at, "for example 2026-12-31"));
                }
                date = Some(d.to_string());
            }
            AttributeValue::Enum(ids) => {
                no_repeats(&at, ids)?;
                choices.clone_from(ids);
            }
        }
        sqlx::query!(
            "insert into product_attribute (product_id, attribute_id, locale, value_text) select $1, $2, l, t from unnest($3::text[], $4::text[]) x(l, t)",
            old.id,
            id,
            &locales,
            &texts
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!(
            "insert into product_attribute (product_id, attribute_id, choice_id) select $1, $2, c from unnest($3::uuid[]) c",
            old.id,
            id,
            &choices
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| {
            if violated(&e).is_some() { invalid("unknown_value", at.clone(), "no such choice in this attribute") } else { e.into() }
        })?;
        sqlx::query!(
            "insert into product_attribute (product_id, attribute_id, value_number, value_bool, value_date)
             select $1, $2, $3, $4, $5::text::date where num_nonnulls($3::numeric, $4::boolean, $5::text) = 1",
            old.id,
            id,
            num as Option<Decimal>,
            flag,
            date
        )
        .execute(&mut *ctx.db)
        .await?;
    }
    Ok(())
}

/// What has become of one product.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Created,
    Updated,
    Unchanged,
}

/// Second half of every change: compares, raises the version, writes the log and tells subscribers.
/// `new` lists those of them that did not exist before.
pub(crate) async fn finish(ctx: &mut Ctx<'_>, l: &Languages, before: &[Product], new: &[Uuid]) -> Result<Vec<Outcome>> {
    let ids: Vec<Uuid> = before.iter().map(|p| p.id).collect();
    refresh(&mut *ctx.db, &l.main, &ids).await?;
    let mut out = Vec::with_capacity(before.len());
    let mut changed = Vec::new();
    for (old, now) in before.iter().zip(load(&mut *ctx.db, &ids).await?) {
        let fresh = new.contains(&old.id);
        let from = if fresh { json!({}) } else { old.comparable()? };
        let changes = diff(&from, &now.comparable()?);
        if changes.is_empty() {
            out.push(Outcome::Unchanged);
            continue;
        }
        if !fresh {
            changed.push(old.id);
        }
        announce(ctx, if fresh { "product.create" } else { "product.update" }, ("product", old.id), changes).await?;
        out.push(if fresh { Outcome::Created } else { Outcome::Updated });
    }
    if !changed.is_empty() {
        sqlx::query!("update product set version = version + 1, updated_at = $2 where id = any($1)", &changed, ctx.now)
            .execute(&mut *ctx.db)
            .await?;
    }
    // After the version: words remember which one they are of.
    changed.extend(new);
    if !changed.is_empty() {
        crate::search::refresh(&mut *ctx.db, &l.main, &changed).await?;
    }
    if out.iter().all(|o| *o == Outcome::Unchanged) {
        ctx.nothing_changed()?;
    }
    Ok(out)
}

/// An empty product, ready to be written to.
pub(crate) async fn new_product(ctx: &mut Ctx<'_>) -> Result<Product> {
    let id = Uuid::now_v7();
    let tax = sqlx::query_scalar!(
        "insert into product (id, vendor_id, tax_class_id, created_at, updated_at)
         select $1, v.id, t.id, $2, $2 from vendor v, tax_class t where v.is_house and t.code = 'standard' returning tax_class_id",
        id,
        ctx.now
    )
    .fetch_one(&mut *ctx.db)
    .await?;
    Ok(nothing(id, tax, ctx.now))
}

pub struct CreateProduct {
    /// Without `stores` it is sold everywhere; without `variants` it gets one with a number for a SKU.
    pub changes: ProductChanges,
}
impl Command for CreateProduct {
    type Output = Uuid;
    const NAME: &'static str = "product.create";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let l = languages(&mut *ctx.db).await?;
        create(ctx, &l, self.changes.clone()).await
    }
}
async fn create(ctx: &mut Ctx<'_>, l: &Languages, mut changes: ProductChanges) -> Result<Uuid> {
    fill_in(ctx, &mut changes).await?;
    let product = new_product(ctx).await?;
    write(ctx, l, &product, &changes).await?;
    finish(ctx, l, std::slice::from_ref(&product), &[product.id]).await?;
    Ok(product.id)
}
async fn fill_in(ctx: &mut Ctx<'_>, c: &mut ProductChanges) -> Result<()> {
    if c.stores.is_none() {
        c.stores = Some(sqlx::query_scalar!("select id from store").fetch_all(&mut *ctx.db).await?);
    }
    if c.variants.is_none() && c.options.as_ref().is_none_or(Vec::is_empty) {
        c.variants = Some(vec![VariantInput::default()]);
    }
    Ok(())
}

pub struct UpdateProduct {
    pub id: Uuid,
    pub version: Option<i32>,
    pub changes: ProductChanges,
}
impl Command for UpdateProduct {
    type Output = ();
    const NAME: &'static str = "product.update";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = lock(ctx, &[self.id]).await?.pop().ok_or(AppError::NotFound("product"))?;
        if self.version.is_some_and(|v| v != old.version) {
            return Err(AppError::conflict("stale", "somebody else has changed this product"));
        }
        let l = languages(&mut *ctx.db).await?;
        write(ctx, &l, &old, &self.changes).await?;
        finish(ctx, &l, &[old], &[]).await.map(|_| ())
    }
}
/// Always in the same order, so that two bulk actions do not deadlock.
pub(super) async fn lock(ctx: &mut Ctx<'_>, ids: &[Uuid]) -> Result<Vec<Product>> {
    let there = lock_rows(ctx, ids).await?;
    load(&mut *ctx.db, &there).await
}
/// Those of them that are there. Variants too, all at once: orders lock them by their ids, and whoever takes them one by one
/// in an order of their own meets an order halfway.
pub(in crate::catalog) async fn lock_rows(ctx: &mut Ctx<'_>, products: &[Uuid]) -> Result<Vec<Uuid>> {
    let there =
        sqlx::query_scalar!("select id from product where id = any($1) order by id for update", products).fetch_all(&mut *ctx.db).await?;
    sqlx::query!("select id from variant where product_id = any($1) order by id for no key update", &there).fetch_all(&mut *ctx.db).await?;
    Ok(there)
}

/// A draft with the same contents. SKUs are new, and barcodes stay with the original: they belong to a real thing.
pub struct CopyProduct {
    pub id: Uuid,
}
impl Command for CopyProduct {
    type Output = Uuid;
    const NAME: &'static str = "product.copy";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let p = load(&mut *ctx.db, &[self.id]).await?.pop().ok_or(AppError::NotFound("product"))?;
        let may_price = ctx.who.actor.may(Permission::PriceWrite, Scope::All);
        let of_attributes = p.attributes.values().filter_map(|a| if let AttributeValue::Text(t) = a { Some(t.keys()) } else { None });
        let spoken: HashSet<String> = p.translations.keys().chain(p.tags.keys()).chain(of_attributes.flatten()).cloned().collect();
        let variants = p.variants.into_iter().map(|v| {
            let v = VariantInput::from(v);
            let prices = if may_price { v.prices } else { Default::default() };
            VariantInput { id: None, sku: None, codes: BTreeMap::new(), prices, ..v }
        });
        let changes = ProductChanges {
            kind: Some(p.kind),
            status: Some("draft".into()),
            brand_id: Some(p.brand_id),
            tax_class_id: Some(p.tax_class_id),
            min_qty: Some(p.min_qty),
            qty_step: Some(p.qty_step),
            max_qty: Some(p.max_qty),
            variants: Some(variants.collect()),
            translations: Some(p.translations.into_iter().map(|(l, t)| (l, Some(t))).collect()),
            addresses: None,
            stores: Some(p.stores),
            categories: Some(p.categories),
            media: Some(p.media),
            attributes: Some(p.attributes.into_iter().map(|(a, v)| (a, Some(v))).collect()),
            options: Some(p.options),
            relations: Some(p.relations),
            tags: Some(p.tags),
        };
        // Texts in a language that no store speaks now are copied too.
        let mut l = languages(&mut *ctx.db).await?;
        l.all.extend(spoken.into_iter().filter(|x| !l.all.contains(x)).collect::<Vec<_>>());
        create(ctx, &l, changes).await
    }
}

pub struct DeleteProduct {
    pub id: Uuid,
}
impl Command for DeleteProduct {
    type Output = ();
    const NAME: &'static str = "product.delete";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let old = lock(ctx, &[self.id]).await?.pop().ok_or(AppError::NotFound("product"))?;
        delete(ctx, &old).await
    }
}
pub(super) async fn delete(ctx: &mut Ctx<'_>, old: &Product) -> Result<()> {
    // Variants go first: they point to options of the product, and a cascade takes those away in any order.
    sqlx::query!("delete from variant where product_id = $1", old.id)
        .execute(&mut *ctx.db)
        .await
        .map_err(in_use("sold", "an order has it: send it to the archive instead"))?;
    sqlx::query!("delete from product where id = $1", old.id).execute(&mut *ctx.db).await?;
    super::super::ready::changed(&mut *ctx.db, &[old.id]).await?;
    address::delete(&mut *ctx.db, old.id).await?;
    // Enough to understand what it was; the whole product would only fill the log.
    let mut gone = Map::<String, Value>::new();
    let names: BTreeMap<_, _> = old.translations.iter().map(|(l, t)| (l, &t.name)).collect();
    let skus: Vec<_> = old.variants.iter().map(|v| &v.sku).collect();
    gone.insert("name".into(), json!({ "from": names, "to": null }));
    gone.insert("sku".into(), json!({ "from": skus, "to": null }));
    announce(ctx, "product.delete", ("product", old.id), gone).await
}

/// Runs `work` for one of many so that its failure undoes only itself. Errors of the shop, not of the data,
/// still stop everything.
pub(crate) async fn each_apart<R>(ctx: &mut Ctx<'_>, work: impl AsyncFnOnce(&mut Ctx<'_>) -> Result<R>) -> Result<Result<R>> {
    sqlx::query("savepoint item").execute(&mut *ctx.db).await?;
    match work(ctx).await {
        Ok(r) => {
            sqlx::query("release savepoint item").execute(&mut *ctx.db).await?;
            Ok(Ok(r))
        }
        Err(e) if e.is_about_data() => {
            sqlx::query("rollback to savepoint item").execute(&mut *ctx.db).await?;
            Ok(Err(e))
        }
        Err(e) => Err(e),
    }
}
