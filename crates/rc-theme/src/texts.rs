//! Texts of the theme in Project Fluent files: every language has its own plurals and cases.

use crate::ThemeError;
use crate::format;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use minijinja::value::{Value, ValueKind};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use unic_langid::LanguageIdentifier;

/// For languages that nobody has translated the theme into yet.
const FALLBACK: &str = "en";

pub struct Texts {
    bundles: HashMap<String, FluentBundle<FluentResource>>,
    /// As they are written, for those who want to write them in another way.
    sources: HashMap<String, BTreeMap<String, String>>,
}

/// Texts of an owner, in one language. They go before those of the theme.
pub struct OwnWords(FluentBundle<FluentResource>);
impl OwnWords {
    /// What does not fit any more, say after an update of the theme, is left out.
    pub fn new<'a>(locale: &str, words: impl Iterator<Item = (&'a String, &'a String)>) -> Self {
        let mut bundle = FluentBundle::new_concurrent(locale.parse().into_iter().collect());
        bundle.set_use_isolating(false);
        for (key, value) in words {
            if let Some(r) = parse(key, value) {
                bundle.add_resource_overriding(r);
            } else {
                tracing::warn!(locale, key, "a text of the owner is broken");
            }
        }
        OwnWords(bundle)
    }
}
/// Why a text cannot be used.
#[derive(Debug, PartialEq)]
pub enum BadText {
    /// The theme has no such text.
    Unknown,
    /// Braces that do not close, a choice without the usual form.
    Broken,
    /// Something in braces that this text does not get.
    Strange(String),
}
/// The parser goes into every brace and never asks how deep it is, and when the stack ends, so does the whole program.
const DEEPEST: usize = 10;
fn too_deep(value: &str) -> bool {
    let (mut braces, mut calls) = (0usize, 0usize);
    value.bytes().any(|b| {
        match b {
            b'{' => braces += 1,
            b'}' => braces = braces.saturating_sub(1),
            // Outside of braces these are only signs of the text.
            b'(' if braces > 0 => calls += 1,
            b')' => calls = calls.saturating_sub(1),
            _ => {}
        }
        braces + calls > DEEPEST
    })
}
/// One text of an owner as a file of its own.
fn parse(key: &str, value: &str) -> Option<FluentResource> {
    if too_deep(value) { None } else { FluentResource::try_new(entry(key, value)).ok() }
}
fn entry(key: &str, value: &str) -> String {
    let lines: String = value.lines().map(|l| format!("\n    {l}")).collect();
    format!("{key} ={lines}\n")
}
/// Everything that a text takes from outside: `$count`, but also calls and other texts, which nobody promises.
fn asked(p: &Pattern<&str>, out: &mut BTreeSet<String>) {
    fn inline(e: &InlineExpression<&str>, out: &mut BTreeSet<String>) {
        match e {
            InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {}
            InlineExpression::VariableReference { id } => _ = out.insert(format!("${}", id.name)),
            InlineExpression::FunctionReference { id, .. } => _ = out.insert(format!("{}()", id.name)),
            InlineExpression::MessageReference { id, .. } => _ = out.insert(id.name.into()),
            InlineExpression::TermReference { id, .. } => _ = out.insert(format!("-{}", id.name)),
            InlineExpression::Placeable { expression } => expression_of(expression, out),
        }
    }
    fn expression_of(e: &Expression<&str>, out: &mut BTreeSet<String>) {
        match e {
            Expression::Inline(e) => inline(e, out),
            Expression::Select { selector, variants } => {
                inline(selector, out);
                variants.iter().for_each(|v| asked(&v.value, out));
            }
        }
    }
    for e in &p.elements {
        if let PatternElement::Placeable { expression } = e {
            expression_of(expression, out);
        }
    }
}
/// Every text of a file as it is written, without the indent.
fn split(source: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut last = None;
    for line in source.lines() {
        if line.starts_with(|c: char| c.is_ascii_alphabetic())
            && let Some((key, value)) = line.split_once('=')
        {
            let key = key.trim().to_string();
            out.insert(key.clone(), value.trim().into());
            last = Some(key);
        } else if line.starts_with([' ', '}']) && !line.trim().is_empty() {
            if let Some(text) = last.as_ref().and_then(|k| out.get_mut(k)) {
                text.push('\n');
                text.push_str(line.strip_prefix("    ").unwrap_or(line));
            }
        } else {
            last = None;
        }
    }
    out
}

impl Texts {
    pub fn load(files: impl Iterator<Item = (String, String)>) -> Result<Self, ThemeError> {
        let (mut all, mut sources) = (HashMap::new(), HashMap::new());
        for (locale, source) in files {
            let bad = |e: String| ThemeError::Texts(format!("locales/{locale}.ftl: {e}"));
            let language: LanguageIdentifier = locale.parse().map_err(|e| bad(format!("{e:?}")))?;
            sources.insert(locale.clone(), split(&source));
            let resource = FluentResource::try_new(source).map_err(|(_, e)| bad(format!("{e:?}")))?;
            let mut bundle = FluentBundle::new_concurrent(vec![language]);
            // Invisible marks around every value would get into titles and descriptions for search engines.
            bundle.set_use_isolating(false);
            bundle.add_resource(resource).map_err(|e| bad(format!("{e:?}")))?;
            all.insert(locale, bundle);
        }
        Ok(Texts { bundles: all, sources })
    }
    fn of<'a>(&self, locale: &'a str) -> [&'a str; 3] {
        [locale, locale.split('-').next().unwrap_or_default(), FALLBACK]
    }

    /// Every text of the theme as an owner would see it in this language, with the language that it is really in.
    pub fn all(&self, locale: &str) -> BTreeMap<&str, (&str, &str)> {
        let mut out = BTreeMap::new();
        for l in self.of(locale).into_iter().rev() {
            if let Some((l, texts)) = self.sources.get_key_value(l) {
                out.extend(texts.iter().map(|(k, v)| (k.as_str(), (v.as_str(), l.as_str()))));
            }
        }
        out
    }
    /// Whether an owner may write this instead.
    pub fn check(&self, key: &str, value: &str) -> Result<(), BadText> {
        let allowed = |b: &FluentBundle<FluentResource>| {
            let mut out = BTreeSet::new();
            b.get_message(key).and_then(|m| m.value()).map(|p| asked(p, &mut out)).map(|()| out)
        };
        // One language may use less than another: a plural needs a number, and a plain word does not.
        let given: Vec<BTreeSet<String>> = self.bundles.values().filter_map(allowed).collect();
        if given.is_empty() {
            return Err(BadText::Unknown);
        }
        let mut given: BTreeSet<String> = given.into_iter().flatten().filter(|n| n.starts_with('$')).collect();
        // A number comes in two ways, see `get`.
        for n in given.clone() {
            given.insert(n.strip_suffix("_text").map_or_else(|| format!("{n}_text"), str::to_string));
        }
        let r = parse(key, value).ok_or(BadText::Broken)?;
        let mut entries = r.entries();
        let (Some(Entry::Message(m)), None) = (entries.next(), entries.next()) else { return Err(BadText::Broken) };
        let (Some(value), true, true) = (&m.value, m.attributes.is_empty(), m.id.name == key) else { return Err(BadText::Broken) };
        let mut wanted = BTreeSet::new();
        asked(value, &mut wanted);
        wanted.into_iter().find(|w| !given.contains(w)).map_or(Ok(()), |w| Err(BadText::Strange(w)))
    }

    /// `pt-BR` → `pt` → `en`. A whole number `n` is also given as `n_text`, written in the way of the language.
    pub fn get(&self, own: Option<&OwnWords>, locale: &str, key: &str, given: &[(String, Value)]) -> Option<String> {
        let theirs = self.of(locale).into_iter().filter_map(|l| self.bundles.get(l));
        let (bundle, message) = own.map(|o| &o.0).into_iter().chain(theirs).find_map(|b| Some((b, b.get_message(key)?)))?;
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
        self.bundles.get(locale).is_some_and(|b| b.has_message(key))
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
        let f = |n: i64| t.get(None, "uk", "found", &[("count".into(), n.into())]).unwrap();
        assert_eq!([f(1), f(3), f(11), f(21), f(12_345)], ["1 товар", "3 товари", "11 товарів", "21 товар", "12\u{a0}345 товарів"]);
    }

    #[test]
    fn owners_words_are_checked_and_go_first() {
        let t = Texts::load(sources().into_iter()).unwrap();
        for (key, good) in [
            ("find", "Шукати"),
            ("page", "Сторінка { $number_text }"),
            ("page", "Сторінка { $number }"),
            ("products-found", "{ $count ->\n    [one] { $count_text } річ\n   *[other] { $count_text } речей\n}"),
            ("products-found", "Товарів: { $count_text }"),
            ("newest", "Перший рядок\n\nдругий"),
        ] {
            assert_eq!(t.check(key, good), Ok(()), "{key} = {good}");
        }
        for (key, bad, why) in [
            ("nema", "x", BadText::Unknown),
            ("find", "{ $count", BadText::Broken),
            ("find", "a\n.title = b", BadText::Broken),
            ("products-found", "{ $count ->\n    [one] річ\n}", BadText::Broken),
            ("find", "{ $count_text }", BadText::Strange("$count_text".into())),
            ("find", "{ home }", BadText::Strange("home".into())),
            ("find", "{ NUMBER(1) }", BadText::Strange("NUMBER()".into())),
        ] {
            assert_eq!(t.check(key, bad), Err(why), "{key} = {bad}");
        }
        for endless in ["{", "{ A(", "{{", "{ $x ->\n [a] {"] {
            assert_eq!(t.check("find", &endless.repeat(100_000)), Err(BadText::Broken));
        }
        assert_eq!(t.check("find", &":( ".repeat(500)), Ok(()), "sad, but a text");
        let words = BTreeMap::from([("find".to_string(), "Szukaj".to_string()), ("home".into(), "{ broken".into())]);
        let own = OwnWords::new("pl", words.iter());
        let say = |key| t.get(Some(&own), "pl", key, &[]).unwrap();
        assert_eq!((say("find").as_str(), say("home").as_str(), say("skip").as_str()), ("Szukaj", "Home", "Skip to content"));
        // Every text can be saved again exactly as it is shown.
        for locale in ["uk", "en"] {
            for (key, (text, _)) in t.all(locale) {
                assert_eq!(t.check(key, text), Ok(()), "{locale}: {key} = {text}");
            }
        }
        assert_eq!(t.all("pl")["find"], (t.all("en")["find"].0, "en"));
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
