//! Products into words.

use crate::error::Result;
use rc_domain::words::{Word, by_ear, words};
use serde::Deserialize;
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

/// Where a word stands. PostgreSQL knows four such places.
#[derive(Clone, Copy)]
enum Place {
    Name,
    Code,
    Around,
    Summary,
}
impl Place {
    fn letter(self) -> char {
        match self {
            Place::Name => 'A',
            Place::Code => 'B',
            Place::Around => 'C',
            Place::Summary => 'D',
        }
    }
}

/// What is said about a product, in one language.
#[derive(Deserialize)]
struct Said {
    name: String,
    summary: String,
    /// SKUs, barcodes, the brand.
    codes: Vec<String>,
    /// Names of categories with everything above them, of options and attributes, tags.
    around: Vec<String>,
}

/// The document of PostgreSQL: `'чохл':1A 'силікон':2A`.
#[derive(Default)]
struct Document {
    text: String,
    at: u16,
}
impl Document {
    fn add(&mut self, all: &[Word], place: Place) {
        // PostgreSQL counts places up to 16383, and nobody looks that far. It also refuses the whole document because of
        // one empty word.
        for w in all.iter().filter(|w| !w.stem.is_empty()).take(2000) {
            self.at = (self.at + 1).min(16_000);
            self.text.push_str(&format!("'{}':{}{} ", w.stem.replace('\\', "").replace('\'', "''"), self.at, place.letter()));
        }
    }
}

/// Makes everything anew for these products.
pub(crate) async fn refresh(db: &mut PgConnection, main: &str, ids: &[Uuid]) -> Result<()> {
    let rows = sqlx::query!(
        "select t.product_id, t.locale as \"locale: String\", jsonb_build_object('name', t.name, 'summary', t.summary,
            'codes', (select coalesce(jsonb_agg(x), '[]') from (
                 select sku as x from variant where product_id = t.product_id and status = 'active'
                 union all select c.value from variant v join variant_code c on c.variant_id = v.id where v.product_id = t.product_id and v.status = 'active'
                 union all select b.name from product p join brand b on b.id = p.brand_id where p.id = t.product_id) c),
            'around', (select coalesce(jsonb_agg(x), '[]') from (
                 select n.name as x from product_category pc join category c on c.id = pc.category_id
                   join category_translation n on n.category_id = any(c.path) and n.locale = t.locale where pc.product_id = t.product_id
                        and not exists (select from category h where h.id = any(c.path) and h.status = 'hidden')
                 union all select coalesce(l.label->>t.locale, l.label->>$2::text) from (
                     select o.label from product_attribute a join attribute_choice o on o.id = a.choice_id where a.product_id = t.product_id
                     union all select distinct o.label from variant_option_value a join variant v on v.id = a.variant_id and v.status = 'active'
                       join option_value o on o.id = a.option_value_id where a.product_id = t.product_id) l
                 union all select g.tag from product_tag g where g.product_id = t.product_id and g.locale = t.locale
                 union all select a.value_text from product_attribute a where a.product_id = t.product_id and a.locale = t.locale
                 union all select trim_scale(a.value_number)::text || ' ' || d.unit from product_attribute a join attribute d on d.id = a.attribute_id
                   where a.product_id = t.product_id and a.value_number is not null) s where x is not null)) as \"said!\"
         from product_translation t where t.product_id = any($1)",
        ids,
        main
    )
    .fetch_all(&mut *db)
    .await?;
    let (mut products, mut locales, mut documents) = (Vec::new(), Vec::new(), Vec::new());
    let mut known: BTreeMap<(String, String), String> = BTreeMap::new();
    for r in rows {
        let said: Said = serde_json::from_value(r.said)?;
        let mut d = Document::default();
        let mut add = |text: &str, place| {
            let all = words(text, &r.locale);
            d.add(&all, place);
            // Numbers are looked for as they are.
            let named = all.into_iter().filter(|w| !w.is_number());
            known.extend(named.map(|w| ((r.locale.clone(), w.text), w.stem)));
        };
        add(&said.name, Place::Name);
        said.codes.iter().for_each(|c| add(c, Place::Code));
        // Categories of one product share their upper levels.
        let mut seen = HashSet::new();
        said.around.iter().filter(|x| seen.insert(x.as_str())).for_each(|x| add(x, Place::Around));
        add(&said.summary, Place::Summary);
        products.push(r.product_id);
        locales.push(r.locale);
        documents.push(d.text);
    }
    sqlx::query!(
        "with want as (select x.p, l, w::tsvector as w, p.version from unnest($1::uuid[], $2::text[], $3::text[]) x(p, l, w) join product p on p.id = x.p),
              gone as (delete from product_words s where s.product_id = any($4) and not exists (select from want where p = s.product_id and l = s.locale))
         insert into product_words as s (product_id, locale, words, version) select p, l, w, version from want
         on conflict (product_id, locale) do update set words = excluded.words, version = excluded.version",
        &products,
        &locales,
        &documents,
        ids
    )
    .execute(&mut *db)
    .await?;
    remember(db, known).await
}

/// Words are never forgotten here. If a query finds nothing, it is checked whether products still have them.
async fn remember(db: &mut PgConnection, known: BTreeMap<(String, String), String>) -> Result<()> {
    // In one order, so that two people who save at once do not wait for each other in a circle. Only new ones, or they
    // would wait for each other because of every common word.
    let (keys, stems): (Vec<_>, Vec<_>) = known.into_iter().unzip();
    let (locales, texts): (Vec<String>, Vec<String>) = keys.into_iter().unzip();
    let latin: Vec<String> = texts.iter().zip(&locales).map(|(w, l)| by_ear(&rc_kernel::slug(w, l).replace('-', ""))).collect();
    sqlx::query!(
        "insert into search_word (locale, word, stem, latin) select * from unnest($1::text[], $2::text[], $3::text[], $4::text[]) x(l, w, s, t)
         where not exists (select from search_word k where (k.locale, k.word, k.stem, k.latin) = (x.l, x.w, x.s, x.t))
         on conflict (locale, word) do update set stem = excluded.stem, latin = excluded.latin
           where (search_word.stem, search_word.latin) is distinct from (excluded.stem, excluded.latin)",
        &locales,
        &texts,
        &stems,
        &latin
    )
    .execute(db)
    .await?;
    Ok(())
}
