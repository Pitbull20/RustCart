//! Blocks of modules on pages of the storefront.
//!
//! A page never waits for a module longer than a blink. The call itself may take longer: its answer is kept for the
//! next visitors. What has become old is still shown while a fresh one is being made, so only the first visitor of
//! all may see a page without the block.

use crate::bindings::host::types::CallContext;
use crate::manager::Modules;
use crate::manifest::Text;
use crate::runtime::Module;
use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use rc_app::Who;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a page waits.
const BLINK: Duration = Duration::from_millis(200);
/// How long an old answer is better than none.
const STALE: Duration = Duration::from_secs(3600);
/// A module cannot ask to be remembered for longer.
const LONGEST: Duration = Duration::from_secs(24 * 3600);
/// After a failure, so that it does not slow down every page.
const REST: Duration = Duration::from_secs(5);
/// What a template gets.
const MOST_DATA: usize = 64 << 10;
/// Of everything that is kept.
const MOST_KEPT: usize = 32 << 20;
/// Kept answers take memory even if there is nothing in them.
const OVERHEAD: usize = 512;
const MOST_TAGS: usize = 50;
const LONGEST_TAG: usize = 200;
const LONGEST_NAME: usize = 200;

/// What a package has for the storefront.
#[derive(Default)]
pub struct Shown {
    /// By the name of the file.
    pub templates: BTreeMap<String, String>,
    /// Fluent sources by languages.
    pub locales: BTreeMap<String, String>,
    /// JSON Schemas of settings by codes of blocks.
    pub schemas: BTreeMap<String, Value>,
}

/// A block that the owner may put on a page.
#[derive(Clone, Debug, Serialize, utoipa::ToSchema)]
pub struct ModuleBlock {
    pub module: String,
    #[schema(value_type = BTreeMap<String, String>)]
    pub module_name: Text,
    pub block: String,
    #[schema(value_type = BTreeMap<String, String>)]
    pub title: Text,
    #[schema(value_type = BTreeMap<String, String>)]
    pub about: Text,
    /// JSON Schema of its settings. `null` if it has none.
    #[schema(value_type = Option<Object>)]
    pub settings_schema: Option<Value>,
}

/// What is asked of a module. The same question has the same answer, whoever is looking.
#[derive(Clone, Debug)]
pub struct Ask {
    pub module: String,
    pub block: String,
    pub store: String,
    pub locale: String,
    pub currency: String,
    pub settings: Map<String, Value>,
    /// `PageV1`: `kind` and `entity_id`.
    pub page: Value,
    /// The owner is looking at a draft: nothing is kept.
    pub preview: bool,
}
#[derive(Debug)]
pub struct Said {
    pub template: String,
    /// JSON as it was written: read into memory, it may take a hundred times more.
    pub data: String,
    /// `None` for a draft, of which nothing is kept.
    key: Option<Key>,
}
type Answer = Option<Arc<Said>>;
type Key = [u8; 32];

#[derive(Default)]
pub(crate) struct Kept(Mutex<Inner>);
#[derive(Default)]
struct Inner {
    answers: HashMap<Key, One>,
    size: usize,
    /// Being asked right now: others wait for the same answer.
    asked: HashMap<Key, Shared<BoxFuture<'static, Answer>>>,
    /// When a tag of a module was last dropped: an answer that was being made at that time is old already.
    dropped: HashMap<(String, String), Instant>,
}
struct One {
    answer: Answer,
    module: String,
    tags: Vec<String>,
    fresh_until: Instant,
    /// Failures after that do not make it younger.
    good_until: Instant,
    /// The answer as it was last shown, and in which look.
    html: Option<(String, Arc<str>)>,
    size: usize,
}
impl One {
    fn new(answer: Answer, module: String, tags: Vec<String>, life: Duration) -> Self {
        let text = answer.as_ref().map_or(0, |a| a.data.len() + a.template.len());
        let size = OVERHEAD + text + tags.iter().map(|t| t.len() + size_of::<String>()).sum::<usize>();
        let fresh_until = Instant::now() + life;
        One { answer, module, tags, fresh_until, good_until: fresh_until + STALE, html: None, size }
    }
}
impl Kept {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// The answer and whether it is still fresh.
    fn get(&self, key: &Key) -> Option<(Answer, bool)> {
        let kept = self.lock();
        let one = kept.answers.get(key)?;
        let now = Instant::now();
        (now < one.good_until).then(|| (one.answer.clone(), now < one.fresh_until))
    }
    fn put(&self, key: Key, one: One, began: Instant) {
        let mut kept = self.lock();
        let late = |t: &str| kept.dropped.get(&(one.module.clone(), t.to_string())).is_some_and(|at| *at >= began);
        if late("") || one.tags.iter().any(|t| late(t)) {
            return;
        }
        // Nothing is better than the last thing that the module has said.
        if one.answer.is_none()
            && let Some(old) = kept.answers.get_mut(&key).filter(|o| o.answer.is_some() && Instant::now() < o.good_until)
        {
            old.fresh_until = old.fresh_until.max(one.fresh_until.min(Instant::now() + REST));
            return;
        }
        kept.size += one.size;
        if let Some(old) = kept.answers.insert(key, one) {
            kept.size -= old.size;
        }
        kept.shrink();
    }
    fn forget(&self, key: &Key) {
        let mut kept = self.lock();
        let size = kept.answers.remove(key).map_or(0, |o| o.size);
        kept.size -= size;
    }
    fn html(&self, said: &Arc<Said>, look: &str) -> Option<Arc<str>> {
        let kept = self.lock();
        let one = kept.answers.get(&said.key?)?;
        let same = one.answer.as_ref().is_some_and(|a| Arc::ptr_eq(a, said));
        one.html.as_ref().filter(|(l, _)| same && l == look).map(|(_, html)| html.clone())
    }
    fn put_html(&self, said: &Arc<Said>, look: String, html: Arc<str>) {
        let mut kept = self.lock();
        let Some(one) = said.key.and_then(|k| kept.answers.get_mut(&k)) else { return };
        if !one.answer.as_ref().is_some_and(|a| Arc::ptr_eq(a, said)) {
            return;
        }
        let (more, less) = (html.len(), one.html.as_ref().map_or(0, |(_, old)| old.len()));
        one.html = Some((look, html));
        one.size = one.size + more - less;
        kept.size = kept.size + more - less;
        kept.shrink();
    }
    /// An empty tag is everything of the module.
    pub fn drop_tag(&self, module: &str, tag: &str) {
        let mut kept = self.lock();
        let now = Instant::now();
        kept.dropped.retain(|_, at| now.duration_since(*at) < Duration::from_secs(60));
        kept.dropped.insert((module.into(), tag.into()), now);
        kept.keep(|o| o.module != module || !(tag.is_empty() || o.tags.iter().any(|t| t == tag)));
    }
    /// The module has been changed, or its settings have.
    pub fn drop_module(&self, module: &str) {
        self.lock().keep(|o| o.module != module);
    }
}
impl Inner {
    fn keep(&mut self, f: impl Fn(&One) -> bool) {
        self.answers.retain(|_, o| f(o));
        self.size = self.answers.values().map(|o| o.size).sum();
    }
    fn shrink(&mut self) {
        if self.size <= MOST_KEPT {
            return;
        }
        let now = Instant::now();
        self.keep(|o| now < o.fresh_until);
        // Whatever comes first: keys are hashes, so nobody chooses.
        while self.size > MOST_KEPT / 2 {
            let Some(key) = self.answers.keys().next().copied() else { break };
            self.size -= self.answers.remove(&key).map_or(0, |o| o.size);
        }
    }
}

pub(crate) fn good_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= LONGEST_TAG && !tag.contains('\0')
}
/// Takes the question away however its answer ends. What has panicked would otherwise be waited for until the restart.
struct Asked(Modules, Key);
impl Drop for Asked {
    fn drop(&mut self) {
        self.0.kept().lock().asked.remove(&self.1);
    }
}

/// Tells every process that this is not true any more. Nothing of a module lives longer than a day, and neither does
/// the news.
pub(crate) async fn drop_tag(db: &PgPool, module: &str, tag: &str) -> sqlx::Result<()> {
    sqlx::query!("delete from module_tag where dropped_at < now() - interval '2 days'").execute(db).await?;
    sqlx::query!(
        "insert into module_tag (module_id, tag, dropped_at) values ($1, $2, clock_timestamp())
         on conflict (module_id, tag) do update set dropped_at = excluded.dropped_at",
        module,
        tag
    )
    .execute(db)
    .await?;
    Ok(())
}

impl Modules {
    /// Everything that running modules offer, for the editor of pages.
    pub fn blocks(&self) -> Vec<ModuleBlock> {
        let mut all: Vec<ModuleBlock> = self
            .running()
            .iter()
            .flat_map(|m| {
                let manifest = &m.env.manifest;
                manifest.block.iter().map(|b| ModuleBlock {
                    module: manifest.id.clone(),
                    module_name: manifest.name.clone(),
                    block: b.code.clone(),
                    title: b.title.clone(),
                    about: b.about.clone(),
                    settings_schema: m.env.shown.schemas.get(&b.code).cloned(),
                })
            })
            .collect();
        all.sort_by(|a, b| (&a.module, &a.block).cmp(&(&b.module, &b.block)));
        all
    }
    /// The module, if it is running, with what it has for the storefront.
    pub fn shown(&self, id: &str) -> Option<Arc<Shown>> {
        Some(self.get(id)?.env.shown.clone())
    }

    /// Settings of a block against its schema. A module that is off keeps its blocks on pages as they are.
    pub fn check_block(&self, module: &str, block: &str, settings: &Map<String, Value>) -> rc_app::Result<()> {
        let Some(shown) = self.shown(module) else { return Ok(()) };
        shown.schemas.get(block).map_or(Ok(()), |schema| crate::manager::check(schema, &[], settings.clone()))
    }
    /// Into the journal of the module, which its author and the owner read.
    pub fn complain(&self, id: &str, text: &str) {
        if let Some(m) = self.get(id) {
            m.complain(text);
        }
    }

    /// How this answer was last shown in the same `look`: in the same theme, with the same words. An empty one could not
    /// be shown.
    pub fn html(&self, said: &Arc<Said>, look: &str) -> Option<Arc<str>> {
        self.kept().html(said, look)
    }
    /// For as long as the answer itself is kept.
    pub fn keep_html(&self, said: &Arc<Said>, look: String, html: Arc<str>) {
        self.kept().put_html(said, look, html);
    }

    /// `None` if there is nothing to show: the module is off, too slow or broken. A page does not fail because of it.
    pub async fn block(&self, ask: Ask) -> Answer {
        let module = self.get(&ask.module)?;
        if !module.env.manifest.block.iter().any(|b| b.code == ask.block) {
            return None;
        }
        if ask.preview {
            return tokio::time::timeout(BLINK * 10, call(&module, &ask, None)).await.ok()?.ok().map(|a| Arc::new(a.said));
        }
        let key = key(&ask, module.env.manifest.version.to_string());
        match self.kept().get(&key) {
            Some((answer, true)) => answer,
            Some((answer, false)) => {
                drop(self.ask(key, module, ask));
                answer
            }
            None => tokio::time::timeout(BLINK, self.ask(key, module, ask)).await.ok()?,
        }
    }
    /// Goes on even if nobody waits any more.
    fn ask(&self, key: Key, module: Arc<Module>, ask: Ask) -> Shared<BoxFuture<'static, Answer>> {
        let mut kept = self.kept().lock();
        if let Some(asked) = kept.asked.get(&key) {
            return asked.clone();
        }
        let me = self.clone();
        let task = tokio::spawn(async move {
            let _asked = Asked(me.clone(), key);
            let began = Instant::now();
            let id = ask.module.clone();
            let (answer, tags, life) = match call(&module, &ask, Some(key)).await {
                Ok(a) => (Some(Arc::new(a.said)), a.tags, a.life),
                Err(e) => {
                    tracing::debug!(module = id, block = ask.block, error = %e, "a block has not been shown");
                    (None, vec![], REST)
                }
            };
            if life.is_zero() {
                // It has been kept before, and now the module wants to be asked every time.
                me.kept().forget(&key);
            } else {
                me.kept().put(key, One::new(answer.clone(), id, tags, life), began);
            }
            answer
        });
        let asked = async move { task.await.ok().flatten() }.boxed().shared();
        kept.asked.insert(key, asked.clone());
        asked
    }
}
fn key(ask: &Ask, version: String) -> Key {
    let whole = json!([ask.module, version, ask.block, ask.store, ask.locale, ask.currency, ask.settings, ask.page]);
    Sha256::digest(whole.to_string()).into()
}

struct Whole {
    said: Said,
    tags: Vec<String>,
    life: Duration,
}
async fn call(module: &Module, ask: &Ask, key: Option<Key>) -> Result<Whole, String> {
    let who = Who::module(&ask.module, &uuid::Uuid::now_v7().to_string());
    let ctx = CallContext {
        store_id: ask.store.clone(),
        vendor_id: None,
        locale: ask.locale.clone(),
        currency: ask.currency.clone(),
        request_id: who.request_id.clone(),
        sandbox: ask.preview,
    };
    let settings = Value::Object(ask.settings.clone()).to_string();
    let out = module.render_block(&who, ctx, ask.block.clone(), settings, ask.page.to_string()).await.0.map_err(|e| e.to_string())?;
    if out.data.len() > MOST_DATA {
        return Err(format!("the data is larger than {} KB", MOST_DATA >> 10));
    }
    serde_json::from_str::<Value>(&out.data).map_err(|e| format!("the data is not JSON: {e}"))?;
    if out.template.len() > LONGEST_NAME {
        return Err(format!("the name of the template is longer than {LONGEST_NAME} bytes"));
    }
    // To keep it without one of its tags would be to show old things after the change.
    if out.cache_tags.len() > MOST_TAGS || !out.cache_tags.iter().all(|t| good_tag(t)) {
        return Err(format!("up to {MOST_TAGS} tags, up to {LONGEST_TAG} bytes each"));
    }
    let life = Duration::from_secs(out.cache_seconds.into()).min(LONGEST);
    Ok(Whole { said: Said { template: out.template, data: out.data, key }, tags: out.cache_tags, life })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(answer: Option<&str>, tags: &[&str], life: u64) -> One {
        let answer = answer.map(|t| Arc::new(Said { template: t.into(), data: String::new(), key: Some([1; 32]) }));
        One::new(answer, "a.b".into(), tags.iter().map(ToString::to_string).collect(), Duration::from_millis(life))
    }
    fn template(k: &Kept, key: u8) -> Option<(Option<String>, bool)> {
        k.get(&[key; 32]).map(|(a, fresh)| (a.map(|s| s.template.clone()), fresh))
    }

    #[test]
    fn old_answers_are_better_than_none() {
        let k = Kept::default();
        let now = Instant::now();
        k.put([1; 32], one(Some("x"), &[], 0), now);
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(template(&k, 1), Some((Some("x".into()), false)));
        k.put([1; 32], one(None, &[], 5000), now);
        assert_eq!(template(&k, 1), Some((Some("x".into()), true)), "a failure does not take it away, and the module gets some rest");
        k.put([2; 32], one(None, &[], 5000), now);
        assert_eq!(template(&k, 2), Some((None, true)), "nobody asks a broken module every time");
        // It has been broken for an hour.
        k.lock().answers.get_mut(&[1; 32]).unwrap().good_until = now;
        k.put([1; 32], one(None, &[], 5000), now);
        assert_eq!(template(&k, 1), Some((None, true)), "even a good answer does not live for ever");
    }

    #[test]
    fn tags_drop_what_is_kept_and_what_is_being_made() {
        let k = Kept::default();
        let began = Instant::now();
        k.put([1; 32], one(Some("x"), &["p1", "p2"], 5000), began);
        k.put([2; 32], one(Some("y"), &["p3"], 5000), began);
        k.drop_tag("other.module", "p1");
        assert!(template(&k, 1).is_some());
        k.drop_tag("a.b", "p2");
        assert!(template(&k, 1).is_none() && template(&k, 2).is_some());
        // It was asked before the change, and may know nothing of it.
        k.put([1; 32], one(Some("old"), &["p2"], 5000), began);
        assert!(template(&k, 1).is_none());
        k.put([1; 32], one(Some("new"), &["p2"], 5000), Instant::now());
        assert!(template(&k, 1).is_some());
        k.drop_module("a.b");
        assert!(template(&k, 1).is_none() && k.lock().size == 0);
    }

    #[test]
    fn what_was_shown_belongs_to_the_answer_and_the_look() {
        let k = Kept::default();
        let now = Instant::now();
        let first = one(Some("x"), &["p"], 5000);
        let said = first.answer.clone().unwrap();
        k.put_html(&said, "a".into(), "early".into());
        k.put([1; 32], first, now);
        assert!(k.html(&said, "a").is_none(), "nobody has kept it yet");
        let before = k.lock().size;
        k.put_html(&said, "a".into(), "<p>".into());
        k.put_html(&said, "a".into(), "<p>x</p>".into());
        assert_eq!((k.html(&said, "a").as_deref(), k.html(&said, "b"), k.lock().size), (Some("<p>x</p>"), None, before + 8));
        k.put([1; 32], one(Some("x"), &["p"], 5000), now);
        assert!(k.html(&said, "a").is_none(), "the same words, but another answer");
        k.put_html(&said, "a".into(), "late".into());
        assert_eq!(k.lock().size, before, "and nothing of the old one comes back");
        k.forget(&[1; 32]);
        k.forget(&[1; 32]);
        assert!(template(&k, 1).is_none() && k.lock().size == 0);
    }

    #[test]
    fn memory_has_an_end() {
        let k = Kept::default();
        for n in 0..200u32 {
            let mut big = one(Some("x"), &[], 5000);
            big.size = 1 << 20;
            k.put(Sha256::digest(n.to_le_bytes()).into(), big, Instant::now());
            assert!(k.lock().size <= MOST_KEPT);
        }
        let kept = k.lock();
        assert_eq!(kept.size, kept.answers.values().map(|o| o.size).sum::<usize>());
        assert!(kept.answers.len() >= 16);
    }
}
