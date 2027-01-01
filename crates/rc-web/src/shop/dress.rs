//! In which theme a store is shown, with which words and colours.

use super::guests::Stage;
use super::place::Place;
use crate::Web;
use axum::http::HeaderMap;
use rc_app::AppError;
use rc_app::content::theme::{self, AllEdits};
use rc_app::storefront::Visit;
use rc_modules::Shown;
use rc_theme::{OfStore, OwnWords, STANDARD, Theme, manifest};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use uuid::Uuid;

/// The signature of somebody who tries a theme on. A cookie and not an address: they want to walk around.
pub const TRIAL: &str = "theme";

/// What takes longer to make than to use.
#[derive(Clone, Default)]
pub struct Wardrobe(Arc<Mutex<Ready>>);
#[derive(Default)]
struct Ready {
    /// By the store, the language and the module; those of the theme have no module.
    words: HashMap<(Uuid, String, String), (i64, Arc<OwnWords>)>,
    /// Templates of modules, for as long as the module is the same.
    stages: HashMap<String, (Arc<Shown>, Option<Arc<Stage>>)>,
    /// Files with variables, by their names.
    styles: HashMap<String, Arc<str>>,
}
/// They come back by themselves, so forgetting all of them at once does no harm.
const MOST_STYLES: usize = 500;

pub struct Dress {
    pub code: String,
    pub theme: Theme,
    pub of_store: OfStore,
    /// Not the one that everybody sees.
    pub trial: bool,
}

impl Wardrobe {
    pub async fn dress(&self, web: &Web, v: &Visit, headers: &HeaderMap) -> Result<Dress, AppError> {
        let tried = crate::session::cookie(headers, TRIAL).and_then(|s| theme::trial(&web.app, v.front.id, s));
        let trial = tried.is_some();
        let code = tried.as_deref().unwrap_or(&v.front.theme);
        let drafts: AllEdits;
        let edits = if trial {
            drafts = theme::with_draft(&web.app, &v.front.theme_edits, code).await?;
            &drafts
        } else {
            &*v.front.theme_edits
        };
        // What is wrong with it is already in the journal, and is shown in the admin panel.
        let (theme, _) = web.themes.get(code, edits, trial);
        let own = v.front.look.tuned(code);
        let settings = manifest::effective(theme.settings(), own.unwrap_or(&Default::default()));
        // The styles of the standard theme already have its own colours in them.
        let settings_url = (code != STANDARD || own.is_some_and(|o| !o.is_empty())).then(|| {
            let css: Arc<str> = manifest::css(theme.settings(), &settings).into();
            let name = format!("settings-{}.css", rc_theme::fingerprint(css.as_bytes()));
            let mut ready = self.ready();
            if ready.styles.len() >= MOST_STYLES {
                ready.styles.clear();
            }
            ready.styles.insert(name.clone(), css);
            format!("/theme/{name}")
        });
        Ok(Dress { code: code.into(), theme, of_store: OfStore { words: self.words(v, ""), settings, settings_url }, trial })
    }
    fn ready(&self) -> std::sync::MutexGuard<'_, Ready> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// What the owner has written instead of texts of the theme, or of a module.
    pub fn words(&self, v: &Visit, module: &str) -> Option<Arc<OwnWords>> {
        let words = v.front.look.words(&v.locale)?;
        let (key, version) = ((v.front.id, v.locale.clone(), module.to_string()), v.front.look_version);
        let mut ready = self.ready();
        if let Some((_, own)) = ready.words.get(&key).filter(|w| w.0 == version) {
            return Some(own.clone());
        }
        // `acme.faq/title` is a text of a module.
        let of_it = words.iter().filter_map(|(k, text)| match k.split_once('/') {
            Some((m, key)) => (m == module).then_some((key, text.as_str())),
            None => module.is_empty().then_some((k.as_str(), text.as_str())),
        });
        let own = Arc::new(OwnWords::new(&v.locale, of_it));
        ready.words.insert(key, (version, own.clone()));
        Some(own)
    }
    /// Templates and texts of a module that is running.
    pub fn stage(&self, web: &Web, module: &str) -> Option<Arc<Stage>> {
        let shown = web.modules.shown(module)?;
        if let Some((_, stage)) = self.ready().stages.get(module).filter(|s| Arc::ptr_eq(&s.0, &shown)) {
            return stage.clone();
        }
        let stage = match Stage::new(&shown) {
            Ok(s) => Some(Arc::new(s)),
            Err(e) => {
                web.modules.complain(module, &format!("its templates cannot be shown: {e}"));
                None
            }
        };
        self.ready().stages.insert(module.into(), (shown, stage.clone()));
        stage
    }
    /// `None` if this process has not made it: another one has, or this one has started since then.
    pub fn style(&self, name: &str) -> Option<Arc<str>> {
        self.ready().styles.get(name).cloned()
    }
}

/// `?theme=…` puts a theme on, and an empty one takes it off. Whoever has no rights here has only the signature.
pub fn trial_cookie(web: &Web, v: &Visit, place: &Place) -> Option<String> {
    let asked = place.query.theme.as_deref()?;
    let good = theme::trial(&web.app, v.front.id, asked).is_some();
    let (value, age) = if good { (asked, 24 * 3600) } else { ("", 0) };
    Some(format!("{TRIAL}={value}; Path=/; Max-Age={age}; SameSite=Lax; HttpOnly"))
}
