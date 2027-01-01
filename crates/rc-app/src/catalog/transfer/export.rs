//! Products into a file, portion by portion: a hundred thousand of them do not have to fit into memory.

use super::SEPARATOR;
use super::columns::{Column, guard, number_cell};
use super::refs::Refs;
use crate::access::{Permission, Scope, Who};
use crate::catalog::product::{AttributeValue, Product, ProductFilter, Variant, load, matching};
use crate::catalog::{Languages, languages, price};
use crate::error::{AppError, Result};
use crate::exec::App;
use crate::inventory::counted;
use bytes::Bytes;
use uuid::Uuid;

const PORTION: i64 = 500;

pub struct Export {
    app: App,
    filter: ProductFilter,
    delimiter: u8,
    languages: Languages,
    refs: Refs,
    columns: Vec<Column>,
    after: Option<Uuid>,
    started: bool,
    finished: bool,
}
impl Export {
    /// Excel splits by semicolons where a comma separates kopecks, and by commas elsewhere. Without `texts` the
    /// file has no descriptions, which take nine tenths of it.
    pub async fn new(app: &App, who: &Who, filter: ProductFilter, semicolon: bool, texts: bool) -> Result<Self> {
        app.authorize(who, Permission::CatalogRead, Scope::All, false).await?;
        let mut db = app.db.acquire().await?;
        let l = languages(&mut db).await?;
        let refs = Refs::load(&mut db, &l, true).await?;
        let mut c = vec![Column::Product, Column::Sku, Column::Kind, Column::Status, Column::Brand, Column::Categories, Column::Stores];
        c.extend(l.all.iter().cloned().map(Column::Name));
        c.extend(l.all.iter().cloned().map(Column::Address));
        c.extend(refs.options.iter().filter(|o| o.products > 0).map(|o| Column::Option(o.code.clone())));
        for currency in price::lists(&mut db).await?.into_keys() {
            c.push(Column::Price(currency.clone()));
            c.push(Column::OldPrice(currency));
        }
        // Whoever may not see it in the stock does not see it here either, and can bring the same file back.
        c.extend(who.actor.may(Permission::StockRead, Scope::All).then_some(Column::Stock));
        c.extend([Column::Weight, Column::Length, Column::Width, Column::Height]);
        let codes = sqlx::query_scalar!("select distinct kind from variant_code order by 1").fetch_all(&mut *db).await?;
        c.extend(codes.into_iter().map(Column::Code));
        for a in refs.attributes.iter().filter(|a| a.products > 0) {
            if a.kind == "text" {
                c.extend(l.all.iter().map(|x| Column::Attribute(a.code.clone(), Some(x.clone()))));
            } else {
                c.push(Column::Attribute(a.code.clone(), None));
            }
        }
        for x in l.all.iter().filter(|_| texts) {
            let x = || x.clone();
            c.extend([Column::Summary(x()), Column::Description(x()), Column::MetaTitle(x()), Column::MetaDescription(x())]);
        }
        let delimiter = if semicolon { b';' } else { b',' };
        Ok(Export { app: app.clone(), filter, delimiter, languages: l, refs, columns: c, after: None, started: false, finished: false })
    }

    /// `None` when there is nothing more.
    pub async fn next(&mut self) -> Result<Option<Bytes>> {
        if self.finished {
            return Ok(None);
        }
        let mut db = self.app.db.acquire().await?;
        let ids = matching(&mut db, &self.filter, self.after, PORTION).await?;
        self.after = ids.last().copied();
        self.finished = (ids.len() as i64) < PORTION;
        let mut out = Vec::new();
        if !self.started {
            // Without this mark Excel takes the text for an old Windows encoding.
            out.extend_from_slice("\u{feff}".as_bytes());
        }
        let mut csv = csv::WriterBuilder::new().delimiter(self.delimiter).from_writer(out);
        if !self.started {
            self.started = true;
            csv.write_record(self.columns.iter().map(ToString::to_string)).map_err(AppError::internal)?;
        }
        let stock = counted(&mut db, &ids).await?;
        for p in load(&mut db, &ids).await? {
            for (n, v) in p.variants.iter().enumerate() {
                let there = stock.get(&v.id).map(|n| number_cell(n)).unwrap_or_default();
                let cells = self.columns.iter().map(|c| if *c == Column::Stock { there.clone() } else { self.cell(c, &p, v, n == 0) });
                csv.write_record(cells).map_err(AppError::internal)?;
            }
        }
        Ok(Some(csv.into_inner().map_err(|e| AppError::internal(e.to_string()))?.into()))
    }

    /// What belongs to the whole product is written once, in its first line.
    fn cell(&self, c: &Column, p: &Product, v: &Variant, first: bool) -> String {
        let l = &self.languages;
        let text = |locale: &str, f: fn(&crate::catalog::product::ProductText) -> &String| {
            p.translations.get(locale).filter(|_| first).map(|t| guard(f(t))).unwrap_or_default()
        };
        let list = |all: Vec<&str>| all.join(&format!("{SEPARATOR} "));
        match c {
            Column::Product => p.id.to_string(),
            Column::Sku => guard(&v.sku),
            Column::Kind if first => p.kind.clone(),
            Column::Status if first => p.status.clone(),
            Column::Brand if first => p.brand_id.map(|b| guard(self.refs.brand_name(b))).unwrap_or_default(),
            Column::Categories if first => guard(&list(p.categories.iter().map(|c| self.refs.category_text(*c)).collect())),
            Column::Stores if first => {
                list(self.refs.stores.iter().filter(|(_, id)| p.stores.contains(id)).map(|(code, _)| code.as_str()).collect())
            }
            Column::Name(x) => text(x, |t| &t.name),
            Column::Summary(x) => text(x, |t| &t.summary),
            Column::Description(x) => text(x, |t| &t.description_html),
            Column::MetaTitle(x) => text(x, |t| &t.meta_title),
            Column::MetaDescription(x) => text(x, |t| &t.meta_description),
            Column::Address(x) if first => p.addresses.get(x).map(|a| guard(a)).unwrap_or_default(),
            Column::Option(code) => {
                let Some(o) = self.refs.options.iter().find(|o| o.code == *code) else { return String::new() };
                let value = o.values.iter().find(|x| v.values.contains(&x.id));
                value.map(|x| guard(Refs::short(l, o.values.iter().map(|v| (&v.code[..], &v.label)), &x.code))).unwrap_or_default()
            }
            Column::Price(x) => v.prices.get(x).map(|p| number_cell(&p.amount)).unwrap_or_default(),
            Column::OldPrice(x) => v.prices.get(x).and_then(|p| p.compare_at.as_deref()).map(number_cell).unwrap_or_default(),
            Column::Weight => v.weight_g.as_deref().map(number_cell).unwrap_or_default(),
            Column::Length => v.length_mm.as_deref().map(number_cell).unwrap_or_default(),
            Column::Width => v.width_mm.as_deref().map(number_cell).unwrap_or_default(),
            Column::Height => v.height_mm.as_deref().map(number_cell).unwrap_or_default(),
            Column::Code(k) => v.codes.get(k).map(|x| guard(x)).unwrap_or_default(),
            Column::Attribute(code, locale) if first => {
                let Some(a) = self.refs.attributes.iter().find(|a| a.code == *code) else { return String::new() };
                match (p.attributes.get(&a.id), locale) {
                    (Some(AttributeValue::Text(t)), Some(x)) => t.get(x).map(|t| guard(t)).unwrap_or_default(),
                    (Some(AttributeValue::Number(n)), _) => number_cell(n),
                    (Some(AttributeValue::Date(d)), _) => d.clone(),
                    (Some(AttributeValue::Bool(b)), _) => b.to_string(),
                    (Some(AttributeValue::Enum(ids)), _) => {
                        let all = a.choices.iter().map(|c| (&c.code[..], &c.label));
                        let own = a.choices.iter().filter(|c| ids.contains(&c.id));
                        guard(&list(own.map(|c| Refs::short(l, all.clone(), &c.code)).collect()))
                    }
                    _ => String::new(),
                }
            }
            _ => String::new(),
        }
    }
}
