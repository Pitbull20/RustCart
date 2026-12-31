//! Numbers, money and dates in the way of each language. The table is made by dev/formats.mjs out of ICU.

use rust_decimal::Decimal;
use std::collections::HashMap;
use std::sync::LazyLock;

struct Format {
    decimal: &'static str,
    group: &'static str,
    /// Size of all groups but the first: 3, and 2 in India.
    higher: usize,
    /// How many digits there have to be before the first separator: Spanish and Polish write 1234 without it.
    before_group: usize,
    /// Around an amount; `¤` stands for the sign of the currency.
    left: &'static str,
    right: &'static str,
    /// `D.M.Y`
    date: &'static str,
    direction: &'static str,
    /// As the language calls itself.
    name: &'static str,
}
struct Table {
    formats: HashMap<&'static str, Format>,
    signs: HashMap<&'static str, &'static str>,
}
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut t = Table { formats: HashMap::new(), signs: HashMap::new() };
    for line in include_str!("formats.tsv").lines().filter(|l| !l.starts_with('#')) {
        match line.split('\t').collect::<Vec<_>>()[..] {
            [locale, decimal, group, higher, before, left, right, date, direction, name] => {
                let (higher, before_group) = (higher.parse().unwrap_or(3), before.parse().unwrap_or(1));
                t.formats.insert(locale, Format { decimal, group, higher, before_group, left, right, date, direction, name });
            }
            [currency, sign] => _ = t.signs.insert(currency, sign),
            _ => {}
        }
    }
    t
});

/// `sr-Latn-RS` → `sr-Latn` → `sr` → English.
fn of(locale: &str) -> &'static Format {
    let mut name = locale;
    loop {
        if let Some(f) = TABLE.formats.get(name) {
            return f;
        }
        name = name.rsplit_once('-').map_or("en", |x| x.0);
    }
}

/// What a person has typed: `1 234,5` or `1,234.5`, whichever is usual in their language. `None` if it is not a number.
pub fn read_number(locale: &str, text: &str) -> Option<Decimal> {
    let f = of(locale);
    // Spaces of all kinds and the Swiss apostrophe stand between groups and never mean anything else.
    let text: String = text.chars().filter(|c| !c.is_whitespace() && !"'’".contains(*c)).collect();
    let (whole, part) = text.split_once(f.decimal).unwrap_or((&text, ""));
    let mut groups = whole.trim_start_matches('-').split(f.group);
    let first = groups.next().is_some_and(|g| (1..=3).contains(&g.len()));
    let rest: Vec<usize> = groups.map(str::len).collect();
    // `1,500` in English is one and a half thousand. `1,5` is not a group of anything, so it is one and a half.
    let grouped = first && rest.iter().all(|n| (2..=3).contains(n)) && rest.last() == Some(&3);
    let plain = if grouped { format!("{}.{part}", whole.replace(f.group, "")) } else { text.replace(',', ".") };
    plain.trim_end_matches('.').parse().ok()
}

fn write(f: &Format, n: &str) -> String {
    let (minus, n) = n.strip_prefix('-').map_or(("", n), |n| ("-", n));
    let (whole, part) = n.split_once('.').unwrap_or((n, ""));
    let mut out = String::from(minus);
    let grouped = whole.len() >= 3 + f.before_group;
    for (i, c) in whole.chars().enumerate() {
        let left = whole.len() - i;
        let at_group = left == 3 || (left > 3 && (left - 3).is_multiple_of(f.higher));
        if grouped && i > 0 && at_group {
            out.push_str(f.group);
        }
        out.push(c);
    }
    if !part.is_empty() {
        out.push_str(f.decimal);
        out.push_str(part);
    }
    out
}

/// `1234.5` → `1 234,5`. The text has to be a plain number.
pub fn number(locale: &str, n: &str) -> String {
    write(of(locale), n)
}

/// `UAH` → `₴`
pub fn sign(currency: &str) -> &str {
    TABLE.signs.get(currency).copied().unwrap_or(currency)
}
/// Whether some of the currencies are written with one sign: dollars of different countries, for example.
pub fn same_sign<'a>(currencies: impl IntoIterator<Item = &'a str>) -> bool {
    let mut seen: Vec<&str> = Vec::new();
    currencies.into_iter().any(|c| {
        let s = sign(c);
        seen.contains(&s) || {
            seen.push(s);
            false
        }
    })
}

/// `149.90` UAH → `149,90 ₴`. Kopecks are left out if there are none. With `codes` a currency is called by its code.
pub fn money(locale: &str, amount: &str, currency: &str, codes: bool) -> String {
    let f = of(locale);
    let amount = amount.split_once('.').filter(|(_, part)| part.bytes().all(|b| b == b'0')).map_or(amount, |(whole, _)| whole);
    let sign = if codes { currency } else { sign(currency) };
    // A sign made of letters must not stick to the digits.
    let apart = |s: &str, near: Option<char>| if s == "¤" && near.is_some_and(char::is_alphabetic) { "\u{a0}" } else { "" };
    let left = f.left.replace('¤', sign) + apart(f.left, sign.chars().last());
    let right = apart(f.right, sign.chars().next()).to_string() + &f.right.replace('¤', sign);
    format!("{left}{}{right}", write(f, amount))
}

/// `2026-12-31` → `31.12.2026`
pub fn date(locale: &str, iso: &str) -> String {
    let mut parts = iso.splitn(3, '-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return iso.into() };
    of(locale)
        .date
        .chars()
        .map(|c| match c {
            'Y' => y.to_string(),
            'M' => m.to_string(),
            'D' => d.to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// `ltr` or `rtl`.
pub fn direction(locale: &str) -> &'static str {
    of(locale).direction
}
/// `uk` → `Українська`, `pt-BR` → `Português (BR)`.
pub fn language_name(locale: &str) -> String {
    match (TABLE.formats.get(locale), locale.split_once('-')) {
        (Some(f), _) => f.name.into(),
        (None, Some((language, rest))) => {
            TABLE.formats.get(language).map_or_else(|| locale.into(), |f| format!("{} ({})", f.name, rest.replace('-', ", ")))
        }
        _ => locale.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_call_themselves() {
        assert_eq!([language_name("uk"), language_name("en"), language_name("de")], ["Українська", "English", "Deutsch"]);
        assert_eq!((language_name("uk-PL"), language_name("xx")), ("Українська (PL)".into(), "xx".into()));
        assert_eq!((direction("ar-EG"), direction("he"), direction("uk")), ("rtl", "rtl", "ltr"));
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let r = |l: &str, t: &str| read_number(l, t).map(|n| n.normalize().to_string()).unwrap_or("—".into());
        for (locale, typed, n) in [
            ("uk", "1 500,50", "1500.5"),
            ("uk", "1500.5", "1500.5"),
            ("en", "1,500", "1500"),
            ("en", "12,345,678.9", "12345678.9"),
            ("en", "1,5", "1.5"),
            ("en-IN", "1,50,000", "150000"),
            ("de", "1.500", "1500"),
            ("de", "1.500,25", "1500.25"),
            ("de", "20.5", "20.5"),
            ("de", "1.1250", "1.125"),
            ("de-CH", "1’500", "1500"),
            ("uk", "-3", "-3"),
            ("uk", "5,", "5"),
            ("uk", "дорого", "—"),
            ("en", "1,2,3", "—"),
            ("uk", "", "—"),
        ] {
            assert_eq!(r(locale, typed), n, "{typed} in {locale}");
        }
        // What is shown in the field is read back.
        for locale in ["uk", "en", "de", "pl", "fr", "en-IN", "de-CH", "ar", "es"] {
            for n in ["1500", "1234567.5", "0.0375", "999", "1.125"] {
                assert_eq!(r(locale, &number(locale, n)), n, "{locale}");
            }
        }
    }

    #[test]
    fn money_looks_native() {
        let m = |l: &str, a: &str, c: &str| money(l, a, c, false).replace('\u{a0}', "_");
        assert_eq!(m("uk", "1234567.89", "UAH"), "1_234_567,89_₴");
        assert_eq!(m("uk", "1299.00", "UAH"), "1_299_₴", "no kopecks, nothing to write");
        assert_eq!(m("en", "1299.50", "USD"), "$1,299.50");
        assert_eq!(m("en", "99.95", "CHF"), "CHF_99.95", "letters stand apart");
        assert_eq!(m("de", "1299.95", "EUR"), "1.299,95_€");
        assert_eq!(m("de-CH", "1299.95", "CHF"), "CHF_1'299.95");
        assert_eq!(m("pl", "1234.50", "PLN"), "1234,50_zł");
        assert_eq!(m("pl", "12345.50", "PLN"), "12_345,50_zł");
        assert_eq!(m("hi", "1234567.00", "INR"), "₹12,34,567");
        assert_eq!(m("ja", "1980", "JPY"), "¥1,980");
        assert_eq!(m("uk", "0.0375", "UAH"), "0,0375_₴");
        assert_eq!(money("en", "5.00", "CAD", true), "CAD\u{a0}5");
        assert_eq!(m("sr-Latn-RS", "1000.00", "RSD"), "1.000_RSD");
        assert_eq!(m("xx", "1000.00", "USD"), "$1,000", "an unknown language is written as English");
    }

    #[test]
    fn numbers_and_dates() {
        assert_eq!(number("uk", "-1234.5"), "-1\u{a0}234,5");
        assert_eq!((number("en", "100"), number("en", "1000")), ("100".into(), "1,000".into()));
        assert_eq!(date("uk", "2026-12-31"), "31.12.2026");
        assert_eq!(date("en-US", "2026-12-31"), "12/31/2026");
        assert_eq!(date("sv", "2026-12-31"), "2026-12-31");
        assert_eq!(date("uk", "soon"), "soon");
    }

    #[test]
    fn dollars_are_told_apart() {
        assert!(same_sign(["USD", "EUR", "CAD"]) && !same_sign(["USD", "EUR", "UAH", "CHF"]));
    }
}
