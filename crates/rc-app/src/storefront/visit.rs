//! Which store the visitor has come to, and in which language and currency.

use super::blocks::Arranged;
use super::look::StoreLook;
use crate::catalog::Labels;
use crate::content::theme::AllEdits;
use crate::error::{AppError, Result};
use crate::exec::App;
use rc_db::Time;
use rc_domain::quote::TaxBy;
use rc_domain::tax::{Same, Tax};
use rc_kernel::Currency;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Language {
    pub locale: String,
    /// The first part of addresses. Empty for the default language.
    pub prefix: String,
}
/// A currency that prices of the store are written in.
#[derive(Clone, Debug, Deserialize)]
pub struct Offered {
    pub code: String,
    exponent: u8,
    list: Uuid,
    includes_tax: bool,
}

/// A store as strangers see it.
#[derive(Clone, Debug)]
pub struct Front {
    pub id: Uuid,
    pub name: String,
    /// `draft`, `live`, `maintenance` or `closed`.
    pub status: String,
    /// The main one, if there are any.
    pub domain: Option<String>,
    /// The default one goes first.
    pub languages: Vec<Language>,
    /// The default one goes first.
    pub currencies: Vec<Offered>,
    /// Grows with every change of the look.
    pub look_version: i64,
    /// The theme that the store wears.
    pub theme: String,
    /// Files of themes that have been changed in the admin panel.
    pub theme_edits: Arc<AllEdits>,
    /// Menus, blocks and words of the owner.
    pub look: Arc<StoreLook>,
    show_with_tax: bool,
    pub(super) tax_by: TaxBy,
    pub(super) price_abroad: Same,
    /// Where it sells from, if the owner has said it.
    pub(super) country: Option<String>,
    percents: HashMap<Uuid, Decimal>,
}

/// The store with this domain. `main` says that the shop itself has been opened at this address, so a store
/// without domains will do too.
pub async fn find(app: &App, host: &str, main: bool) -> Result<Option<Front>> {
    front(app, host, main, None).await
}
/// For what happens without a visitor: letters.
pub async fn front_of(app: &App, store: Uuid) -> Result<Option<Front>> {
    front(app, "", false, Some(store)).await
}
async fn front(app: &App, host: &str, main: bool, store: Option<Uuid>) -> Result<Option<Front>> {
    let found = sqlx::query!(
        "select s.id, s.name, s.status, s.show_prices_with_tax, s.tax_rounding, s.price_abroad, s.country as \"country: String\", s.look_version, s.theme,
                (select version from theme_change) as \"theme_change!\",
                (select host from store_domain d where d.store_id = s.id and d.is_primary) as domain,
                (select jsonb_agg(jsonb_build_object('locale', l.locale, 'prefix', l.url_prefix) order by l.locale <> s.default_locale, l.position, l.locale)
                 from store_locale l where l.store_id = s.id) as \"languages!\",
                (select jsonb_agg(jsonb_build_object('code', c.code, 'exponent', c.exponent, 'list', p.id, 'includes_tax', p.prices_include_tax)
                                  order by c.code <> s.default_currency, c.code)
                 from store_currency x join currency c on c.code = x.currency join price_list p on p.currency = c.code and p.kind = 'base'
                 where x.store_id = s.id) as \"currencies!\",
                (select jsonb_object_agg(class, percent::text) from (
                    select t.tax_class_id as class, sum(r.percent) as percent from tax_rule t join tax_rate r on r.id = t.tax_rate_id
                    where exists (select from zone_rule z where z.zone_id = r.zone_id and z.country = s.country and z.region_id is null
                                  and z.postcode_from is null and not z.is_exclusion) group by 1) x) as percents
         from store s
         where s.id = coalesce($3, (select store_id from store_domain where host = $1),
                               (select x.id from store x where $2 and not exists (select from store_domain d where d.store_id = x.id) order by x.id limit 1))",
        host,
        main,
        store
    )
    .fetch_optional(&app.db)
    .await?;
    let Some(s) = found else { return Ok(None) };
    Ok(Some(Front {
        theme: s.theme,
        theme_edits: app.theme_edits.get(&app.db, s.theme_change).await?,
        look: app.looks.get(&app.db, s.id, s.look_version).await?,
        look_version: s.look_version,
        id: s.id,
        name: s.name,
        status: s.status,
        domain: s.domain,
        languages: serde_json::from_value(s.languages)?,
        currencies: serde_json::from_value(s.currencies)?,
        show_with_tax: s.show_prices_with_tax,
        tax_by: if s.tax_rounding == "document" { TaxBy::Document } else { TaxBy::Line },
        price_abroad: if s.price_abroad == "net" { Same::Net } else { Same::Price },
        country: s.country,
        percents: s.percents.map(serde_json::from_value).transpose()?.unwrap_or_default(),
    }))
}

/// A short text together with its language, if it is not the one of the page: a screen reader has to change the voice.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Said {
    pub text: String,
    pub lang: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Visit {
    pub front: Front,
    pub locale: String,
    pub currency: Currency,
    pub(super) list: Uuid,
    pub(super) written: Tax,
    pub(super) wanted: Tax,
    pub(super) now: Time,
    /// Blocks of the page that is being shown, see `arrange`.
    pub(super) arranged: Arranged,
}
impl Visit {
    /// What the store does not have is replaced by its default: a cookie may be older than the choice.
    pub fn new(app: &App, front: Front, locale: &str, currency: Option<&str>) -> Result<Self> {
        let nothing = || AppError::internal("a store without languages or currencies");
        let first = front.languages.first().ok_or_else(nothing)?;
        let locale = front.languages.iter().find(|l| l.locale == locale).unwrap_or(first).locale.clone();
        let first = front.currencies.first().ok_or_else(nothing)?;
        let c = front.currencies.iter().find(|c| Some(c.code.as_str()) == currency).unwrap_or(first);
        Ok(Visit {
            locale,
            currency: Currency::new(&c.code, c.exponent).map_err(AppError::internal)?,
            list: c.list,
            written: Tax::included(c.includes_tax),
            wanted: Tax::included(front.show_with_tax),
            now: app.now(),
            arranged: Arranged::default(),
            front,
        })
    }
    /// The same visit a moment later: a transaction has a time of its own.
    pub(crate) fn at(&self, now: Time) -> Self {
        Visit { now, ..self.clone() }
    }
    /// Prices are shown with the tax inside.
    pub(crate) fn shows_tax(&self) -> bool {
        self.wanted == Tax::Included
    }
    pub(crate) fn said(&self, all: &Labels) -> Said {
        self.pick(all)
    }
    /// The language that everything is written in, unless somebody has forgotten.
    pub fn default_locale(&self) -> &str {
        self.front.languages.first().map_or("", |l| &l.locale)
    }
    /// The address of a page in some language, with the slash in front, ready for a link.
    pub fn link_in(&self, locale: &str, path: &str) -> String {
        let prefix = self.front.languages.iter().find(|l| l.locale == locale).map_or("", |l| &l.prefix);
        let slash = if prefix.is_empty() { "" } else { "/" };
        format!("/{prefix}{slash}{}", encode(path))
    }
    pub fn link(&self, path: &str) -> String {
        self.link_in(&self.locale, path)
    }
    /// The best of what there is: in the language of the visitor, in the default one, in any.
    pub(super) fn pick(&self, all: &Labels) -> Said {
        let best = all.get_key_value(&self.locale).or_else(|| all.get_key_value(self.default_locale())).or_else(|| all.iter().next());
        best.map(|(l, text)| Said { text: text.clone(), lang: self.foreign(l.clone()) }).unwrap_or_default()
    }
    /// Only what is written in the language of the visitor. For names that have something better to fall back on.
    pub(super) fn own(&self, all: &Labels) -> Said {
        Said { text: all.get(&self.locale).cloned().unwrap_or_default(), lang: None }
    }
    /// Which language a text is really in, if not in the one that the page promises.
    pub(super) fn foreign(&self, locale: String) -> Option<String> {
        Some(locale).filter(|l| *l != self.locale)
    }
    /// The same page in other languages. Only those where it has a text of its own.
    pub(super) fn links(&self, addresses: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let spoken = self.front.languages.iter().filter_map(|l| Some((l, addresses.get(&l.locale)?)));
        spoken.map(|(l, path)| (l.locale.clone(), self.link_in(&l.locale, path))).collect()
    }
    /// The same, for what is called the same in all languages.
    pub(super) fn everywhere(&self, path: &str) -> BTreeMap<String, String> {
        self.front.languages.iter().map(|l| (l.locale.clone(), self.link_in(&l.locale, path))).collect()
    }
    /// The address to use here: a page without a translation keeps the address of the main language.
    pub(super) fn best_path<'a>(&self, addresses: &'a BTreeMap<String, String>) -> &'a str {
        let best = addresses.get(&self.locale).or_else(|| addresses.get(self.default_locale())).or_else(|| addresses.values().next());
        best.map_or("", String::as_str)
    }
    pub(super) fn percent(&self, class: Uuid) -> Decimal {
        self.front.percents.get(&class).copied().unwrap_or_default()
    }
}

/// Letters of other alphabets, as browsers send them. Paths have nothing else that needs it.
pub fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-_./".contains(&b) { out.push(b.into()) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}
