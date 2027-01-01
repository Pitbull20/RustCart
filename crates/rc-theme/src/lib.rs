//! How the storefront looks: templates, texts, styles. A template gets a ready model of the page and cannot reach
//! anything else, so a mistake in it spoils one page and not the shop.

mod countries;
mod depth;
pub mod files;
mod format;
mod guest;
pub mod manifest;
mod plain;
mod texts;
mod themes;

pub use countries::{countries, country_name};
use files::Files;
pub use format::{direction, language_name, read_number, same_sign};
pub use guest::Guest;
use manifest::{Manifest, Setting};
use minijinja::syntax::SyntaxConfig;
use minijinja::value::{Kwargs, Object, Serde, Value};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior, context};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
pub use texts::{BadText, OwnWords};
use texts::{Limits, Texts};
pub use themes::{Edits, Found, Themes, folders, good_code};

/// The theme that comes with the program, and the end of every chain of parents.
pub const STANDARD: &str = "default";

/// A page takes a few thousand steps. An endless loop must not take a processor away from the shop.
const FUEL: u64 = 2_000_000;

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("the theme is broken: {0:#}")]
    Template(#[from] Error),
    #[error("the theme is broken: {0}")]
    Texts(String),
    #[error("the theme is broken: {0}")]
    Manifest(String),
    #[error("the theme cannot be read: {0}")]
    Files(String),
    /// Of a module.
    #[error("{0}")]
    Guest(String),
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
    id: u64,
    env: Environment<'static>,
    texts: Arc<Texts>,
    /// By the public name, which has a fingerprint.
    assets: HashMap<String, Asset>,
    /// From the name in the folder to the public one.
    public: HashMap<String, String>,
    settings: Vec<Setting>,
}
/// Files of one theme. A theme is built of several: the standard one, its child, a child of the child.
pub struct Layer {
    pub code: String,
    pub files: Files,
}

impl Theme {
    /// The standard one goes first. Every next layer covers files of those before it.
    ///
    /// A template of a certain layer can be named with its code: `{% extends "default:pages/home.html" %}` changes a
    /// part of the page of the parent instead of copying all of it.
    pub fn build(layers: &[Layer]) -> Result<Self, ThemeError> {
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        env.set_auto_escape_callback(|_| AutoEscape::Html);
        env.set_formatter(write);
        env.set_fuel(Some(FUEL));
        env.set_syntax(syntax()?);
        let text = |data: &[u8]| String::from_utf8_lossy(data).into_owned();
        let (mut whole, mut locales) = (BTreeMap::new(), Vec::new());
        let (mut written, mut settings) = (Vec::new(), Vec::new());
        let (mut styles, mut scripts) = (Vec::new(), Vec::new());
        for Layer { code, files } in layers {
            let manifest = files.get("theme.toml").ok_or_else(|| ThemeError::Manifest(format!("{code}/theme.toml is missing")))?;
            let m = Manifest::parse(code, manifest)?;
            manifest::merge(&mut written, m.settings);
            settings = manifest::read(code, &written)?;
            for (all, own) in [(&mut styles, m.styles), (&mut scripts, m.scripts)] {
                for name in own {
                    if !all.contains(&name) {
                        all.push(name);
                    }
                }
            }
            for (path, data) in files {
                if path.ends_with(".html") {
                    depth::check(&text(data), &syntax()?).map_err(|e| ThemeError::Files(format!("{code}:{path}: {e}")))?;
                    env.add_template_owned(format!("{code}:{path}"), text(data))?;
                }
                if path.ends_with(".css")
                    && let Some(line) = files::unclosed(&text(data))
                {
                    return Err(ThemeError::Files(format!("{code}:{path}:{line}: this brace is not closed, or there is nothing to close")));
                }
                if let Some(locale) = path.strip_prefix("locales/").and_then(|p| p.strip_suffix(".ftl")) {
                    locales.push((locale.to_string(), text(data)));
                }
                whole.insert(path.as_str(), data);
            }
        }
        let (mut assets, mut public) = (HashMap::new(), HashMap::<String, String>::new());
        let mut names: Vec<_> = whole.iter().filter_map(|(path, data)| Some((path.strip_prefix("assets/")?, *data))).collect();
        // Styles go last: they mention other files by their names.
        names.sort_by_key(|n| n.0.ends_with(".css"));
        for (short, data) in names {
            let mut data = data.clone();
            if short.ends_with(".css") {
                let mut css = text(&data);
                for (other, url) in &public {
                    css = css.replace(&format!("url({other})"), &format!("url({url})"));
                }
                data = css.into_bytes().into();
            }
            let print = fingerprint(&data);
            let shown = short.rsplit_once('.').map_or_else(|| format!("{short}-{print}"), |(a, b)| format!("{a}-{print}.{b}"));
            public.insert(short.to_string(), format!("/theme/{shown}"));
            assets.insert(shown, Asset { data, mime: mime(short) });
        }
        for (path, data) in whole.iter().filter(|f| f.0.ends_with(".html")) {
            env.add_template_owned(path.to_string(), text(data))?;
        }
        let links = |names: Vec<String>| -> Result<Vec<String>, ThemeError> {
            let one = |n: String| public.get(&n).cloned().ok_or_else(|| ThemeError::Manifest(format!("there is no file assets/{n}")));
            names.into_iter().map(one).collect()
        };
        env.add_global("styles", Value::from(links(styles)?));
        env.add_global("scripts", Value::from(links(scripts)?));
        let texts = Arc::new(Texts::load(locales.into_iter())?);
        texts_of(&mut env, texts.clone(), Limits::THEME);
        formats(&mut env);
        let known = public.clone();
        env.add_function("asset", move |name: &str| {
            known.get(name).cloned().ok_or_else(|| Error::new(ErrorKind::InvalidOperation, format!("there is no file assets/{name}")))
        });
        Ok(Theme(Arc::new(Inner { id: next_id(), env, texts, assets, public, settings })))
    }
    pub fn standard() -> Result<Self, ThemeError> {
        Theme::build(&[Layer { code: STANDARD.into(), files: files::standard() }])
    }

    /// `page` is the name of the file without the folder and the extension. The model must have `locale`.
    pub fn render(&self, page: &str, model: &impl Serialize, of_store: &OfStore) -> Result<String, ThemeError> {
        let model = Value::from(Serde(model));
        // Whatever is missing is as the theme has it, so a template never asks for what is not there.
        let settings = Value::from(Serde(&manifest::effective(self.settings(), &of_store.settings)));
        let model = context! { settings, settings_url => &of_store.settings_url, ..model };
        let model = match &of_store.words {
            Some(own) => context! { own_words => Value::from_object(Own(own.clone())), ..model },
            None => model,
        };
        Ok(self.0.env.get_template(&format!("pages/{page}.html"))?.render(model)?)
    }
    /// A letter: `mail/<name>.html` with the blocks `subject` and `main`. People whose mail program shows no HTML read the
    /// same words, so there is nothing else to write for them.
    pub fn letter(&self, name: &str, model: &impl Serialize, of_store: &OfStore) -> Result<LetterText, ThemeError> {
        let settings = Value::from(Serde(&manifest::effective(self.settings(), &of_store.settings)));
        let own = of_store.words.as_ref().map(|own| Value::from_object(Own(own.clone())));
        let model = context! { settings, own_words => own, ..Value::from(Serde(model)) };
        let template = self.0.env.get_template(&format!("mail/{name}.html"))?;
        let mut letter = template.render_captured(model)?;
        let subject = letter.with_state_mut(|s| s.render_block("subject"))?;
        let html = letter.into_output();
        Ok(LetterText { subject: plain::line(&subject), text: plain::text(&html), html })
    }
    /// A block of a module by the template of the theme, `modules/<id>/<template>`. `None` if the theme has none, and
    /// then the module shows it by its own. Texts of the module are there as well.
    pub fn render_guest(
        &self,
        module: &str,
        template: &str,
        guest: &Guest,
        model: &impl Serialize,
        words: Option<&Arc<OwnWords>>,
    ) -> Option<Result<String, ThemeError>> {
        let t = self.0.env.get_template(&format!("modules/{module}/{template}")).ok()?;
        let model = Value::from(Serde(model));
        Some(t.render(context! { of_guest => OfGuest::value(Some(guest.shared()), words), ..model }).map_err(Into::into))
    }
    /// Another one after every change, so what has been made with the same one can be used again.
    pub fn id(&self) -> u64 {
        self.0.id
    }
    pub fn settings(&self) -> &[Setting] {
        &self.0.settings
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
    /// The present version of a file whose public name is of another one.
    fn successor(&self, public: &str) -> Option<Asset> {
        let (name, extension) = public.rsplit_once('.').unwrap_or((public, ""));
        let short = name.rsplit_once('-')?.0;
        let short = if extension.is_empty() { short.to_string() } else { format!("{short}.{extension}") };
        self.asset(self.0.public.get(&short)?.strip_prefix("/theme/")?)
    }
}
fn next_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}
/// Of all templates, whoever has written them.
fn syntax() -> Result<SyntaxConfig, Error> {
    SyntaxConfig::builder().trim_blocks(true).lstrip_blocks(true).build()
}
#[derive(Clone, Debug)]
pub struct LetterText {
    pub subject: String,
    pub html: String,
    /// The same without HTML.
    pub text: String,
}
/// What one store has of its own.
#[derive(Clone, Default)]
pub struct OfStore {
    pub words: Option<Arc<OwnWords>>,
    /// All settings of the theme with the values that are in force.
    pub settings: serde_json::Map<String, serde_json::Value>,
    /// The file that sets variables of styles.
    pub settings_url: Option<String>,
}
/// Travels through a template to the function `t`.
struct Own(Arc<OwnWords>);
impl std::fmt::Debug for Own {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("own words")
    }
}
impl Object for Own {}

/// Texts of a module and what the owner has written instead of them.
struct OfGuest {
    texts: Option<Arc<Texts>>,
    words: Option<Arc<OwnWords>>,
}
impl OfGuest {
    fn value(texts: Option<Arc<Texts>>, words: Option<&Arc<OwnWords>>) -> Value {
        Value::from_object(OfGuest { texts, words: words.cloned() })
    }
}
impl std::fmt::Debug for OfGuest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("texts of a module")
    }
}
impl Object for OfGuest {}

/// A part of a public name that changes together with what is inside.
pub fn fingerprint(data: &[u8]) -> String {
    hex::encode(&Sha256::digest(data)[..6])
}
fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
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

/// `t("products-found", count=5)`.
fn texts_of(env: &mut Environment<'static>, texts: Arc<Texts>, limits: Limits) {
    env.add_function("t", move |state: &State, key: &str, args: Kwargs| -> Result<String, Error> {
        let mut given = Vec::new();
        for name in args.args() {
            given.push((name.to_string(), args.get::<Value>(name)?));
        }
        limits.check(&given).map_err(|e| Error::new(ErrorKind::InvalidOperation, e))?;
        let (guest, own) = (state.lookup("of_guest"), state.lookup("own_words"));
        let guest = guest.as_ref().and_then(|g| g.downcast_object_ref::<OfGuest>());
        let locale = locale(state);
        // A text of the module goes before one of the theme with the same name: the template is about the module.
        let of_module = guest.and_then(|g| g.texts.as_ref()?.get(g.words.as_deref(), &locale, key, &given));
        let own = match guest {
            Some(g) if g.texts.is_none() => g.words.as_deref(),
            _ => own.as_ref().and_then(|o| o.downcast_object_ref::<Own>()).map(|o| &*o.0),
        };
        let found = of_module.or_else(|| texts.get(own, &locale, key, &given));
        let text = found.ok_or_else(|| Error::new(ErrorKind::InvalidOperation, format!("there is no text \"{key}\"")))?;
        limits.check_text(text).map_err(|e| Error::new(ErrorKind::InvalidOperation, e))
    });
}
/// How prices, numbers and dates are written.
fn formats(env: &mut Environment<'static>) {
    // {{ product.price|money }}
    env.add_filter("money", |state: &State, price: Value| -> Result<String, Error> {
        let (amount, currency) = (field(&price, "amount")?, field(&price, "currency")?);
        let several = state.lookup("ambiguous_currencies").is_some_and(|v| v.is_true());
        Ok(format::money(&locale(state), amount.as_str().unwrap_or_default(), currency.as_str().unwrap_or_default(), several))
    });
    env.add_filter("sign", |currency: &str| format::sign(currency).to_string());
    env.add_filter("number", |state: &State, n: Value| format::number(&locale(state), &n.to_string()));
    env.add_filter("date", |state: &State, d: &str| format::date(&locale(state), d));
    // What somebody has typed in several lines. A letter cannot leave it to styles: there are programs that know none.
    env.add_filter("lines", |text: &str| {
        let safe = minijinja::HtmlEscape(text).to_string();
        Value::from_safe_string(safe.replace("\r\n", "\n").replace('\n', "<br>"))
    });
    env.add_filter("country", |state: &State, code: &str| country_name(&locale(state), code).to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> serde_json::Value {
        serde_json::json!({
            "locale": "uk", "direction": "ltr", "store": { "name": "Дім", "url": "/" }, "status": "draft",
            "head": { "title": "x", "description": "", "canonical": null, "languages": [], "noindex": true, "picture": null, "structured": null }
        })
    }

    #[test]
    fn names_cannot_become_code() {
        let theme = Theme::standard().unwrap();
        let evil = "\"><script>alert('1')</script>&amp;/x";
        let mut model = draft();
        model["store"]["name"] = evil.into();
        model["head"]["title"] = evil.into();
        model["head"]["structured"] = serde_json::json!({ "name": "</script><script>alert(1)</script>" });
        let html = theme.render("closed", &model, &OfStore::default()).unwrap();
        assert!(html.contains("<h1>&quot;&gt;&lt;script&gt;alert(&#39;1&#39;)&lt;/script&gt;&amp;amp;/x</h1>"), "{html}");
        assert_eq!(html.matches("<script").count(), 2, "the script of the theme and the data for search engines");
        assert!(
            theme.render("closed", &serde_json::json!({ "locale": "uk" }), &OfStore::default()).is_err(),
            "a missing field is a mistake"
        );
    }

    #[test]
    fn the_theme_is_whole() {
        let theme = Theme::standard().unwrap();
        let css = theme.0.assets.iter().find(|(name, _)| name.ends_with(".css")).unwrap().1;
        let css = String::from_utf8_lossy(&css.data);
        for font in css.split("url(").skip(1).map(|u| u.split(')').next().unwrap()) {
            assert!(theme.asset(font.strip_prefix("/theme/").expect(font)).is_some(), "{font}");
        }
        assert!(theme.asset("../theme.toml").is_none() && theme.asset("shop.css").is_none());
        let old = theme.successor("shop-000000000000.css").unwrap();
        assert_eq!(old.mime, "text/css; charset=utf-8");
        assert!(theme.successor("nema-000000000000.css").is_none() && theme.successor("x").is_none());
    }

    #[test]
    fn the_example_of_a_child_is_whole() {
        let night = files::read(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../themes/night"))).unwrap();
        let layers = [Layer { code: STANDARD.into(), files: files::standard() }, Layer { code: "night".into(), files: night }];
        let theme = Theme::build(&layers).unwrap();
        assert_eq!(theme.settings().last().unwrap().name, "motto");
        let ink = theme.settings().iter().find(|s| s.name == "ink").unwrap();
        assert_eq!(ink.default(), "#f2efe9");
        assert_eq!(theme.texts("uk")["newest"].0, "Щойно приїхало");
    }

    #[test]
    fn a_child_changes_a_part_of_its_parent() {
        let file = |text: &str| Cow::Owned(text.as_bytes().to_vec());
        let child = Files::from([
            ("theme.toml".to_string(), file("name = \"Child\"\nversion = \"1\"\nstyles = [\"mine.css\"]")),
            ("assets/mine.css".into(), file("a { background: url(icon.svg) }")),
            ("locales/uk.ftl".into(), file("closed-draft = Ще трошки")),
            ("pages/closed.html".into(), file("{% extends \"default:pages/closed.html\" %}{% block title %}{{ super() }}!{% endblock %}")),
        ]);
        let layers = [Layer { code: STANDARD.into(), files: files::standard() }, Layer { code: "child".into(), files: child }];
        let theme = Theme::build(&layers).unwrap();
        let html = theme.render("closed", &draft(), &OfStore::default()).unwrap();
        assert!(html.contains("<title>x!</title>") && html.contains("Ще трошки"), "{html}");
        let (at, mine) = (html.find("/theme/shop-").unwrap(), html.find("/theme/mine-").unwrap());
        assert!(at < mine, "own styles go after those of the parent");
        assert_eq!(theme.texts("uk")["find"].1, "uk", "other texts stay");
    }
}
