//! Things that cells name in words: brands, categories, options, attributes, stores. What is not known yet
//! is created on the way, except for attributes and options themselves: they have types, and a spreadsheet
//! does not say which.

use super::{LEVEL, SEPARATOR};
use crate::catalog::attribute::{self, Attribute};
use crate::catalog::brand::{BrandChanges, SaveBrand};
use crate::catalog::category::{self, CategoryChanges, CategoryText};
use crate::catalog::option::{self, OptionType};
use crate::catalog::{Labels, Languages, called, invalid};
use crate::error::{AppError, Result};
use crate::exec::{Command, Ctx};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub struct Refs {
    pub brands: HashMap<String, Uuid>,
    brand_names: HashMap<Uuid, String>,
    /// Lowercase names from the root.
    categories: HashMap<Vec<String>, Uuid>,
    category_paths: HashMap<Uuid, String>,
    pub stores: BTreeMap<String, Uuid>,
    pub options: Vec<OptionType>,
    pub attributes: Vec<Attribute>,
}

pub fn split(cell: &str) -> impl Iterator<Item = &str> {
    cell.split(SEPARATOR).map(str::trim).filter(|p| !p.is_empty())
}

impl Refs {
    /// `count`: with the numbers of products.
    pub async fn load(db: &mut PgConnection, l: &Languages, count: bool) -> Result<Self> {
        let brands = sqlx::query!("select id, name from brand").fetch_all(&mut *db).await?;
        let rows = sqlx::query!(
            "select c.id, c.parent_id,
                    (select name from category_translation t where t.category_id = c.id order by t.locale <> $1::text, t.locale limit 1) as \"name!\"
             from category c order by cardinality(c.path), c.position, c.id",
            l.main
        )
        .fetch_all(&mut *db)
        .await?;
        let mut names: HashMap<Uuid, Vec<String>> = HashMap::new();
        let (mut categories, mut category_paths) = (HashMap::new(), HashMap::new());
        for c in rows {
            let mut path = c.parent_id.and_then(|p| names.get(&p).cloned()).unwrap_or_default();
            path.push(c.name);
            let key = path.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>();
            let clear = !path.iter().any(|n| n.contains([SEPARATOR, '>']) || n.starts_with('#'));
            // Of two equal paths the first one wins, and the other is known only by its id.
            let text = if clear && !categories.contains_key(&key) { path.join(&format!(" {LEVEL} ")) } else { format!("#{}", c.id) };
            category_paths.insert(c.id, text);
            categories.entry(key).or_insert(c.id);
            names.insert(c.id, path);
        }
        let stores = sqlx::query!("select id, code from store order by code").fetch_all(&mut *db).await?;
        Ok(Refs {
            brands: brands.iter().map(|b| (b.name.to_lowercase(), b.id)).collect(),
            brand_names: brands.into_iter().map(|b| (b.id, b.name)).collect(),
            categories,
            category_paths,
            stores: stores.into_iter().map(|s| (s.code, s.id)).collect(),
            options: option::load(&mut *db, None, count).await?,
            attributes: attribute::load(db, None, count).await?,
        })
    }

    // ---------- Into words ----------

    pub fn brand_name(&self, id: Uuid) -> &str {
        self.brand_names.get(&id).map_or("", String::as_str)
    }
    pub fn category_text(&self, id: Uuid) -> &str {
        self.category_paths.get(&id).map_or("", String::as_str)
    }
    /// A label if it points to exactly one of them, or else a code.
    pub fn short<'a>(l: &Languages, all: impl Iterator<Item = (&'a str, &'a Labels)> + Clone, code: &'a str) -> &'a str {
        let Some((_, labels)) = all.clone().find(|a| a.0 == code) else { return code };
        let (_, text) = l.pick(labels);
        let others = all.filter(|(c, x)| *c != code && called(c, x, text)).count();
        if others == 0 && !text.contains(SEPARATOR) && text != super::REMOVE { text } else { code }
    }

    // ---------- Out of words ----------

    pub async fn brand(&mut self, ctx: &mut Ctx<'_>, name: &str) -> Result<Uuid> {
        if let Some(id) = self.brands.get(&name.to_lowercase()) {
            return Ok(*id);
        }
        let id =
            SaveBrand { changes: BrandChanges { name: Some(name.into()), ..Default::default() }, ..Default::default() }.run(ctx).await?;
        self.brands.insert(name.to_lowercase(), id);
        Ok(id)
    }

    /// `Одяг > Футболки`, or `#` and an id.
    pub async fn category(&mut self, ctx: &mut Ctx<'_>, l: &Languages, text: &str) -> Result<Uuid> {
        if let Some(id) = text.strip_prefix('#') {
            let id = id.parse().ok().filter(|id| self.category_paths.contains_key(id));
            return id.ok_or_else(|| invalid("unknown_category", "categories", format!("no category {text}")));
        }
        let names: Vec<&str> = text.split(LEVEL).map(str::trim).filter(|n| !n.is_empty()).collect();
        let mut parent = None;
        for n in 1..=names.len() {
            let key: Vec<String> = names[..n].iter().map(|x| x.to_lowercase()).collect();
            let id = match self.categories.get(&key) {
                Some(id) => *id,
                None => {
                    category::lock_tree(&mut *ctx.db).await?;
                    let name = CategoryText { name: names[n - 1].into(), ..Default::default() };
                    let changes = CategoryChanges { translations: Some([(l.main.clone(), Some(name))].into()), ..Default::default() };
                    let id = category::create(ctx, l, parent, &changes).await?;
                    self.categories.insert(key, id);
                    self.category_paths.insert(id, names[..n].join(" > "));
                    id
                }
            };
            parent = Some(id);
        }
        parent.ok_or_else(|| invalid("unknown_category", "categories", "empty name"))
    }

    /// A value of an option by its code or label.
    pub async fn value(&mut self, ctx: &mut Ctx<'_>, l: &Languages, option: &str, text: &str) -> Result<(Uuid, Uuid)> {
        let o = self.options.iter_mut().find(|o| o.code == option);
        let o = o.ok_or_else(|| invalid("unknown_option", format!("option:{option}"), "no such option"))?;
        // A code is exact, while two values may have the same label in different languages.
        let find = |o: &OptionType| {
            let by_code = o.values.iter().find(|v| v.code == text.to_lowercase());
            by_code.or_else(|| o.values.iter().find(|v| called(&v.code, &v.label, text))).map(|v| v.id)
        };
        if let Some(v) = find(o) {
            return Ok((o.id, v));
        }
        let (v, _) = option::add_value(ctx, l, o.id, text).await?;
        let id = v.id;
        o.values.push(v);
        Ok((o.id, id))
    }

    /// Choices of an attribute by their codes or labels.
    pub async fn choices(&mut self, ctx: &mut Ctx<'_>, l: &Languages, attribute: Uuid, cell: &str) -> Result<Vec<Uuid>> {
        let a = self.attributes.iter_mut().find(|a| a.id == attribute).ok_or(AppError::NotFound("attribute"))?;
        let mut out = Vec::new();
        for text in split(cell) {
            let by_code = a.choices.iter().find(|c| c.code == text.to_lowercase());
            let known = by_code.or_else(|| a.choices.iter().find(|c| called(&c.code, &c.label, text))).map(|c| c.id);
            let id = match known {
                Some(id) => id,
                None => {
                    let (c, _) = attribute::add_choice(ctx, l, attribute, text).await?;
                    a.choices.push(c);
                    a.choices[a.choices.len() - 1].id
                }
            };
            if !out.contains(&id) {
                out.push(id);
            }
        }
        Ok(out)
    }
}
