//! Names of countries. The table is made by dev/countries.mjs out of ICU.

use std::collections::HashMap;
use std::sync::LazyLock;

/// A line for each language. It is taken apart only when somebody asks: there are two hundred and fifty names in each.
static LINES: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| include_str!("countries.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect());

fn of(locale: &str) -> &'static str {
    let language = locale.split('-').next().unwrap_or_default();
    let traditional = ["zh-TW", "zh-HK", "zh-MO"].contains(&locale).then_some("zh-Hant");
    let found = traditional.into_iter().chain([locale, language, "en"]).find_map(|l| LINES.get(l));
    found.copied().unwrap_or_default()
}
/// Two letters and the name, in the order of the alphabet of this language.
pub fn countries(locale: &str) -> impl Iterator<Item = (&'static str, &'static str)> {
    of(locale).split('\t').filter_map(|c| c.split_at_checked(2))
}
/// Two letters, if there is no such country.
pub fn country_name<'a>(locale: &str, code: &'a str) -> &'a str {
    countries(locale).find(|c| c.0 == code).map_or(code, |c| c.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_have_names() {
        assert_eq!([country_name("uk", "UA"), country_name("en", "UA"), country_name("de-AT", "UA")], ["Україна", "Ukraine", "Ukraine"]);
        assert_eq!([country_name("xx", "DE"), country_name("uk", "XX"), country_name("uk", "")], ["Germany", "XX", ""]);
        assert_ne!(country_name("zh-TW", "UA"), country_name("zh", "UA"));
        assert!(countries("uk").count() > 240);
        let names: Vec<&str> = countries("uk").map(|c| c.1).collect();
        let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
        assert!(at("Єгипет") < at("Зімбабве") && at("Ізраїль") < at("Йорданія"), "Є and І are not after Я");
    }
}
