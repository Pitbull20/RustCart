//! How the storefront looks: templates, texts, styles. A template gets a ready model of the page and cannot reach
//! anything else, so a mistake in it spoils one page and not the shop.

mod format;
mod texts;

pub use format::{direction, language_name, read_number, same_sign};
use minijinja::syntax::SyntaxConfig;
use minijinja::value::{Kwargs, Object, Serde, Value};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior, context};
use rust_embed::RustEmbed;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use texts::Texts;
pub use texts::{BadText, OwnWords};

/// A debug build reads the files from the disk every time.
#[derive(RustEmbed)]
#[folder = "../../themes/default/"]
struct Files;

/// A page takes a few thousand steps. An endless loop must not take a processor away from the shop.
const FUEL: u64 = 2_000_000;

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("the theme is broken: {0:#}")]
    Template(#[from] Error),
    #[error("the theme is broken: {0}")]
    Texts(String),
}

/// A style, a script or a picture of the theme.
#[derive(Clone)]
pub struct Asset {
    pub data: Cow<'static, [u8]>,
    pub mime: &'static str,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct Theme(Arc<Inner>);
struct Inner {
    env: Environment<'static>,
    texts: Arc<Texts>,
    /// By the public name, which has a fingerprint.
    assets: HashMap<String, Asset>,
}

impl Theme {
    pub fn load() -> Result<Self, ThemeError> {
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.set_auto_escape_callback(|_| AutoEscape::Html);
        env.set_formatter(write);
        env.set_fuel(Some(FUEL));
        env.set_syntax(SyntaxConfig::builder().trim_blocks(true).lstrip_blocks(true).build()?);
        let mut assets = HashMap::new();
        let mut public: HashMap<String, String> = HashMap::new();
        let mut names: Vec<_> = Files::iter().collect();
        // Styles go last: they mention other files by their names.
        names.sort_by_key(|n| n.ends_with(".css"));
        for name in names {
            let Some(file) = Files::get(&name) else { continue };
            if let Some(short) = name.strip_prefix("assets/") {
                let mut data = file.data;
                if short.ends_with(".css") {
                    let mut text = String::from_utf8_lossy(&data).into_owned();
                    for (other, url) in &public {
                        text = text.replace(&format!("url({other})"), &format!("url({url})"));
                    }
                    data = text.into_bytes().into();
                }
                let print = hex::encode(&Sha256::digest(&data)[..6]);
                let shown = short.rsplit_once('.').map_or_else(|| format!("{short}-{print}"), |(a, b)| format!("{a}-{print}.{b}"));
                public.insert(short.to_string(), format!("/theme/{shown}"));
                assets.insert(shown, Asset { data, mime: mime(short) });
            } else if name.ends_with(".html") {
                env.add_template_owned(name.to_string(), String::from_utf8_lossy(&file.data).into_owned())?;
            }
        }
        let texts = Arc::new(Texts::load(Files::iter().filter_map(|n| {
            let locale = n.strip_prefix("locales/")?.strip_suffix(".ftl")?.to_string();
            Some((locale, String::from_utf8_lossy(&Files::get(&n)?.data).into_owned()))
        }))?);
        functions(&mut env, texts.clone(), public);
        Ok(Theme(Arc::new(Inner { env, texts, assets })))
    }

    /// In a debug build the theme is read again, so a changed file is seen after a reload. Not more often than once
    /// a second: a page and all its files come from one reading.
    pub fn current(&self) -> Self {
        static LAST: Mutex<Option<(Instant, Theme)>> = Mutex::new(None);
        if !cfg!(debug_assertions) {
            return self.clone();
        }
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, theme)) = last.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(1)) {
            return theme.clone();
        }
        let theme = Theme::load().unwrap_or_else(|e| {
            tracing::error!(error = %e, "the last theme that worked is used");
            self.clone()
        });
        *last = Some((Instant::now(), theme.clone()));
        theme
    }

    /// `page` is the name of the file without the folder and the extension. The model must have `locale`.
    pub fn render(&self, page: &str, model: &impl Serialize, own: Option<Arc<OwnWords>>) -> Result<String, ThemeError> {
        let model = Value::from(Serde(model));
        let model = match own {
            Some(own) => context! { own_words => Value::from_object(Own(own)), ..model },
            None => model,
        };
        Ok(self.0.env.get_template(&format!("pages/{page}.html"))?.render(model)?)
    }
    /// Every text with the language that it is really in.
    pub fn texts(&self, locale: &str) -> BTreeMap<&str, (&str, &str)> {
        self.0.texts.all(locale)
    }
    pub fn check_text(&self, key: &str, value: &str) -> Result<(), BadText> {
        self.0.texts.check(key, value)
    }

    pub fn asset(&self, public: &str) -> Option<Asset> {
        self.0.assets.get(public).cloned()
    }
}
/// Travels through a template to the function `t`.
struct Own(Arc<OwnWords>);
impl std::fmt::Debug for Own {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("own words")
    }
}
impl Object for Own {}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Texts without the mark of safety are escaped. MiniJinja does it too, but it also turns every slash into five
/// characters, and a page of a shop is mostly addresses.
fn write(out: &mut Output, state: &mut State, value: &Value) -> Result<(), Error> {
    let text = value.as_str().filter(|_| !value.is_safe() && matches!(state.auto_escape(), AutoEscape::Html));
    let Some(text) = text else { return minijinja::escape_formatter(out, state, value) };
    let mut rest = text;
    while let Some(at) = rest.find(['&', '<', '>', '"', '\'']) {
        out.write_str(&rest[..at])?;
        out.write_str(match rest.as_bytes()[at] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => "&#39;",
        })?;
        rest = &rest[at + 1..];
    }
    Ok(out.write_str(rest)?)
}
fn locale(state: &State) -> String {
    state.lookup("locale").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}
fn field(v: &Value, name: &str) -> Result<Value, Error> {
    v.get_attr(name)
}

/// What templates may call, besides what Jinja itself has.
fn functions(env: &mut Environment<'static>, texts: Arc<Texts>, public: HashMap<String, String>) {
    // t("products-found", count=5)
    env.add_function("t", move |state: &State, key: &str, args: Kwargs| -> Result<String, Error> {
        let mut given = Vec::new();
        for name in args.args() {
            given.push((name.to_string(), args.get::<Value>(name)?));
        }
        let own = state.lookup("own_words");
        let own = own.as_ref().and_then(|o| o.downcast_object_ref::<Own>()).map(|o| &*o.0);
        texts
            .get(own, &locale(state), key, &given)
            .ok_or_else(|| Error::new(ErrorKind::InvalidOperation, format!("there is no text \"{key}\"")))
    });
    env.add_function("asset", move |name: &str| {
        public.get(name).cloned().ok_or_else(|| Error::new(ErrorKind::InvalidOperation, format!("there is no file assets/{name}")))
    });
    // {{ product.price|money }}
    env.add_filter("money", |state: &State, price: Value| -> Result<String, Error> {
        let (amount, currency) = (field(&price, "amount")?, field(&price, "currency")?);
        let several = state.lookup("ambiguous_currencies").is_some_and(|v| v.is_true());
        Ok(format::money(&locale(state), amount.as_str().unwrap_or_default(), currency.as_str().unwrap_or_default(), several))
    });
    env.add_filter("sign", |currency: &str| format::sign(currency).to_string());
    env.add_filter("number", |state: &State, n: Value| format::number(&locale(state), &n.to_string()));
    env.add_filter("date", |state: &State, d: &str| format::date(&locale(state), d));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_become_code() {
        let theme = Theme::load().unwrap();
        let evil = "\"><script>alert('1')</script>&amp;/x";
        let model = serde_json::json!({
            "locale": "uk", "direction": "ltr", "store": { "name": evil, "url": "/" }, "status": "draft",
            "head": { "title": evil, "description": evil, "canonical": null, "languages": [], "noindex": true, "picture": null,
                      "structured": { "name": "</script><script>alert(1)</script>" } }
        });
        let html = theme.render("closed", &model, None).unwrap();
        assert!(html.contains("<h1>&quot;&gt;&lt;script&gt;alert(&#39;1&#39;)&lt;/script&gt;&amp;amp;/x</h1>"), "{html}");
        assert_eq!(html.matches("<script").count(), 2, "the script of the theme and the data for search engines");
        assert!(theme.render("closed", &serde_json::json!({ "locale": "uk" }), None).is_err(), "a missing field is a mistake");
    }

    #[test]
    fn the_theme_is_whole() {
        let theme = Theme::load().unwrap();
        let css = theme.0.assets.iter().find(|(name, _)| name.ends_with(".css")).unwrap().1;
        let css = String::from_utf8_lossy(&css.data);
        for font in css.split("url(").skip(1).map(|u| u.split(')').next().unwrap()) {
            assert!(theme.asset(font.strip_prefix("/theme/").expect(font)).is_some(), "{font}");
        }
        assert!(theme.asset("../theme.toml").is_none() && theme.asset("shop.css").is_none());
    }
}
