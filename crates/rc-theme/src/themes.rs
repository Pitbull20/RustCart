//! All themes of the shop. A folder on the disk is looked at not more often than once a second, and a theme is built
//! anew only when something in it, or in those that it is made of, has been changed. If it cannot be built, the last
//! one that could is shown: a mistake in a file must not close the shop.

use crate::files;
use crate::manifest::Manifest;
use crate::{Asset, Layer, STANDARD, Theme, ThemeError};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Files that have been changed in the admin panel, by the code of the theme. They cover those of its folder.
/// The number grows with every change.
pub type Edits = HashMap<String, (i64, BTreeMap<String, String>)>;

/// A child of a child is enough for everybody.
const LONGEST_CHAIN: usize = 5;
/// Pages that are open now ask for files of the theme as it was a minute ago.
const REMEMBERED: usize = 8;
const REST: Duration = Duration::from_secs(1);
type Print = [u8; 32];
type Stamp = Vec<(Print, i64)>;

/// Cheap to clone.
#[derive(Clone)]
pub struct Themes(Arc<Shared>);
struct Shared {
    root: Option<PathBuf>,
    standard: Theme,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    looked: HashMap<String, (Instant, Print)>,
    /// The second part of the key tells a draft from what everybody sees.
    built: HashMap<(String, bool), Built>,
    before: VecDeque<Theme>,
}
struct Built {
    stamp: Stamp,
    theme: Theme,
    problem: Option<String>,
    /// What could not be shown since it was built: some mistakes wait for a certain page.
    failed: Option<String>,
}
/// A theme that may be chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub code: String,
    /// Empty if its `theme.toml` cannot be read.
    pub name: String,
    pub version: String,
    pub description: String,
    pub problem: Option<String>,
}

impl Themes {
    /// `root` has a folder for every theme. It may not exist: then there is only the standard one.
    pub fn new(root: Option<PathBuf>) -> Result<Self, ThemeError> {
        Ok(Themes(Arc::new(Shared { root, standard: Theme::standard()?, state: Mutex::default() })))
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The theme as it is now, together with what is wrong with it. Never fails: there is always something to show.
    pub fn get(&self, code: &str, edits: &Edits, draft: bool) -> (Theme, Option<String>) {
        let mut state = self.state();
        let key = (code.to_string(), draft);
        let chain = self.chain(code, edits);
        let stamp: Stamp = match &chain {
            Ok(all) => all.iter().map(|c| (self.print(&mut state, c), edits.get(c).map_or(0, |e| e.0))).collect(),
            Err(_) => vec![(self.print(&mut state, code), edits.get(code).map_or(0, |e| e.0))],
        };
        if let Some(b) = state.built.get(&key).filter(|b| b.stamp == stamp) {
            return (b.theme.clone(), b.problem.clone());
        }
        let fresh = chain.and_then(|all| all.iter().map(|c| self.layer(c, edits)).collect::<Result<Vec<_>, _>>());
        let old = state.built.remove(&key);
        let (theme, problem) = match fresh.and_then(|layers| Theme::build(&layers)) {
            Ok(theme) => (theme, None),
            Err(e) => {
                tracing::error!(theme = code, error = %e, "the last version that worked is shown");
                (old.as_ref().map_or_else(|| self.0.standard.clone(), |b| b.theme.clone()), Some(e.to_string()))
            }
        };
        if let Some(b) = old {
            state.before.push_front(b.theme);
            state.before.truncate(REMEMBERED);
        }
        state.built.insert(key, Built { stamp, theme: theme.clone(), problem: problem.clone(), failed: None });
        (theme, problem)
    }
    /// For a page that this theme cannot show.
    pub fn standard(&self) -> Theme {
        self.0.standard.clone()
    }

    /// A file by its public name, of any theme that is or has been in use. `false`: there is no such version any more,
    /// and this is the present one, which must not be remembered under that name.
    pub fn asset(&self, public: &str) -> Option<(Asset, bool)> {
        let state = self.state();
        let all = || state.built.values().map(|b| &b.theme).chain(&state.before).chain([&self.0.standard]);
        let exact = all().find_map(|t| t.asset(public)).map(|a| (a, true));
        exact.or_else(|| all().find_map(|t| t.successor(public)).map(|a| (a, false)))
    }

    /// A page has been shown by the standard theme, because this one could not do it. Whoever looks at the list of
    /// themes learns about it there.
    pub fn failed(&self, code: &str, page: &str, error: &ThemeError) {
        if let Some(b) = self.state().built.get_mut(&(code.to_string(), false)) {
            // Without all variables of the page, which the journal has.
            let error = if let ThemeError::Template(e) = error { e.to_string() } else { error.to_string() };
            b.failed = Some(format!("pages/{page}.html cannot be shown, the standard theme does it instead: {error}"));
        }
    }

    /// All that can be chosen, the standard one first. Every one is built, so the list knows what is wrong with it.
    pub fn list(&self, edits: &Edits) -> Vec<Found> {
        let mut codes = self.0.root.as_deref().map(folders).unwrap_or_default();
        codes.insert(0, STANDARD.into());
        let one = |code: String| {
            let problem = self.get(&code, edits, false).1;
            let failed = || self.state().built.get(&(code.clone(), false)).and_then(|b| b.failed.clone());
            let problem = problem.or_else(failed);
            match self.manifest(&code, edits) {
                Ok(m) => Found { code, name: m.name, version: m.version, description: m.description, problem },
                Err(e) => Found { code, problem: problem.or_else(|| Some(e.to_string())), ..Default::default() },
            }
        };
        codes.into_iter().map(one).collect()
    }
    pub fn exists(&self, code: &str) -> bool {
        code == STANDARD || self.folder(code).is_ok_and(|f| f.join("theme.toml").is_file())
    }
    /// Files of the theme and of all its parents, the standard one first.
    pub fn layers(&self, code: &str, edits: &Edits) -> Result<Vec<Layer>, ThemeError> {
        self.chain(code, edits)?.iter().map(|c| self.layer(c, edits)).collect()
    }

    fn folder(&self, code: &str) -> Result<PathBuf, ThemeError> {
        let root = self.0.root.as_ref().filter(|_| good_code(code));
        let path = root.map(|r| r.join(code)).filter(|p| p.is_dir());
        path.ok_or_else(|| ThemeError::Files(format!("there is no theme \"{code}\"")))
    }
    fn layer(&self, code: &str, edits: &Edits) -> Result<Layer, ThemeError> {
        let mut all = if code == STANDARD { files::standard() } else { files::read(&self.folder(code)?)? };
        for (path, text) in edits.get(code).iter().flat_map(|e| &e.1).filter(|f| files::allowed(f.0)) {
            all.insert(path.clone(), text.clone().into_bytes().into());
        }
        Ok(Layer { code: code.into(), files: all })
    }
    fn manifest(&self, code: &str, edits: &Edits) -> Result<Manifest, ThemeError> {
        let own = edits.get(code).and_then(|e| e.1.get("theme.toml")).map(|t| t.clone().into_bytes());
        let text = match own {
            Some(t) => t,
            None if code == STANDARD => files::standard().remove("theme.toml").unwrap_or_default().into_owned(),
            None => files::manifest(&self.folder(code)?)?,
        };
        Manifest::parse(code, &text)
    }
    /// From the standard one to this one.
    pub fn chain(&self, code: &str, edits: &Edits) -> Result<Vec<String>, ThemeError> {
        let mut all = vec![code.to_string()];
        while let Some(last) = all.last().filter(|c| *c != STANDARD) {
            let parent = self.manifest(last, edits)?.parent.unwrap_or_else(|| STANDARD.into());
            if all.contains(&parent) || all.len() >= LONGEST_CHAIN {
                return Err(ThemeError::Manifest(format!("{code}: its parents go in a circle, or there are more than {LONGEST_CHAIN}")));
            }
            all.push(parent);
        }
        all.reverse();
        Ok(all)
    }
    fn print(&self, state: &mut State, code: &str) -> Print {
        if let Some((_, print)) = state.looked.get(code).filter(|l| l.0.elapsed() < REST) {
            return *print;
        }
        let print = if code != STANDARD {
            self.folder(code).ok().and_then(|f| files::fingerprint(&f).ok()).unwrap_or_default()
        } else if cfg!(debug_assertions) {
            let mut hash = Sha256::new();
            files::standard().iter().for_each(|(path, data)| hash.update([path.as_bytes(), data].concat()));
            hash.finalize().into()
        } else {
            Print::default()
        };
        state.looked.insert(code.into(), (Instant::now(), print));
        print
    }
}
/// Codes of all themes that lie in this folder.
pub fn folders(root: &Path) -> Vec<String> {
    let all = std::fs::read_dir(root).into_iter().flatten().flatten().filter_map(|entry| {
        let code = entry.file_name().to_str()?.to_string();
        (good_code(&code) && code != STANDARD && entry.path().join("theme.toml").is_file()).then_some(code)
    });
    let mut all: Vec<String> = all.collect();
    all.sort_unstable();
    all
}
pub fn good_code(code: &str) -> bool {
    (1..=40).contains(&code.len())
        && code.starts_with(|c: char| c.is_ascii_lowercase())
        && code.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OfStore;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("themes-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
        fn put(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// As if a second has passed.
    fn later(t: &Themes) {
        t.state().looked.clear();
    }
    fn shown(t: &Themes, code: &str, edits: &Edits) -> (String, Option<String>) {
        let (theme, problem) = t.get(code, edits, false);
        (theme.render("tiny", &serde_json::json!({ "locale": "uk" }), &OfStore::default()).unwrap_or_default(), problem)
    }

    #[test]
    fn a_changed_file_is_seen_and_a_broken_one_is_not_shown() {
        let f = Folder::new("change");
        f.put("mine/theme.toml", "name = \"Mine\"\nversion = \"1\"");
        f.put("mine/pages/tiny.html", "one");
        f.put("mine/assets/a.css", "a{}");
        let t = Themes::new(Some(f.0.clone())).unwrap();
        let none = Edits::default();
        assert_eq!(shown(&t, "mine", &none), ("one".into(), None));
        let old = t.get("mine", &none, false).0.0.public["a.css"].strip_prefix("/theme/").unwrap().to_string();
        f.put("mine/pages/tiny.html", "second");
        f.put("mine/assets/a.css", "b{}");
        later(&t);
        assert_eq!(shown(&t, "mine", &none).0, "second");
        assert!(t.asset(&old).unwrap().1, "pages that are open now still need it");
        assert!(!t.asset("a-ffffffffffff.css").unwrap().1);

        f.put("mine/pages/tiny.html", "{% if %}");
        later(&t);
        let (html, problem) = shown(&t, "mine", &none);
        assert_eq!(html, "second", "the last one that worked");
        assert!(problem.unwrap().contains("pages/tiny.html:1"));
        let said = |t: &Themes| t.list(&Edits::default()).into_iter().find(|x| x.code == "mine").unwrap().problem;
        assert!(said(&t).unwrap().contains("pages/tiny.html:1"), "the list knows it too");
        f.put("mine/pages/tiny.html", "fourth!");
        later(&t);
        assert_eq!(shown(&t, "mine", &none), ("fourth!".into(), None));
        assert_eq!(said(&t), None);
        f.put("mine/assets/a.css", "a {\n  color: red;\n");
        later(&t);
        assert!(shown(&t, "mine", &none).1.unwrap().contains("mine:assets/a.css:1"));
        f.put("mine/assets/a.css", "a {}");
        f.put("mine/pages/tiny.html", "{{ nema.x }}");
        later(&t);
        let (theme, problem) = t.get("mine", &none, false);
        assert_eq!(problem, None, "nobody knows it until the page is opened");
        t.failed("mine", "tiny", &theme.render("tiny", &serde_json::json!({ "locale": "uk" }), &OfStore::default()).unwrap_err());
        assert!(said(&t).unwrap().contains("tiny.html:1"));
    }

    #[test]
    fn a_theme_that_is_not_there_gives_way_to_the_standard_one() {
        let f = Folder::new("gone");
        let t = Themes::new(Some(f.0.clone())).unwrap();
        for code in ["gone", "../x", "", "/etc"] {
            let (theme, problem) = t.get(code, &Edits::default(), false);
            assert!(problem.is_some() && theme.0.public.contains_key("shop.css"), "{code}");
        }
        for (code, parent) in [("a", "b"), ("b", "a"), ("me", "me")] {
            f.put(&format!("{code}/theme.toml"), &format!("name = \"x\"\nversion = \"1\"\nparent = \"{parent}\""));
        }
        later(&t);
        for code in ["a", "me"] {
            assert!(t.get(code, &Edits::default(), false).1.unwrap().contains("circle"));
        }
        let all = t.list(&Edits::default());
        assert_eq!(
            all.iter().map(|x| (x.code.as_str(), x.problem.is_none())).collect::<Vec<_>>(),
            [("default", true), ("a", false), ("b", false), ("me", false)]
        );
        assert_eq!(Themes::new(None).unwrap().list(&Edits::default()).len(), 1);
    }

    #[test]
    fn edits_cover_files_and_a_draft_is_apart() {
        let f = Folder::new("edits");
        f.put("base/theme.toml", "name = \"Base\"\nversion = \"1\"");
        f.put("base/pages/tiny.html", "base");
        f.put("mine/theme.toml", "name = \"Mine\"\nversion = \"1\"\nparent = \"base\"");
        let t = Themes::new(Some(f.0.clone())).unwrap();
        let edits = |version: i64, code: &str, text: &str| {
            let files = BTreeMap::from([("pages/tiny.html".to_string(), text.to_string()), ("../evil.html".into(), "x".into())]);
            Edits::from([(code.to_string(), (version, files))])
        };
        assert_eq!(shown(&t, "mine", &Edits::default()).0, "base");
        assert_eq!(shown(&t, "mine", &edits(1, "base", "parent")).0, "parent", "a change of the parent is seen in the child");
        assert_eq!(shown(&t, "mine", &edits(2, "mine", "own")).0, "own");
        let (draft, _) = t.get("mine", &edits(3, "mine", "draft"), true);
        assert_eq!(draft.render("tiny", &serde_json::json!({ "locale": "uk" }), &OfStore::default()).unwrap(), "draft");
        assert_eq!(shown(&t, "mine", &edits(2, "mine", "own")).0, "own");
    }
}
