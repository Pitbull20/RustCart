//! Products. The unit of selling is a variant; a simple product has exactly one, so nothing branches.

mod around;
mod bulk;
mod list;
mod variants;
mod write;

pub use around::{Relation, Relations, Tags};
pub use bulk::{BulkAction, BulkEdit, BulkResult};
pub(crate) use list::matching;
pub use list::{ListProducts, PriceRange, ProductFilter, ProductIds, ProductPage, ProductRow, Sort};
pub use variants::VariantInput;
pub(super) use write::lock_rows;
pub use write::{CopyProduct, CreateProduct, DeleteProduct, ProductChanges, UpdateProduct};
pub(crate) use write::{Outcome, each_apart, finish, new_product, write};

use super::address::{self, Addresses};
use super::price::{PriceView, Prices};
use super::ready;
use super::{Labels, languages};
use crate::access::{Permission, Scope};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use crate::queue::NewJob;
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ProductText {
    pub name: String,
    pub summary: String,
    pub description_html: String,
    pub meta_title: String,
    pub meta_description: String,
}

/// Numbers and dates are strings, written exactly as they are stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum AttributeValue {
    /// In several languages.
    Text(BTreeMap<String, String>),
    Number(String),
    Bool(bool),
    /// `2026-12-31`
    Date(String),
    /// Ids of choices.
    Enum(Vec<Uuid>),
}

#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Variant {
    pub id: Uuid,
    pub sku: String,
    /// A value of every option of the product, in the same order.
    pub values: Vec<Uuid>,
    /// `active` or `hidden`.
    pub status: String,
    pub weight_g: Option<String>,
    pub length_mm: Option<String>,
    pub width_mm: Option<String>,
    pub height_mm: Option<String>,
    /// `ean`, `mpn`, …
    pub codes: BTreeMap<String, String>,
    #[schema(value_type = BTreeMap<String, PriceView>)]
    pub prices: Prices,
    /// Pictures of the product that show exactly this variant.
    pub media: Vec<Uuid>,
}
#[derive(Clone, Debug, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Product {
    pub id: Uuid,
    /// `physical`, `digital` or `service`.
    pub kind: String,
    /// `draft`, `active` or `archived`.
    pub status: String,
    pub brand_id: Option<Uuid>,
    pub tax_class_id: Uuid,
    pub min_qty: String,
    pub qty_step: String,
    pub max_qty: Option<String>,
    pub translations: BTreeMap<String, ProductText>,
    /// Of its page, in every language that has a text.
    #[schema(value_type = BTreeMap<String, String>)]
    pub addresses: Addresses,
    /// Where it is sold.
    pub stores: Vec<Uuid>,
    /// The main one goes first.
    pub categories: Vec<Uuid>,
    /// Pictures and videos in their order.
    pub media: Vec<Uuid>,
    /// Which of them are videos.
    pub videos: Vec<Uuid>,
    /// By the id of the attribute.
    pub attributes: BTreeMap<Uuid, AttributeValue>,
    /// Option types that variants differ in.
    pub options: Vec<Uuid>,
    pub variants: Vec<Variant>,
    /// Other products that this one leads to, by the reason.
    #[schema(value_type = BTreeMap<String, Vec<Uuid>>)]
    pub relations: Relations,
    #[schema(value_type = BTreeMap<String, Vec<String>>)]
    pub tags: Tags,
    pub created_at: Time,
    pub updated_at: Time,
    /// Pass it back when saving.
    pub version: i32,
}

/// Whole products in the order of `ids`. The number of queries does not depend on the number of products.
pub(crate) async fn load(db: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<Product>> {
    let mut all: HashMap<Uuid, Product> = sqlx::query!(
        "select id, kind, status, brand_id, tax_class_id, trim_scale(min_qty)::text as \"min_qty!\", trim_scale(qty_step)::text as \"qty_step!\",
                trim_scale(max_qty)::text as max_qty, created_at, updated_at, version from product where id = any($1)",
        ids
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(|p| {
        let product = Product {
            id: p.id,
            kind: p.kind,
            status: p.status,
            brand_id: p.brand_id,
            tax_class_id: p.tax_class_id,
            min_qty: p.min_qty,
            qty_step: p.qty_step,
            max_qty: p.max_qty,
            created_at: p.created_at,
            updated_at: p.updated_at,
            version: p.version,
            translations: BTreeMap::new(),
            addresses: BTreeMap::new(),
            stores: vec![],
            categories: vec![],
            media: vec![],
            videos: vec![],
            attributes: BTreeMap::new(),
            options: vec![],
            variants: vec![],
            relations: BTreeMap::new(),
            tags: BTreeMap::new(),
        };
        (p.id, product)
    })
    .collect();

    let texts = sqlx::query!(
        "select product_id, locale as \"locale: String\", name, summary, description_html, meta_title, meta_description
         from product_translation where product_id = any($1)",
        ids
    );
    for t in texts.fetch_all(&mut *db).await? {
        let text = ProductText {
            name: t.name,
            summary: t.summary,
            description_html: t.description_html,
            meta_title: t.meta_title,
            meta_description: t.meta_description,
        };
        if let Some(p) = all.get_mut(&t.product_id) {
            p.translations.insert(t.locale, text);
        }
    }
    for (id, addresses) in address::load(&mut *db, ids).await? {
        if let Some(p) = all.get_mut(&id) {
            p.addresses = addresses;
        }
    }
    // Several plain lists at once: they differ only in what they point to.
    let links = sqlx::query!(
        "select 'store' as \"kind!\", product_id as \"product_id!\", store_id as \"id!\", 0 as \"n!\" from product_store where product_id = any($1)
         union all
         select 'category', product_id, category_id, case when is_primary then 0 else 1 end from product_category where product_id = any($1)
         union all
         select 'media', product_id, media_id, position from product_media where product_id = any($1)
         union all
         select 'video', p.product_id, p.media_id, p.position from product_media p join media m on m.id = p.media_id and m.kind = 'video'
           where p.product_id = any($1)
         union all
         select 'option', product_id, option_type_id, position from product_option where product_id = any($1)
         union all
         select kind, product_id, related_id, position from product_relation where product_id = any($1)
         order by 1, 2, 4, 3",
        ids
    );
    for l in links.fetch_all(&mut *db).await? {
        let Some(p) = all.get_mut(&l.product_id) else { continue };
        match l.kind.as_str() {
            "store" => p.stores.push(l.id),
            "category" => p.categories.push(l.id),
            "media" => p.media.push(l.id),
            "video" => p.videos.push(l.id),
            "option" => p.options.push(l.id),
            other => {
                p.relations.entry(Relation::parse(other).ok_or_else(|| AppError::internal("an unknown relation"))?).or_default().push(l.id)
            }
        }
    }
    let tags = sqlx::query!(
        "select product_id, locale as \"locale: String\", array_agg(tag order by tag collate \"und-x-icu\", tag) as \"tags!\"
         from product_tag where product_id = any($1) group by 1, 2",
        ids
    );
    for t in tags.fetch_all(&mut *db).await? {
        if let Some(p) = all.get_mut(&t.product_id) {
            p.tags.insert(t.locale, t.tags);
        }
    }
    let attributes = sqlx::query!(
        "select a.product_id, a.attribute_id, a.locale as \"locale: String\", a.value_text, trim_scale(a.value_number)::text as value_number,
                a.value_bool, a.value_date::text as value_date, a.choice_id
         from product_attribute a left join attribute_choice c on c.id = a.choice_id where a.product_id = any($1) order by c.position, c.id",
        ids
    );
    for a in attributes.fetch_all(&mut *db).await? {
        let Some(p) = all.get_mut(&a.product_id) else { continue };
        let value = match (a.value_number, a.value_bool, a.value_date) {
            (Some(n), _, _) => AttributeValue::Number(n),
            (_, Some(b), _) => AttributeValue::Bool(b),
            (_, _, Some(d)) => AttributeValue::Date(d),
            _ => {
                let empty = if a.choice_id.is_some() { AttributeValue::Enum(vec![]) } else { AttributeValue::Text(Labels::new()) };
                match (p.attributes.entry(a.attribute_id).or_insert(empty), a.choice_id, a.locale, a.value_text) {
                    (AttributeValue::Enum(all), Some(c), _, _) => all.push(c),
                    (AttributeValue::Text(all), _, Some(l), Some(t)) => _ = all.insert(l, t),
                    _ => {}
                }
                continue;
            }
        };
        p.attributes.insert(a.attribute_id, value);
    }
    load_variants(db, ids, &mut all).await?;
    Ok(ids.iter().filter_map(|id| all.remove(id)).collect())
}

async fn load_variants(db: &mut PgConnection, ids: &[Uuid], all: &mut HashMap<Uuid, Product>) -> Result<()> {
    let rows = sqlx::query!(
        "select v.id, v.product_id, v.sku, v.status, trim_scale(v.weight_g)::text as weight_g, trim_scale(v.length_mm)::text as length_mm,
                trim_scale(v.width_mm)::text as width_mm, trim_scale(v.height_mm)::text as height_mm,
                array(select o.option_value_id from variant_option_value o join product_option p using (product_id, option_type_id)
                      where o.variant_id = v.id order by p.position, p.option_type_id) as \"values!\",
                array(select m.media_id from variant_media m join product_media p using (product_id, media_id)
                      where m.variant_id = v.id order by p.position, p.media_id) as \"media!\",
                (select jsonb_object_agg(kind, value) from variant_code c where c.variant_id = v.id) as codes,
                (select jsonb_object_agg(l.currency, jsonb_build_object('amount', trim_scale(p.amount)::text, 'compare_at', trim_scale(p.compare_at)::text))
                 from price p join price_list l on l.id = p.price_list_id
                 where p.variant_id = v.id and l.kind = 'base' and p.min_qty = 1) as prices
         from variant v where v.product_id = any($1) order by v.product_id, v.position, v.id",
        ids
    );
    for v in rows.fetch_all(db).await? {
        let Some(p) = all.get_mut(&v.product_id) else { continue };
        p.variants.push(Variant {
            id: v.id,
            sku: v.sku,
            values: v.values,
            status: v.status,
            weight_g: v.weight_g,
            length_mm: v.length_mm,
            width_mm: v.width_mm,
            height_mm: v.height_mm,
            codes: v.codes.map(serde_json::from_value).transpose()?.unwrap_or_default(),
            prices: v.prices.map(serde_json::from_value).transpose()?.unwrap_or_default(),
            media: v.media,
        });
    }
    Ok(())
}

pub struct GetProduct {
    pub id: Uuid,
}
impl Query for GetProduct {
    type Output = Product;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Product> {
        load(&mut *ctx.db.acquire().await?, &[self.id]).await?.pop().ok_or(AppError::NotFound("product"))
    }
}

impl Product {
    /// For comparing: without what changes by itself. Variants go under their SKUs, so the log is readable.
    fn comparable(&self) -> Result<Value> {
        let mut v = serde_json::to_value(self)?;
        let Some(o) = v.as_object_mut() else { return Ok(v) };
        for key in ["created_at", "updated_at", "version", "id", "videos"] {
            o.remove(key);
        }
        let mut variants = serde_json::Map::new();
        for (n, x) in o.remove("variants").and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter().enumerate() {
            let Value::Object(mut x) = x else { continue };
            let sku = x.remove("sku").and_then(|s| s.as_str().map(str::to_string)).unwrap_or_default();
            x.insert("position".into(), n.into());
            variants.insert(sku, x.into());
        }
        o.insert("variants".into(), variants.into());
        Ok(v)
    }
}

// ---------- What products are found by ----------

/// Brings everything that is kept ready for lists in line with what it is made of.
pub(crate) async fn refresh(db: &mut PgConnection, main: &str, ids: &[Uuid]) -> Result<()> {
    refresh_text(&mut *db, main, ids).await?;
    ready::refresh(db, ids).await
}
/// `title` and `search_text` for the admin UI.
async fn refresh_text(db: &mut PgConnection, main: &str, ids: &[Uuid]) -> Result<()> {
    sqlx::query!(
        "update product p set title = n.title, search_text = n.search
         from (select x.id,
                 coalesce((select t.name from product_translation t where t.product_id = x.id order by t.locale <> $2::text, t.locale limit 1), '') as title,
                 left(concat_ws(' ',
                    (select string_agg(t.name, ' ' order by t.locale) from product_translation t where t.product_id = x.id),
                    (select b.name from brand b where b.id = x.brand_id),
                    (select string_agg(v.sku, ' ' order by v.position) from variant v where v.product_id = x.id),
                    (select string_agg(c.value, ' ' order by c.kind) from variant v join variant_code c on c.variant_id = v.id where v.product_id = x.id)
                 ), 20000) as search
               from product x where x.id = any($1)) n
         where p.id = n.id and (p.title, p.search_text) is distinct from (n.title, n.search)",
        ids,
        main
    )
    .execute(db)
    .await?;
    Ok(())
}

pub const REFRESH: &str = "catalog.refresh";
/// Whose products: of a brand, of a category with everything inside, with an option or an attribute. Nothing means
/// the whole catalogue.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Whose {
    pub brand: Option<Uuid>,
    pub category: Option<Uuid>,
    pub uses: Option<Uuid>,
    /// Not more than `PORTION`.
    pub ids: Option<Vec<Uuid>>,
}
pub(crate) const PORTION: usize = 300;
/// The same in the background: a brand or a category has got another name, and products are found by it.
pub(crate) async fn refresh_later(ctx: &mut Ctx<'_>, whose: Whose) -> Result<()> {
    let payload = serde_json::to_value(&whose)?;
    let key = payload.to_string();
    let job = NewJob::new(REFRESH, payload);
    // A list is long for a key, and nobody asks for the same one twice.
    ctx.enqueue(if whose.ids.is_some() { job } else { job.unique(key) }).await.map(|_| ())
}
/// One portion of it. Repeating is harmless. Products are locked first: somebody may be saving one of them, and
/// what has been read before their commit would overwrite the new name with the old one.
pub struct RefreshPortion {
    pub whose: Whose,
    pub after: Option<Uuid>,
}
impl Command for RefreshPortion {
    /// Where to continue from.
    type Output = Option<Uuid>;
    const NAME: &'static str = "catalog.refresh";
    const PERMISSION: Permission = Permission::System;
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Option<Uuid>> {
        let ids = sqlx::query_scalar!(
            "select id from product where ($1::uuid is null or brand_id = $1) and ($2::uuid is null or id > $2)
               and ($6::uuid[] is null or id = any($6)) and ($4::uuid is null or id in (select pc.product_id from product_category pc join category c on c.id = pc.category_id where c.path @> array[$4]))
               and ($5::uuid is null or id in (select product_id from product_option where option_type_id = $5 union all select product_id from product_attribute where attribute_id = $5))
             order by id limit $3 for update",
            self.whose.brand,
            self.after,
            PORTION as i64,
            self.whose.category,
            self.whose.uses,
            self.whose.ids.as_deref()
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        let l = languages(&mut *ctx.db).await?;
        refresh(&mut *ctx.db, &l.main, &ids).await?;
        crate::search::refresh(&mut *ctx.db, &l.main, &ids).await?;
        Ok(if ids.len() == PORTION { ids.last().copied() } else { None })
    }
}

/// A product that does not exist yet: what a new one is compared with.
fn nothing(id: Uuid, tax_class_id: Uuid, now: Time) -> Product {
    Product {
        id,
        kind: "physical".into(),
        status: "draft".into(),
        brand_id: None,
        tax_class_id,
        min_qty: "1".into(),
        qty_step: "1".into(),
        max_qty: None,
        translations: BTreeMap::new(),
        addresses: BTreeMap::new(),
        stores: vec![],
        categories: vec![],
        media: vec![],
        videos: vec![],
        attributes: BTreeMap::new(),
        options: vec![],
        variants: vec![],
        relations: BTreeMap::new(),
        tags: BTreeMap::new(),
        created_at: now,
        updated_at: now,
        version: 1,
    }
}

/// What prices are rounded to: `0.01`, `0.5`, `1`, `10`.
pub(crate) fn price_step(field: &'static str, v: &str) -> Result<rust_decimal::Decimal> {
    let n = super::number(field, v, 6, 1_000_000)?;
    if n.is_zero() { Err(super::invalid("bad_number", field, "must be more than zero")) } else { Ok(n) }
}
