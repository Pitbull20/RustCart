//! What a list can be narrowed by: a brand, values of options, attributes and the price.
//!
//! In an address it is `brand=bosch`, `o.color=red`, `a.material=oak`, `a.power.from=500`, `price.to=100`. Codes have no
//! dots, so an option, an attribute and a parameter of an advertising system never take the place of each other.

use super::listing::Listed;
use super::stock::{Facet, Group};
use super::{Said, Visit};
use crate::catalog::Labels;
use crate::error::Result;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use sqlx::PgConnection;
use std::collections::HashMap;
use uuid::Uuid;

/// Nobody chooses more by hand.
const MOST: usize = 60;
/// In letters, as names of brands.
const LONGEST: usize = 200;

/// What is written in the address. It may be of a shop that was different, so nothing here is known to exist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted(Vec<(String, String)>);
impl Wanted {
    pub fn add(&mut self, key: &str, value: &str) {
        let ours = key == "brand" || ["o.", "a.", "price."].iter().any(|p| key.starts_with(p));
        let pair = (key.to_string(), value.trim().to_string());
        // The database refuses zero bytes with an error.
        let sane = [key, value].iter().all(|t| !t.contains('\0') && t.chars().count() <= LONGEST);
        if ours && sane && !pair.1.is_empty() && self.0.len() < MOST && !self.0.contains(&pair) {
            self.0.push(pair);
        }
    }
    /// Keys and values, as they are in the address.
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Range {
    pub from: Option<Decimal>,
    pub to: Option<Decimal>,
}
#[derive(Clone, Debug)]
pub(super) enum Test {
    AnyOf(Vec<Facet>),
    /// The attribute.
    Number(Uuid, Range),
    Price(Range),
}
/// The same as `Wanted`, but only what the shop has.
#[derive(Clone, Debug, Default)]
pub(super) struct Chosen {
    pub tests: Vec<(Group, Test)>,
    /// Apart from the rest: all of them have to meet in one variant.
    pub options: Vec<(Group, Vec<Facet>)>,
}
impl Chosen {
    /// Things that do not exist are not a mistake: a link may be old.
    pub async fn read(db: &mut PgConnection, wanted: &Wanted) -> Result<Self> {
        let mut out = Chosen::default();
        if wanted.is_empty() {
            return Ok(out);
        }
        let (mut parts, mut codes, mut values) = (Vec::new(), Vec::new(), Vec::new());
        let mut price = Range::default();
        for (key, value) in &wanted.0 {
            match key.split('.').collect::<Vec<_>>()[..] {
                ["price", end] => price.set(end, value),
                [part, code] => (parts.push(part), codes.push(code), values.push(value.as_str())).0,
                ["a", code, end @ ("from" | "to")] => (parts.push(end), codes.push(code), values.push(value.as_str())).0,
                ["brand"] => (parts.push("brand"), codes.push(""), values.push(value.as_str())).0,
                _ => {}
            }
        }
        if !parts.is_empty() {
            let rows = sqlx::query!(
                "with w as (select * from unnest($1::text[], $2::text[], $3::text[]) with ordinality w(part, code, value, n))
                 select w.part as \"part!\", w.value as \"value!\", x.kind as \"kind!\", x.of as \"of!\", x.ref as \"ref!\" from w cross join lateral (
                    select 'brand' as kind, b.id as of, b.id as ref from brand b where w.part = 'brand' and lower(b.name) = lower(w.value)
                    union all select 'option', t.id, v.id from option_type t join option_value v on v.option_type_id = t.id
                              where w.part = 'o' and t.code = w.code and v.code = w.value
                    union all select 'enum', a.id, c.id from attribute a join attribute_choice c on c.attribute_id = a.id
                              where w.part = 'a' and a.code = w.code and c.code = w.value and a.filterable
                    union all select a.kind, a.id, a.id from attribute a where a.code = w.code and a.filterable
                              and (w.part = 'a' and a.kind = 'bool' and w.value in ('yes', 'no') or w.part in ('from', 'to') and a.kind = 'number')) x
                 order by w.n",
                &parts as &[&str],
                &codes as &[&str],
                &values as &[&str]
            )
            .fetch_all(db)
            .await?;
            for r in rows {
                let of = r.of;
                match r.kind.as_str() {
                    "brand" => add(&mut out.tests, Facet::Brand(of)),
                    "enum" => add(&mut out.tests, Facet::Choice { of, choice: r.r#ref }),
                    "bool" => add(&mut out.tests, Facet::Flag { of, yes: r.value == "yes" }),
                    "option" => add(&mut out.options, Facet::Option { of, value: r.r#ref }),
                    _ => out.number(of, &r.part, &r.value),
                }
            }
        }
        if price != Range::default() {
            out.tests.push((Group::Price, Test::Price(price)));
        }
        Ok(out)
    }
    fn number(&mut self, of: Uuid, end: &str, value: &str) {
        let group = Group::Attribute(of);
        let mut range = self.range(group);
        range.set(end, value);
        self.tests.retain(|t| t.0 != group);
        if range != Range::default() {
            self.tests.push((group, Test::Number(of, range)));
        }
    }
    fn has(&self, f: Facet) -> bool {
        self.facets().any(|x| *x == f)
    }
    fn facets(&self) -> impl Iterator<Item = &Facet> {
        let tests = self.tests.iter().filter_map(|t| if let Test::AnyOf(all) = &t.1 { Some(all) } else { None });
        tests.chain(self.options.iter().map(|o| &o.1)).flatten()
    }
    /// Values of options, each with its option.
    pub fn values(&self) -> impl Iterator<Item = (Uuid, Uuid)> {
        let all = self.options.iter().flat_map(|o| &o.1);
        all.filter_map(|f| if let Facet::Option { of, value } = *f { Some((of, value)) } else { None })
    }
    fn range(&self, group: Group) -> Range {
        let found = self.tests.iter().find(|t| t.0 == group);
        found.and_then(|t| if let Test::Number(_, r) | Test::Price(r) = t.1 { Some(r) } else { None }).unwrap_or_default()
    }
}
/// Values of one group go together.
trait AnyOf {
    fn new(f: Facet) -> Self;
    fn all(&mut self) -> Option<&mut Vec<Facet>>;
}
impl AnyOf for Test {
    fn new(f: Facet) -> Self {
        Test::AnyOf(vec![f])
    }
    fn all(&mut self) -> Option<&mut Vec<Facet>> {
        if let Test::AnyOf(all) = self { Some(all) } else { None }
    }
}
impl AnyOf for Vec<Facet> {
    fn new(f: Facet) -> Self {
        vec![f]
    }
    fn all(&mut self) -> Option<&mut Vec<Facet>> {
        Some(self)
    }
}
fn add<T: AnyOf>(to: &mut Vec<(Group, T)>, f: Facet) {
    match to.iter_mut().find(|t| t.0 == f.group()).and_then(|t| t.1.all()) {
        Some(all) => all.push(f),
        None => to.push((f.group(), T::new(f))),
    }
}
/// A number for an address, which has no language. In some languages `1.125` is more than a thousand, so there are never
/// exactly three digits after the dot.
pub fn plain_number(n: Decimal) -> String {
    let n = n.normalize();
    if n.scale() == 3 { format!("{n}0") } else { n.to_string() }
}
impl Range {
    pub fn holds(&self, n: Decimal) -> bool {
        self.from.is_none_or(|from| n >= from) && self.to.is_none_or(|to| n <= to)
    }
    fn set(&mut self, end: &str, value: &str) {
        let Ok(n) = value.parse::<Decimal>() else { return };
        // No column can hold more, and the database would refuse to compare.
        if n.abs() < Decimal::from(100_000_000_000_000i64) {
            match end {
                "from" => self.from = Some(n),
                "to" => self.to = Some(n),
                _ => {}
            }
        }
    }
}

/// What the page shows beside the list.
#[derive(Debug, Default, Serialize)]
pub struct Filters {
    /// Only what can change something here: neither a value that nothing has nor one that everything has.
    pub groups: Vec<FilterGroup>,
    pub picked: Vec<Picked>,
}
#[derive(Debug, Serialize)]
pub struct FilterGroup {
    /// `price`, `brand`, `option` or `attribute`.
    pub kind: &'static str,
    /// The name of the parameter: `o.color`. For a range it goes with `.from` and `.to`.
    pub key: String,
    /// Empty for the price and the brand: the theme knows how to call them.
    pub name: Said,
    pub values: Vec<FilterValue>,
    pub range: Option<FilterRange>,
}
#[derive(Debug, Serialize)]
pub struct FilterValue {
    pub value: String,
    /// Empty for `yes` and `no`.
    pub name: Said,
    pub swatch: Option<String>,
    /// How many products there will be with it, or are with it now.
    pub count: i64,
    pub chosen: bool,
}
#[derive(Debug, Serialize)]
pub struct FilterRange {
    pub unit: String,
    /// The least and the most that there is.
    pub low: Decimal,
    pub high: Decimal,
    pub from: Option<Decimal>,
    pub to: Option<Decimal>,
}
/// One thing that can be taken away.
#[derive(Clone, Debug, Serialize)]
pub struct Picked {
    pub key: String,
    pub value: String,
    pub group: Said,
    pub name: Said,
    /// `price`, `brand`, `option` or `attribute`.
    pub kind: &'static str,
    /// `from` and `to` of a range.
    pub end: Option<&'static str>,
    pub unit: String,
}

/// A group while it is being put together.
struct Draft {
    group: FilterGroup,
    order: (u8, i32, String),
}

/// Names and numbers of everything that has been counted.
pub(super) async fn filters(db: &mut PgConnection, v: &Visit, chosen: &Chosen, listed: &Listed) -> Result<Filters> {
    // What has been chosen stays on the page even if nothing has it any more, or there would be no way back.
    let (mut brands, mut values, mut choices, mut attributes) = (vec![], vec![], vec![], vec![]);
    for f in listed.counts.keys().chain(chosen.facets()) {
        match *f {
            Facet::Brand(id) => brands.push(id),
            Facet::Option { value, .. } => values.push(value),
            Facet::Choice { choice, .. } => choices.push(choice),
            Facet::Flag { of, .. } => attributes.push(of),
        }
    }
    for group in listed.bounds.keys().chain(chosen.tests.iter().map(|t| &t.0)) {
        if let Group::Attribute(of) = group {
            attributes.push(*of);
        }
    }
    let rows = sqlx::query!(
        "select x.kind as \"kind!\", x.of as \"of!\", x.ref as \"ref!\", x.code as \"code!\", x.value as \"value!\", x.label, x.group_label,
                x.swatch as \"swatch?\", x.unit as \"unit!\", x.group_place as \"group_place!\" from (
            select 'brand' as kind, b.id as of, b.id as ref, '' as code, b.name as value, null::jsonb as label, null::jsonb as group_label,
                   null as swatch, '' as unit, 0 as group_place, 0 as place from brand b where b.id = any($1)
            union all select 'option', t.id, v.id, t.code, v.code, v.label, t.label, v.swatch, '', 0, v.position
                      from option_value v join option_type t on t.id = v.option_type_id where v.id = any($2)
            union all select a.kind, a.id, c.id, a.code, c.code, c.label, a.label, null, '', a.position, c.position
                      from attribute_choice c join attribute a on a.id = c.attribute_id where c.id = any($3) and a.filterable
            union all select a.kind, a.id, a.id, a.code, '', null, a.label, null, a.unit, a.position, 0
                      from attribute a where a.id = any($4) and a.filterable and a.kind in ('bool', 'number')) x
         order by x.place, lower(x.value), x.ref",
        &brands,
        &values,
        &choices,
        &attributes
    )
    .fetch_all(db)
    .await?;
    let said = |label: Option<serde_json::Value>| -> Result<Said> {
        Ok(v.pick(&label.map(serde_json::from_value::<Labels>).transpose()?.unwrap_or_default()))
    };
    let value = |f: Facet, value: &str, name: Said, swatch: Option<String>| {
        let count = listed.counts.get(&f).copied().unwrap_or_default();
        FilterValue { value: value.into(), name, swatch, count, chosen: chosen.has(f) }
    };
    let mut drafts: HashMap<Group, Draft> = HashMap::new();
    for r in rows {
        let of = r.of;
        let (group, kind, key, rank) = match r.kind.as_str() {
            "brand" => (Group::Brand, "brand", "brand".to_string(), 1),
            "option" => (Group::Option(of), "option", format!("o.{}", r.code), 2),
            _ => (Group::Attribute(of), "attribute", format!("a.{}", r.code), 3),
        };
        let name = said(r.group_label)?;
        let order = (rank, r.group_place, name.text.to_lowercase());
        let new = || Draft { group: FilterGroup { kind, key, name, values: vec![], range: None }, order };
        let g = &mut drafts.entry(group).or_insert_with(new).group;
        match r.kind.as_str() {
            "brand" => g.values.push(value(Facet::Brand(of), &r.value, Said { text: r.value.clone(), lang: None }, None)),
            "option" => g.values.push(value(Facet::Option { of, value: r.r#ref }, &r.value, said(r.label)?, r.swatch)),
            "enum" => g.values.push(value(Facet::Choice { of, choice: r.r#ref }, &r.value, said(r.label)?, None)),
            "bool" => {
                let flags = [("yes", true), ("no", false)];
                g.values = flags.map(|(text, yes)| value(Facet::Flag { of, yes }, text, Said::default(), None)).into();
            }
            _ => g.range = range(listed, chosen, group, r.unit, |n, _| n),
        }
    }
    let sign = v.currency.code().to_string();
    if let Some(r) = range(listed, chosen, Group::Price, sign, |n, how| n.round_dp_with_strategy(0, how)) {
        let group = FilterGroup { kind: "price", key: "price".into(), name: Said::default(), values: vec![], range: Some(r) };
        drafts.insert(Group::Price, Draft { group, order: (0, 0, String::new()) });
    }
    let mut drafts: Vec<Draft> = drafts.into_values().collect();
    drafts.sort_by(|a, b| a.order.cmp(&b.order));
    let mut out = Filters::default();
    for Draft { group, .. } in drafts {
        out.picked.extend(picked(&group));
        out.groups.extend(useful(group, listed.ids.len() as i64));
    }
    Ok(out)
}
/// `None` if there is nothing with such a number, and nobody has asked for it.
fn range(
    listed: &Listed,
    chosen: &Chosen,
    group: Group,
    unit: String,
    round: impl Fn(Decimal, RoundingStrategy) -> Decimal,
) -> Option<FilterRange> {
    let Range { from, to } = chosen.range(group);
    let (low, high) = match listed.bounds.get(&group) {
        Some(b) => *b,
        None => (from.or(to)?, to.or(from)?),
    };
    let low = round(low, RoundingStrategy::ToNegativeInfinity).normalize();
    let high = round(high, RoundingStrategy::ToPositiveInfinity).normalize();
    let (from, to) = (from.map(|n| n.normalize()), to.map(|n| n.normalize()));
    Some(FilterRange { unit, low, high, from, to })
}
fn picked(g: &FilterGroup) -> Vec<Picked> {
    let one = |key: String, value: String, name: Said, end, unit: &str| Picked {
        key,
        value,
        group: g.name.clone(),
        name,
        kind: g.kind,
        end,
        unit: unit.into(),
    };
    let ends = g.range.iter().flat_map(|r| {
        [("from", r.from), ("to", r.to)]
            .into_iter()
            .filter_map(move |(end, n)| Some(one(format!("{}.{end}", g.key), plain_number(n?), Said::default(), Some(end), &r.unit)))
    });
    let values = g.values.iter().filter(|x| x.chosen).map(|x| one(g.key.clone(), x.value.clone(), x.name.clone(), None, ""));
    ends.chain(values).collect()
}
/// `None` if choosing something here would change nothing.
fn useful(mut g: FilterGroup, total: i64) -> Option<FilterGroup> {
    g.values.retain(|x| x.count > 0 || x.chosen);
    let chosen = g.values.iter().any(|x| x.chosen);
    let range = g.range.as_ref().is_some_and(|r| r.low < r.high || r.from.is_some() || r.to.is_some());
    (chosen || range || g.values.iter().any(|x| x.count < total)).then_some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_filters_are_taken_from_an_address() {
        let mut w = Wanted::default();
        for (k, x) in [
            ("brand", "\0"),
            ("o.\0", "x"),
            ("brand", "Bosch"),
            ("utm_source", "x"),
            ("o.color", "red"),
            ("o.color", "red"),
            ("price.to", " "),
            ("page", "2"),
        ] {
            w.add(k, x);
        }
        assert_eq!(w.0, [("brand".to_string(), "Bosch".to_string()), ("o.color".into(), "red".into())]);
        w.add("brand", &"Ї".repeat(200));
        w.add("brand", &"Ї".repeat(201));
        assert_eq!(w.0.len(), 3, "a brand may have a name of 200 letters");
    }

    #[test]
    fn numbers_have_limits() {
        assert_eq!(["1500.50", "1.125", "20"].map(|n| plain_number(n.parse().unwrap())), ["1500.5", "1.1250", "20"]);
        let mut r = Range::default();
        r.set("from", "1500.50");
        r.set("to", "дорого");
        assert_eq!((r.from, r.to), (Some(Decimal::new(150050, 2)), None));
        r.set("to", "99999999999999999999");
        assert_eq!(r.to, None);
    }
}
