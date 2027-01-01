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
pub struct OwnWords {
    id: u64,
    bundle: FluentBundle<FluentResource>,
}
impl OwnWords {
    /// See [`crate::Theme::id`].
    pub fn id(&self) -> u64 {
        self.id
    }
    /// What does not fit any more, say after an update of the theme, is left out.
    pub fn new<'a>(locale: &str, words: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        let mut bundle = FluentBundle::new_concurrent(locale.parse().into_iter().collect());
        bundle.set_use_isolating(false);
        for (key, value) in words {
            if let Some(r) = parse(key, value) {
                bundle.add_resource_overriding(r);
            } else {
                tracing::warn!(locale, key, "a text of the owner is broken");
            }
        }
        OwnWords { id: crate::next_id(), bundle }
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
/// How much a template may give to a text, and how much it may get.
#[derive(Clone, Copy)]
pub struct Limits {
    given: usize,
    got: usize,
}
impl Limits {
    pub const THEME: Limits = Limits { given: usize::MAX, got: usize::MAX };
    /// A text may repeat what it gets a hundred times, and a module may ask for it in a loop.
    pub const GUEST: Limits = Limits { given: 1000, got: 16 << 10 };

    pub fn check(self, given: &[(String, Value)]) -> Result<(), String> {
        let long = given.iter().find(|(_, v)| v.as_str().map_or_else(|| v.len().unwrap_or(0) > 0, |s| s.len() > self.given));
        match long {
            Some((name, _)) if self.given < usize::MAX => Err(format!("{name} is longer than {} characters or not a text", self.given)),
            _ => Ok(()),
        }
    }
    pub fn check_text(self, text: String) -> Result<String, String> {
        if text.len() > self.got { Err(format!("a text is longer than {} KB", self.got >> 10)) } else { Ok(text) }
    }
}
/// As the database knows it. A text with another name is shown as it is, but nobody can write it in another way.
fn good_key(key: &str) -> bool {
    (1..=100).contains(&key.len())
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
/// One text of an owner as a file of its own.
fn parse(key: &str, value: &str) -> Option<FluentResource> {
    // Together with the indent: a line of the text must not look like the beginning of another one.
    let whole = entry(key, value);
    if rc_kernel::fluent::too_deep(&whole) { None } else { FluentResource::try_new(whole).ok() }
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
    /// The same language may come several times: a child theme changes some of the texts of its parent.
    pub fn load(files: impl Iterator<Item = (String, String)>) -> Result<Self, ThemeError> {
        let (mut all, mut sources) = (HashMap::new(), HashMap::new());
        for (locale, source) in files {
            let bad = |e: String| ThemeError::Texts(format!("locales/{locale}.ftl: {e}"));
            if rc_kernel::fluent::too_deep(&source) {
                return Err(bad("too many braces in one text".into()));
            }
            let language: LanguageIdentifier = locale.parse().map_err(|e| bad(format!("{e:?}")))?;
            sources.entry(locale.clone()).or_insert_with(BTreeMap::new).extend(split(&source));
            let resource = FluentResource::try_new(source).map_err(|(_, e)| bad(format!("{e:?}")))?;
            let bundle = all.entry(locale).or_insert_with(|| {
                let mut b = FluentBundle::new_concurrent(vec![language]);
                // Invisible marks around every value would get into titles and descriptions for search engines.
                b.set_use_isolating(false);
                b
            });
            bundle.add_resource_overriding(resource);
        }
        Ok(Texts { bundles: all, sources })
    }
    fn of<'a>(&self, locale: &'a str) -> [&'a str; 3] {
        [locale, locale.split('-').next().unwrap_or_default(), FALLBACK]
    }

    /// Every text that an owner may change, as it looks in this language, with the language that it is really in.
    pub fn all(&self, locale: &str) -> BTreeMap<&str, (&str, &str)> {
        let mut out = BTreeMap::new();
        for l in self.of(locale).into_iter().rev() {
            if let Some((l, texts)) = self.sources.get_key_value(l) {
                out.extend(texts.iter().filter(|t| good_key(t.0)).map(|(k, v)| (k.as_str(), (v.as_str(), l.as_str()))));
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
        if given.is_empty() || !good_key(key) {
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
        let (bundle, message) = own.map(|o| &o.bundle).into_iter().chain(theirs).find_map(|b| Some((b, b.get_message(key)?)))?;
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
    use crate::files::standard;

    fn sources() -> Vec<(String, String)> {
        let text = |data: &[u8]| String::from_utf8(data.to_vec()).unwrap();
        let locale = |n: &str| Some(n.strip_prefix("locales/")?.strip_suffix(".ftl")?.to_string());
        standard().iter().filter_map(|(n, data)| Some((locale(n)?, text(data)))).collect()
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
        let odd = Texts::load([("en".to_string(), "a_b = x\na-b = y".to_string())].into_iter()).unwrap();
        assert_eq!((odd.check("a_b", "z"), odd.all("en").len()), (Err(BadText::Unknown), 1), "the database has no place for it");
        let words = BTreeMap::from([("find".to_string(), "Szukaj".to_string()), ("home".into(), "{ broken".into())]);
        let own = OwnWords::new("pl", words.iter().map(|(k, v)| (k.as_str(), v.as_str())));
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
        for (file, data) in standard().iter().filter(|f| f.0.ends_with(".html")) {
            let html = String::from_utf8(data.to_vec()).unwrap();
            // t("key") and t({"value": "key", …}[value])
            let mut asked: Vec<&str> = html.split(" t(\"").skip(1).filter_map(|p| p.split('"').next()).collect();
            for map in html.split(" t({").skip(1).filter_map(|p| p.split('}').next()) {
                asked.extend(map.split(',').filter_map(|pair| pair.rsplit('"').nth(1)));
            }
            for key in asked {
                // `t("cart-" ~ page.note)`: whoever gives the other half answers for it.
                let found = if key.ends_with('-') { texts.all("en").keys().any(|k| k.starts_with(key)) } else { texts.has("en", key) };
                assert!(found, "{file} asks for {key}");
            }
        }
    }
}
