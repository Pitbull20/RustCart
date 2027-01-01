//! Lines that have been checked → products.

use super::explain;
use crate::access::{Permission, Scope};
use crate::catalog::price::PriceView;
use crate::catalog::product::{
    self, AttributeValue, Outcome, Product, ProductChanges, ProductText, VariantInput, each_apart, finish, load,
};
use crate::catalog::transfer::columns::{Cells, Column, plain_number};
use crate::catalog::transfer::refs::{Refs, split};
use crate::catalog::{Labels, Languages, invalid, languages};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx};
use crate::inventory::{self, Reason, StockChange};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Products in one transaction.
const PORTION: usize = 100;
/// Not less than variants that one product may have.
const ROWS_AT_ONCE: i64 = 1000;

/// Which of the lines is being read, so that an error is shown where it is and not at the first line of the product.
#[derive(Default)]
struct Place {
    line: usize,
    of_variants: Vec<usize>,
    /// How many there are of a variant with this number.
    stock: Vec<(usize, String)>,
}
impl Place {
    fn of(&self, e: &AppError) -> usize {
        let AppError::Invalid { field: Some(f), .. } = e else { return self.line };
        let variant = f.strip_prefix("variants.").and_then(|f| f.split('.').next()?.parse::<usize>().ok());
        variant.and_then(|n| self.of_variants.get(n).copied()).unwrap_or(self.line)
    }
}

/// All lines about one product.
struct Item {
    product: Option<Product>,
    lines: Vec<(i32, Cells)>,
    /// Some of the lines are joined by `product`, so there may be more of them in the next portions.
    joined: bool,
}

pub struct ImportPortion {
    pub run: Uuid,
}
impl Command for ImportPortion {
    type Output = ();
    const NAME: &'static str = "import.portion";
    const PERMISSION: Permission = Permission::System;
    // Every changed product has a record of its own.
    const AUDIT: bool = false;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let Some(from) = sqlx::query_scalar!("select position from import_run where id = $1 and state = 'running' for update", self.run)
            .fetch_optional(&mut *ctx.db)
            .await?
        else {
            return Ok(());
        };
        let mut rows = sqlx::query!(
            "select line, item, data from import_row where run_id = $1 and line > $2 order by line limit $3",
            self.run,
            from,
            ROWS_AT_ONCE
        )
        .fetch_all(&mut *ctx.db)
        .await?;
        // A product must not be cut in half: the last one may go on beyond what has been read.
        let mut items = 0;
        let mut cut = rows.len();
        for n in 0..rows.len() {
            if n == 0 || rows[n].item != rows[n - 1].item {
                items += 1;
                if items > PORTION || (rows.len() as i64 == ROWS_AT_ONCE && n > 0 && rows[n..].iter().all(|r| r.item == rows[n].item)) {
                    cut = n;
                    break;
                }
            }
        }
        rows.truncate(cut);
        let Some(last) = rows.last().map(|r| r.line) else {
            sqlx::query!("update import_run set state = 'done', finished_at = $2 where id = $1", self.run, ctx.now)
                .execute(&mut *ctx.db)
                .await?;
            return Ok(());
        };
        let seen = rows.len() as i32;
        // A product with a mistake in one line is not applied at all. Half of it would be worse than nothing: the
        // corrected line, sent alone, would make a second product.
        let names: Vec<String> = rows.iter().map(|r| r.item.clone()).collect();
        let spoiled: HashSet<String> = sqlx::query_scalar!(
            "select distinct item from import_row where run_id = $1 and item = any($2) and error is not null",
            self.run,
            &names
        )
        .fetch_all(&mut *ctx.db)
        .await?
        .into_iter()
        .collect();
        let (left, good): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| spoiled.contains(&r.item));
        fail(ctx, self.run, &left.iter().map(|r| r.line).collect::<Vec<_>>(), neighbour()).await?;
        let good = good.into_iter().map(|r| Ok((r.line, r.item, serde_json::from_value::<Cells>(r.data)?)));
        let items = gather(ctx, self.run, good.collect::<Result<_>>()?).await?;
        let done = apply(ctx, self.run, items).await?;
        let count = |o: Outcome| done.iter().filter(|d| **d == o).count() as i32;
        sqlx::query!(
            "update import_run set position = $2, created = created + $3, updated = updated + $4, unchanged = unchanged + $5,
                processed = processed + $6 where id = $1",
            self.run,
            last,
            count(Outcome::Created),
            count(Outcome::Updated),
            count(Outcome::Unchanged),
            seen
        )
        .execute(&mut *ctx.db)
        .await?;
        super::next(ctx, self.run).await
    }
}

fn neighbour() -> Value {
    json!({ "code": "neighbour_failed", "column": "", "detail": "another line of this product has an error" })
}
/// Lines that already have an error keep it.
async fn fail(ctx: &mut Ctx<'_>, run: Uuid, lines: &[i32], why: Value) -> Result<()> {
    let n = sqlx::query!("update import_row set error = $3 where run_id = $1 and line = any($2) and error is null", run, lines, why)
        .execute(&mut *ctx.db)
        .await?;
    sqlx::query!("update import_run set failed = failed + $2 where id = $1", run, n.rows_affected() as i32).execute(&mut *ctx.db).await?;
    Ok(())
}

/// Finds which products the lines are about. Lines that lead to one product become one item even if they are
/// apart: a file with prices has a line for every variant and nothing that joins them.
async fn gather(ctx: &mut Ctx<'_>, run: Uuid, lines: Vec<(i32, String, Cells)>) -> Result<Vec<Item>> {
    let skus: Vec<String> = lines.iter().filter_map(|l| l.2.get(&Column::Sku)).map(|s| s.to_lowercase()).collect();
    let ids: Vec<Uuid> = lines.iter().filter_map(|l| l.1.strip_prefix("p:")?.parse().ok()).collect();
    let by_sku: HashMap<String, Uuid> =
        sqlx::query!("select lower(sku) as \"sku!\", product_id from variant where lower(sku) = any($1)", &skus)
            .fetch_all(&mut *ctx.db)
            .await?
            .into_iter()
            .map(|r| (r.sku, r.product_id))
            .collect();
    let there = sqlx::query_scalar!("select id from product where id = any($1)", &ids).fetch_all(&mut *ctx.db).await?;

    // A product of the item, if any of its lines says which. Lines of one product may be far from each other, and
    // the first of them have made it in another portion.
    let names: Vec<String> = lines.iter().map(|l| l.1.clone()).collect();
    let mut known: HashMap<String, Uuid> = sqlx::query!(
        "select distinct r.item, r.product_id as \"id!\" from import_row r join product p on p.id = r.product_id
         where r.run_id = $1 and r.item = any($2)",
        run,
        &names
    )
    .fetch_all(&mut *ctx.db)
    .await?
    .into_iter()
    .map(|r| (r.item, r.id))
    .collect();
    for (_, item, cells) in &lines {
        let own = item.strip_prefix("p:").and_then(|i| i.parse().ok()).filter(|id| there.contains(id));
        let found = own.or_else(|| cells.get(&Column::Sku).and_then(|s| by_sku.get(&s.to_lowercase())).copied());
        if let Some(id) = found {
            known.entry(item.clone()).or_insert(id);
        }
    }
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<(i32, Cells)>> = HashMap::new();
    let mut joined: HashSet<String> = HashSet::new();
    for (line, item, cells) in lines {
        let has_name = item.starts_with("p:");
        let key = known.get(&item).map_or(item, ToString::to_string);
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        if has_name {
            joined.insert(key.clone());
        }
        groups.entry(key).or_default().push((line, cells));
    }
    let mut ids: Vec<Uuid> = known.into_values().collect();
    ids.sort_unstable();
    ids.dedup();
    sqlx::query!("select id from product where id = any($1) order by id for update", &ids).fetch_all(&mut *ctx.db).await?;
    let mut products: HashMap<Uuid, Product> = load(&mut *ctx.db, &ids).await?.into_iter().map(|p| (p.id, p)).collect();
    Ok(order
        .into_iter()
        .map(|key| Item {
            product: key.parse().ok().and_then(|id: Uuid| products.remove(&id)),
            lines: groups.remove(&key).unwrap_or_default(),
            joined: joined.contains(&key),
        })
        .collect())
}

async fn apply(ctx: &mut Ctx<'_>, run: Uuid, items: Vec<Item>) -> Result<Vec<Outcome>> {
    let l = languages(&mut *ctx.db).await?;
    let mut refs = Refs::load(&mut *ctx.db, &l, false).await?;
    let (mut written, mut new, mut restocked) = (Vec::new(), Vec::new(), Vec::new());
    for item in items {
        let lines: Vec<i32> = item.lines.iter().map(|x| x.0).collect();
        let mut place = Place::default();
        let done = each_apart(ctx, async |ctx| {
            let old = match &item.product {
                Some(p) => p.clone(),
                None => product::new_product(ctx).await?,
            };
            let changes = changes(ctx, &l, &mut refs, item.product.as_ref(), &item.lines, &mut place).await?;
            product::write(ctx, &l, &old, &changes).await?;
            let restocked = count(ctx, old.id, &mut place).await?;
            Ok((old, restocked))
        })
        .await?;
        match done {
            Ok((p, changed)) => {
                restocked.push(changed);
                if item.product.is_none() {
                    new.push(p.id);
                }
                if item.joined {
                    sqlx::query!("update import_row set product_id = $3 where run_id = $1 and line = any($2)", run, &lines, p.id)
                        .execute(&mut *ctx.db)
                        .await?;
                }
                written.push(p);
            }
            Err(e) => {
                fail(ctx, run, &[lines[place.of(&e)]], name_attribute(explain(&e), &refs)).await?;
                fail(ctx, run, &lines, neighbour()).await?;
                // Brands and categories that this product had brought with it are gone together with it.
                refs = Refs::load(&mut *ctx.db, &l, false).await?;
            }
        }
    }
    let done = finish(ctx, &l, &written, &new).await?;
    let told = |(o, restocked)| if restocked && o == Outcome::Unchanged { Outcome::Updated } else { o };
    Ok(done.into_iter().zip(restocked).map(told).collect())
}
/// Writes how many there are, after the variants themselves. Nobody has seen the numbers that a file replaces, so there
/// is nothing to compare them with.
async fn count(ctx: &mut Ctx<'_>, product: Uuid, place: &mut Place) -> Result<bool> {
    if place.stock.is_empty() {
        return Ok(false);
    }
    let kind = sqlx::query_scalar!("select kind from product where id = $1", product).fetch_one(&mut *ctx.db).await?;
    if kind != "physical" {
        // Other programs write a zero next to services and files too. It means nothing there.
        return Ok(false);
    }
    let ids =
        sqlx::query_scalar!("select id from variant where product_id = $1 order by position, id", product).fetch_all(&mut *ctx.db).await?;
    let mut changed = false;
    for (at, cell) in std::mem::take(&mut place.stock) {
        place.line = place.of_variants.get(at).copied().unwrap_or_default();
        let Some(id) = ids.get(at) else { continue };
        // A dash in the cell: do not count them any more.
        let change = StockChange { on_hand: Some(cell).filter(|c| !c.is_empty()), reason: Reason::Import, ..Default::default() };
        changed |= inventory::set(ctx, *id, &change)
            .await
            .map_err(|e| match e {
                AppError::Invalid { code, detail, .. } => invalid(code, "stock", detail),
                e => e,
            })?
            .1;
    }
    Ok(changed)
}

/// A person knows the attribute by its column, not by its id.
fn name_attribute(mut why: Value, refs: &Refs) -> Value {
    let column = why["column"].as_str().unwrap_or_default();
    let named = refs
        .attributes
        .iter()
        .find_map(|a| Some(column.strip_prefix("attributes.")?.replace(&a.id.to_string(), &a.code)).filter(|x| !column.ends_with(x)));
    if let Some(n) = named {
        why["column"] = format!("attribute:{}", n.replace('.', ":")).into();
    }
    why
}

/// Cells of all lines of the product → what has to change in it.
async fn changes(
    ctx: &mut Ctx<'_>,
    l: &Languages,
    refs: &mut Refs,
    old: Option<&Product>,
    lines: &[(i32, Cells)],
    place: &mut Place,
) -> Result<ProductChanges> {
    let mut c = ProductChanges::default();
    let mut texts: BTreeMap<String, ProductText> = old.map(|p| p.translations.clone()).unwrap_or_default();
    let mut touched: HashSet<String> = HashSet::new();
    let mut attributes: BTreeMap<Uuid, Option<AttributeValue>> = BTreeMap::new();
    // What belongs to the whole product is taken from the first line that says it.
    let mut whole: BTreeMap<&Column, (usize, &str)> = BTreeMap::new();
    for (n, (_, cells)) in lines.iter().enumerate() {
        for (column, v) in cells {
            whole.entry(column).or_insert((n, v));
        }
    }
    for (column, (n, v)) in whole {
        place.line = n;
        let some = Some(v.to_string()).filter(|v| !v.is_empty());
        let mut text = |locale: &String, f: fn(&mut ProductText) -> &mut String| {
            *f(texts.entry(locale.clone()).or_default()) = v.to_string();
            touched.insert(locale.clone());
        };
        match column {
            Column::Kind => c.kind = some,
            Column::Status => c.status = some,
            Column::Brand => {
                c.brand_id = Some(match some {
                    Some(b) => Some(refs.brand(ctx, &b).await?),
                    None => None,
                });
            }
            Column::Categories => {
                let mut ids = Vec::new();
                for t in split(v) {
                    let id = refs.category(ctx, l, t).await?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                c.categories = Some(ids);
            }
            Column::Stores => {
                let find = |s: &str| {
                    refs.stores.get(&s.to_lowercase()).copied().ok_or_else(|| invalid("unknown_store", "stores", format!("no store {s}")))
                };
                c.stores = Some(split(v).map(find).collect::<Result<_>>()?);
            }
            Column::Name(x) => text(x, |t| &mut t.name),
            Column::Summary(x) => text(x, |t| &mut t.summary),
            Column::Description(x) => text(x, |t| &mut t.description_html),
            Column::MetaTitle(x) => text(x, |t| &mut t.meta_title),
            Column::MetaDescription(x) => text(x, |t| &mut t.meta_description),
            // Without an address in the file or with a dash in it, the shop makes one.
            Column::Address(x) => _ = c.addresses.get_or_insert_default().insert(x.clone(), some),
            Column::Attribute(code, locale) => {
                let a = refs.attributes.iter().find(|a| a.code == *code);
                let a = a.ok_or_else(|| invalid("unknown_attribute", column.to_string(), "no such attribute"))?;
                let (id, kind) = (a.id, a.kind.clone());
                let value = match (kind.as_str(), some) {
                    ("text", v) => {
                        let before = attributes.get(&id).cloned().flatten().or_else(|| old.and_then(|p| p.attributes.get(&id)).cloned());
                        let mut t = if let Some(AttributeValue::Text(t)) = before { t } else { Labels::new() };
                        t.insert(locale.clone().unwrap_or_else(|| l.main.clone()), v.unwrap_or_default());
                        t.retain(|_, v| !v.is_empty());
                        (!t.is_empty()).then_some(AttributeValue::Text(t))
                    }
                    (_, None) => None,
                    ("number", Some(v)) => {
                        Some(AttributeValue::Number(plain_number(&v).map_err(|e| invalid("bad_number", column.to_string(), e))?))
                    }
                    ("date", Some(v)) => Some(AttributeValue::Date(v)),
                    ("bool", Some(v)) => match v.to_lowercase().as_str() {
                        "true" | "1" | "yes" | "так" | "+" => Some(AttributeValue::Bool(true)),
                        "false" | "0" | "no" | "ні" => Some(AttributeValue::Bool(false)),
                        _ => return Err(invalid("bad_value", column.to_string(), "yes or no")),
                    },
                    (_, Some(v)) => Some(AttributeValue::Enum(refs.choices(ctx, l, id, &v).await?)),
                };
                attributes.insert(id, value);
            }
            // The rest belongs to variants.
            _ => {}
        }
    }
    // Removing the name removes the language. A text without a name is a mistake, and saving will say so.
    let unnamed = |x: &String| lines.iter().any(|(_, cells)| cells.get(&Column::Name(x.clone())).is_some_and(String::is_empty));
    let mut translations = BTreeMap::new();
    for x in touched {
        let t = texts.remove(&x).filter(|_| !unnamed(&x));
        translations.insert(x, t);
    }
    c.translations = Some(translations);
    c.attributes = Some(attributes);
    if old.is_none() && c.stores.is_none() {
        c.stores = Some(refs.stores.values().copied().collect());
    }
    variants(ctx, l, refs, old, lines, place, &mut c).await?;
    place.line = 0;
    Ok(c)
}

async fn variants(
    ctx: &mut Ctx<'_>,
    l: &Languages,
    refs: &mut Refs,
    old: Option<&Product>,
    lines: &[(i32, Cells)],
    place: &mut Place,
    c: &mut ProductChanges,
) -> Result<()> {
    let mut options: Vec<Uuid> = old.map(|p| p.options.clone()).unwrap_or_default();
    let mut all: Vec<VariantInput> = old.into_iter().flat_map(|p| p.variants.iter().cloned().map(Into::into)).collect();
    place.of_variants = vec![0; all.len()];
    for (n, (_, cells)) in lines.iter().enumerate() {
        place.line = n;
        let mut values: Vec<(Uuid, Uuid)> = Vec::new();
        for (column, v) in cells {
            if let Column::Option(code) = column
                && !v.is_empty()
            {
                let (option, value) = refs.value(ctx, l, code, v).await?;
                if !options.contains(&option) {
                    options.push(option);
                }
                values.push((option, value));
            }
        }
        let sku = cells.get(&Column::Sku).filter(|s| !s.is_empty());
        let ids: Vec<Uuid> = values.iter().map(|v| v.1).collect();
        let by_sku = |v: &VariantInput| {
            sku.is_some_and(|s| v.sku.as_ref().is_some_and(|x| x.eq_ignore_ascii_case(s) || x.to_lowercase() == s.to_lowercase()))
        };
        let by_values = |v: &VariantInput| sku.is_none() && v.values.len() == ids.len() && ids.iter().all(|i| v.values.contains(i));
        // Neither a SKU nor options: the line is about the product as a whole, or it is not clear what about.
        if sku.is_none() && ids.is_empty() && (n > 0 || all.len() > 1) {
            if cells.keys().any(Column::is_of_variant) {
                return Err(invalid("which_variant", "sku", "there are several variants: write a SKU or options"));
            }
            continue;
        }
        let at = match all.iter().position(|v| by_sku(v) || by_values(v)) {
            Some(n) => n,
            None => {
                all.push(VariantInput { sku: sku.cloned(), ..Default::default() });
                place.of_variants.push(n);
                all.len() - 1
            }
        };
        place.of_variants[at] = n;
        let v = &mut all[at];
        for (option, value) in values {
            // One value of an option instead of another.
            let of_option: Vec<Uuid> =
                refs.options.iter().find(|o| o.id == option).map(|o| o.values.iter().map(|x| x.id).collect()).unwrap_or_default();
            v.values.retain(|x| !of_option.contains(x));
            v.values.push(value);
        }
        for (column, cell) in cells {
            let some = Some(cell.clone()).filter(|c| !c.is_empty());
            match column {
                Column::Weight => v.weight_g = some,
                Column::Length => v.length_mm = some,
                Column::Width => v.width_mm = some,
                Column::Height => v.height_mm = some,
                Column::Stock => place.stock.push((at, cell.clone())),
                Column::Code(k) => _ = v.codes.insert(k.clone(), cell.clone()),
                Column::Price(x) => match some {
                    Some(amount) => {
                        v.prices.entry(x.clone()).or_insert_with(|| PriceView { amount: "0".into(), compare_at: None }).amount = amount
                    }
                    None => _ = v.prices.remove(x),
                },
                _ => {}
            }
        }
        // After all prices: an old price means nothing without a new one.
        for (column, cell) in cells {
            if let Column::OldPrice(x) = column {
                match v.prices.get_mut(x) {
                    Some(p) => p.compare_at = Some(cell.clone()).filter(|c| !c.is_empty()),
                    None if cell.is_empty() => {}
                    None => return Err(invalid("required", format!("price:{x}"), "an old price needs a price")),
                }
            }
        }
        // A price that has reached the old one makes it meaningless, unless the file says otherwise.
        for (x, p) in &mut v.prices {
            let higher = |c: &String| c.parse::<rust_decimal::Decimal>().ok() > p.amount.parse().ok();
            if !cells.contains_key(&Column::OldPrice(x.clone())) && p.compare_at.as_ref().is_some_and(|c| !higher(c)) {
                p.compare_at = None;
            }
        }
    }
    c.options = Some(options);
    c.variants = Some(all);
    Ok(())
}
