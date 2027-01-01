//! What columns there may be, and how a cell is read.

use super::REMOVE;
use crate::catalog::{Languages, invalid};
use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Column {
    /// Equal for lines of one product. The id of the product in exported files, anything in new ones.
    Product,
    Sku,
    Kind,
    Status,
    Brand,
    Categories,
    Stores,
    Name(String),
    Summary(String),
    Description(String),
    MetaTitle(String),
    MetaDescription(String),
    Address(String),
    Option(String),
    Price(String),
    OldPrice(String),
    Weight,
    Length,
    Width,
    Height,
    /// How many there are.
    Stock,
    Code(String),
    /// The second part is a language, for texts only.
    Attribute(String, Option<String>),
}

/// Names that people use on their own. Without a language or a currency the main one is meant.
const ALIASES: &[(&str, &str)] = &[
    ("артикул", "sku"),
    ("назва", "name"),
    ("title", "name"),
    ("опис", "description"),
    ("короткий опис", "summary"),
    ("ціна", "price"),
    ("стара ціна", "old_price"),
    ("compare at price", "old_price"),
    ("бренд", "brand"),
    ("виробник", "brand"),
    ("manufacturer", "brand"),
    ("vendor", "brand"),
    ("категорія", "categories"),
    ("категорії", "categories"),
    ("category", "categories"),
    ("статус", "status"),
    ("магазини", "stores"),
    ("вага, г", "weight_g"),
    ("вага", "weight_g"),
    ("залишок", "stock"),
    ("кількість", "stock"),
    ("quantity", "stock"),
    ("ean", "code:ean"),
    ("штрихкод", "code:ean"),
    ("barcode", "code:ean"),
    ("mpn", "code:mpn"),
    ("товар", "product"),
    ("handle", "product"),
    ("адреса", "address"),
    ("seo url", "address"),
    ("slug", "address"),
];

impl Column {
    /// `None` if there is no such column.
    pub fn parse(title: &str, l: &Languages, main_currency: &str) -> Option<Column> {
        let lower = title.trim().to_lowercase();
        let known = ALIASES.iter().find(|a| a.0 == lower).map_or(title.trim(), |a| a.1);
        let mut parts = known.splitn(3, ':').map(str::trim);
        let (kind, a, b) = (parts.next()?.to_lowercase(), parts.next().filter(|p| !p.is_empty()), parts.next().filter(|p| !p.is_empty()));
        let language = || a.map(|a| l.all.iter().find(|x| x.eq_ignore_ascii_case(a)).cloned()).unwrap_or_else(|| Some(l.main.clone()));
        let currency = || a.map_or(main_currency.to_string(), str::to_uppercase);
        Some(match kind.as_str() {
            "product" => Column::Product,
            "sku" => Column::Sku,
            "kind" => Column::Kind,
            "status" => Column::Status,
            "brand" => Column::Brand,
            "categories" => Column::Categories,
            "stores" => Column::Stores,
            "name" => Column::Name(language()?),
            "summary" => Column::Summary(language()?),
            "description" => Column::Description(language()?),
            "meta_title" => Column::MetaTitle(language()?),
            "meta_description" => Column::MetaDescription(language()?),
            "address" => Column::Address(language()?),
            "option" => Column::Option(a?.to_lowercase()),
            "price" => Column::Price(currency()),
            "old_price" => Column::OldPrice(currency()),
            "weight_g" => Column::Weight,
            "length_mm" => Column::Length,
            "width_mm" => Column::Width,
            "height_mm" => Column::Height,
            "stock" => Column::Stock,
            "code" => Column::Code(a?.to_lowercase()),
            "attribute" => {
                let language = b.map(|b| l.all.iter().find(|x| x.eq_ignore_ascii_case(b)).cloned().ok_or(())).transpose().ok()?;
                Column::Attribute(a?.to_lowercase(), language)
            }
            _ => return None,
        })
    }

    /// Belongs to a variant, not to the whole product.
    pub fn is_of_variant(&self) -> bool {
        matches!(self, Column::Option(_) | Column::Code(_)) || self.is_number()
    }
    fn is_number(&self) -> bool {
        let of_size = matches!(self, Column::Weight | Column::Length | Column::Width | Column::Height);
        of_size || matches!(self, Column::Price(_) | Column::OldPrice(_) | Column::Stock)
    }

    /// Brings a cell to the form in which it is stored. `None` means "leave it as it is".
    pub fn read(&self, cell: &str) -> Result<Option<String>> {
        let cell = cell.trim();
        if cell.is_empty() {
            return Ok(None);
        }
        // Before the apostrophe is taken away: `'-` is a text that consists of a dash.
        if cell == REMOVE {
            return Ok(Some(String::new()));
        }
        let cell = unguard(cell);
        if cell.contains(char::REPLACEMENT_CHARACTER) {
            return Err(invalid("broken_text", self.to_string(), "some letters are damaged"));
        }
        if matches!(self, Column::Code(_) | Column::Sku) && spoiled(cell) {
            return Err(invalid(
                "spoiled_number",
                self.to_string(),
                format!("{cell}: the spreadsheet has rounded it, format the column as text"),
            ));
        }
        if self.is_number() {
            return plain_number(cell).map(Some).map_err(|detail| invalid("bad_number", self.to_string(), detail));
        }
        // The first of the names is ours, the others are what the admin UI and people call it.
        let word = |all: &[&[&str]]| {
            let lower = cell.to_lowercase();
            all.iter()
                .find(|names| names.contains(&lower.as_str()))
                .map(|names| Some(names[0].to_string()))
                .ok_or_else(|| invalid("bad_value", self.to_string(), all.iter().map(|names| names[0]).collect::<Vec<_>>().join(", ")))
        };
        match self {
            Column::Status => {
                word(&[&["draft", "чернетка"], &["active", "on sale", "у продажу", "активний"], &["archived", "архів", "в архіві"]])
            }
            Column::Kind => word(&[&["physical", "фізичний"], &["digital", "цифровий"], &["service", "послуга"]]),
            _ => Ok(Some(cell.to_string())),
        }
    }
}

impl std::fmt::Display for Column {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Column::Product => f.write_str("product"),
            Column::Sku => f.write_str("sku"),
            Column::Kind => f.write_str("kind"),
            Column::Status => f.write_str("status"),
            Column::Brand => f.write_str("brand"),
            Column::Categories => f.write_str("categories"),
            Column::Stores => f.write_str("stores"),
            Column::Name(l) => write!(f, "name:{l}"),
            Column::Summary(l) => write!(f, "summary:{l}"),
            Column::Description(l) => write!(f, "description:{l}"),
            Column::MetaTitle(l) => write!(f, "meta_title:{l}"),
            Column::MetaDescription(l) => write!(f, "meta_description:{l}"),
            Column::Address(l) => write!(f, "address:{l}"),
            Column::Option(o) => write!(f, "option:{o}"),
            Column::Price(c) => write!(f, "price:{c}"),
            Column::OldPrice(c) => write!(f, "old_price:{c}"),
            Column::Weight => f.write_str("weight_g"),
            Column::Length => f.write_str("length_mm"),
            Column::Width => f.write_str("width_mm"),
            Column::Height => f.write_str("height_mm"),
            Column::Stock => f.write_str("stock"),
            Column::Code(k) => write!(f, "code:{k}"),
            Column::Attribute(a, None) => write!(f, "attribute:{a}"),
            Column::Attribute(a, Some(l)) => write!(f, "attribute:{a}:{l}"),
        }
    }
}
impl From<Column> for String {
    fn from(c: Column) -> String {
        c.to_string()
    }
}
/// Reads back what `Display` has written; languages and currencies have been checked by then.
impl TryFrom<String> for Column {
    type Error = AppError;
    fn try_from(s: String) -> Result<Self> {
        let part = |n: usize| s.split(':').nth(n).map(str::to_string);
        let all = part(1).filter(|_| !s.starts_with("attribute")).or(part(2)).into_iter().collect();
        let l = Languages { main: String::new(), all };
        Column::parse(&s, &l, "").ok_or_else(|| AppError::internal(format!("unknown column {s}")))
    }
}

/// How a title has been understood.
#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HeaderCell {
    pub title: String,
    /// `name:uk`, `price:UAH`… `null`: the column is not used.
    #[schema(value_type = Option<String>)]
    pub column: Option<Column>,
}

/// One line: only cells that say something.
pub type Cells = BTreeMap<Column, String>;

/// `4,82012E+12` instead of a barcode.
fn spoiled(cell: &str) -> bool {
    let Some((number, power)) = cell.split_once(['E', 'e']) else { return false };
    number.contains([',', '.'])
        && number.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.')
        && power.strip_prefix('+').is_some_and(|p| p.parse::<u8>().is_ok())
}

/// `1 234,50` → `1234.5`. Both ways of writing are in use, sometimes in one file.
pub fn plain_number(cell: &str) -> Result<String, String> {
    let s: String = cell.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}').collect();
    let (comma, dot) = (s.rfind(','), s.rfind('.'));
    // "1,234" and "1.234" are one thousand in one country and one and a quarter in another.
    if let (Some(at), None) | (None, Some(at)) = (comma, dot)
        && s.matches([',', '.']).count() == 1
        && s.len() - at == 4
        && !s.starts_with('0')
    {
        return Err(format!("{cell} may be read in two ways: write {} or {}0", s.replace([',', '.'], ""), s.replace(',', ".")));
    }
    let text = match (comma, dot) {
        (Some(c), Some(d)) if c > d => s.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => s.replace(',', ""),
        (Some(_), None) if s.matches(',').count() == 1 => s.replace(',', "."),
        _ => s,
    };
    let n: rust_decimal::Decimal = text.parse().map_err(|_| format!("{cell} is not a number"))?;
    Ok(n.normalize().to_string())
}

/// The other way round: `1.234` goes out as `1.2340`, which can be read in one way only.
pub fn number_cell(n: &str) -> String {
    let three = n.split_once('.').is_some_and(|(whole, part)| part.len() == 3 && whole != "0");
    if three { format!("{n}0") } else { n.into() }
}

/// Spreadsheets run cells that begin with these characters as formulas.
fn dangerous(cell: &str) -> bool {
    cell.starts_with(['=', '+', '-', '@', '\t', '\r'])
}
/// Makes a text safe to open in a spreadsheet.
pub fn guard(cell: &str) -> String {
    if dangerous(cell) { format!("'{cell}") } else { cell.into() }
}
fn unguard(cell: &str) -> &str {
    cell.strip_prefix('\'').filter(|c| dangerous(c)).unwrap_or(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages() -> Languages {
        Languages { main: "uk".into(), all: vec!["uk".into(), "en".into(), "pt-BR".into()] }
    }

    #[test]
    fn titles_are_understood_and_survive_storage() {
        let l = languages();
        let p = |t: &str| Column::parse(t, &l, "UAH").map(|c| c.to_string());
        for (title, expected) in [
            ("SKU", "sku"),
            (" Назва ", "name:uk"),
            ("name:EN", "name:en"),
            ("name:pt-br", "name:pt-BR"),
            ("Ціна", "price:UAH"),
            ("price:usd", "price:USD"),
            ("EAN", "code:ean"),
            ("attribute:material:en", "attribute:material:en"),
            ("option:Color", "option:color"),
        ] {
            assert_eq!(p(title).as_deref(), Some(expected), "{title}");
            let c = Column::parse(title, &l, "UAH").unwrap();
            assert_eq!(Column::try_from(c.to_string()).unwrap(), c, "{title}");
        }
        for unknown in ["name:fr", "whatever", "option", "attribute:a:fr", ""] {
            assert_eq!(p(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        for (cell, expected) in [
            ("149,90", "149.9"),
            ("1 234,50", "1234.5"),
            ("1,234.50", "1234.5"),
            ("1.234,50", "1234.5"),
            ("1234", "1234"),
            ("0,125", "0.125"),
        ] {
            assert_eq!(plain_number(cell).unwrap(), expected, "{cell}");
        }
        for unclear in ["1,234", "1.500", "12.345"] {
            assert!(plain_number(unclear).unwrap_err().contains("two ways"), "{unclear}");
        }
        for n in ["1.234", "0.125", "1.5", "7", "1234.56", "1.2345"] {
            assert_eq!(plain_number(&number_cell(n)).unwrap(), n);
        }
        assert!(plain_number("12 грн").is_err());
    }

    #[test]
    fn cells() {
        assert_eq!(Column::Brand.read("  ").unwrap(), None);
        assert_eq!(Column::Brand.read("-").unwrap().as_deref(), Some(""));
        assert_eq!(Column::Status.read("Чернетка").unwrap().as_deref(), Some("draft"));
        assert!(Column::Status.read("sold").is_err());
        assert_eq!(Column::Status.read("У продажу").unwrap().as_deref(), Some("active"), "as the admin UI calls it");
        assert_eq!(Column::Brand.read(&guard("-")).unwrap().as_deref(), Some("-"), "a dash as a text survives");
        assert!(Column::Code("ean".into()).read("4,82012E+12").is_err() && Column::Sku.read("1.2e+5").is_err());
        assert!(Column::Sku.read("E+2").is_ok() && Column::Code("ean".into()).read("4820000000001").is_ok());
        assert!(Column::Brand.read("Гон\u{fffd}ар").is_err());
        let name = Column::Name("uk".into());
        for evil in ["=cmd|' /C calc'!A0", "+1", "@SUM(1)"] {
            assert!(guard(evil).starts_with('\''));
            assert_eq!(name.read(&guard(evil)).unwrap().as_deref(), Some(evil));
        }
        assert_eq!(name.read("'quoted'").unwrap().as_deref(), Some("'quoted'"));
    }
}
