//! Texts of the theme in Project Fluent files: every language has its own plurals and cases.

use crate::ThemeError;
use crate::format;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use minijinja::value::{Value, ValueKind};
use std::collections::HashMap;
use unic_langid::LanguageIdentifier;

/// For languages that nobody has translated the theme into yet.
const FALLBACK: &str = "en";

pub struct Texts(HashMap<String, FluentBundle<FluentResource>>);

impl Texts {
    pub fn load(files: impl Iterator<Item = (String, String)>) -> Result<Self, ThemeError> {
        let mut all = HashMap::new();
        for (locale, source) in files {
            let bad = |e: String| ThemeError::Texts(format!("locales/{locale}.ftl: {e}"));
            let language: LanguageIdentifier = locale.parse().map_err(|e| bad(format!("{e:?}")))?;
            let resource = FluentResource::try_new(source).map_err(|(_, e)| bad(format!("{e:?}")))?;
            let mut bundle = FluentBundle::new_concurrent(vec![language]);
            // Invisible marks around every value would get into titles and descriptions for search engines.
            bundle.set_use_isolating(false);
            bundle.add_resource(resource).map_err(|e| bad(format!("{e:?}")))?;
            all.insert(locale, bundle);
        }
        Ok(Texts(all))
    }

    /// `pt-BR` → `pt` → `en`. A whole number `n` is also given as `n_text`, written in the way of the language.
    pub fn get(&self, locale: &str, key: &str, given: &[(String, Value)]) -> Option<String> {
        let language = locale.split('-').next().unwrap_or_default();
        let (bundle, message) = [locale, language, FALLBACK].into_iter().find_map(|l| {
            let b = self.0.get(l)?;
            Some((b, b.get_message(key)?))
        })?;
        let mut args = FluentArgs::new();
        for (name, v) in given {
            match i64::try_from(v.clone()) {
                Ok(n) if v.kind() == ValueKind::Number => {
                    args.set(format!("{name}_text"), format::number(locale, &n.to_string()));
                    args.set(name.clone(), n);
                }
                _ => args.set(name.clone(), v.to_string()),
            }
        }
        let mut errors = Vec::new();
        let text = bundle.format_pattern(message.value()?, Some(&args), &mut errors).into_owned();
        if !errors.is_empty() {
            tracing::warn!(locale, key, ?errors, "a text of the theme is broken");
        }
        Some(text)
    }

    #[cfg(test)]
    pub fn has(&self, locale: &str, key: &str) -> bool {
        self.0.get(locale).is_some_and(|b| b.has_message(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Files;

    fn sources() -> Vec<(String, String)> {
        let read = |n: &str| String::from_utf8(Files::get(n).unwrap().data.into_owned()).unwrap();
        Files::iter().filter_map(|n| Some((n.strip_prefix("locales/")?.strip_suffix(".ftl")?.to_string(), read(&n)))).collect()
    }

    #[test]
    fn numbers_choose_the_form_of_the_word() {
        let source = "found = { $count ->\n    [one] { $count_text } товар\n    [few] { $count_text } товари\n   *[many] { $count_text } товарів\n }";
        let t = Texts::load([("uk".to_string(), source.to_string())].into_iter()).unwrap();
        let f = |n: i64| t.get("uk", "found", &[("count".into(), n.into())]).unwrap();
        assert_eq!([f(1), f(3), f(11), f(21), f(12_345)], ["1 товар", "3 товари", "11 товарів", "21 товар", "12\u{a0}345 товарів"]);
    }

    #[test]
    fn every_language_has_every_text() {
        let keys = |s: &str| -> Vec<String> {
            let names = s.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_lowercase()));
            names.filter_map(|l| Some(l.split_once('=')?.0.trim().to_string())).collect()
        };
        let all = sources();
        let texts = Texts::load(all.iter().cloned()).unwrap();
        for (_, source) in &all {
            for key in keys(source) {
                for (locale, _) in &all {
                    assert!(texts.has(locale, &key), "{key} is missing in {locale}");
                }
            }
        }
        // And templates do not ask for others.
        for file in Files::iter().filter(|n| n.ends_with(".html")) {
            let html = String::from_utf8(Files::get(&file).unwrap().data.into_owned()).unwrap();
            // t("key") and t({"value": "key", …}[value])
            let mut asked: Vec<&str> = html.split(" t(\"").skip(1).filter_map(|p| p.split('"').next()).collect();
            for map in html.split(" t({").skip(1).filter_map(|p| p.split('}').next()) {
                asked.extend(map.split(',').filter_map(|pair| pair.rsplit('"').nth(1)));
            }
            for key in asked {
                assert!(texts.has("en", key), "{file} asks for {key}");
            }
        }
    }
}
