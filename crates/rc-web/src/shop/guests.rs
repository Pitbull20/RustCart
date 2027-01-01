//! Blocks of modules on a page. Modules are asked at the very beginning, while the page itself is being read from the
//! database, so they cost it nothing as long as they are quick.

use super::dress::Dress;
use crate::Web;
use rc_app::content::clean_block;
use rc_app::content::layout::PageKind;
use rc_app::storefront::{BlockShown, Blocks, Visit};
use rc_modules::{Ask, Modules, Package, Said, Shown};
use rc_theme::{Guest, OwnWords, Theme};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use uuid::Uuid;

/// For showing one of them. It takes a hundred times less, unless a module does it on purpose.
const PATIENCE: Duration = Duration::from_millis(500);

/// What modules have been asked. If the page turns out to be another one, nobody waits for the answers.
#[derive(Default)]
pub struct Guests(JoinSet<(Uuid, String, Option<Arc<Said>>)>);

/// `preview`: blocks are not published yet, so nothing of them is kept.
pub fn ask(web: &Web, v: &Visit, kind: PageKind, entity: Option<Uuid>, preview: bool) -> Guests {
    let mut asked = JoinSet::new();
    for (id, b) in v.module_blocks() {
        let question = Ask {
            module: b.module.clone(),
            block: b.block.clone(),
            store: v.front.id.to_string(),
            locale: v.locale.clone(),
            currency: v.currency.code().into(),
            settings: b.settings.clone(),
            page: json!({ "kind": kind, "entity_id": entity }),
            preview,
        };
        let (modules, module) = (web.modules.clone(), b.module.clone());
        asked.spawn(async move { (id, module, modules.block(question).await) });
    }
    Guests(asked)
}

/// Templates of one module, and the turns to show them. However slow they are, they take no more than this of the
/// processors: a page stops waiting, but the work itself cannot be stopped half-way.
pub struct Stage {
    pub guest: Guest,
    turns: Arc<Semaphore>,
}
impl Stage {
    pub(super) fn new(shown: &Shown) -> Result<Self, String> {
        Ok(Stage { guest: build(shown)?, turns: Arc::new(Semaphore::new(2)) })
    }
}

/// What a template of a module gets.
#[derive(Serialize)]
struct Model<'a> {
    locale: &'a str,
    direction: &'static str,
    ambiguous_currencies: bool,
    data: Value,
}
/// One block that is being shown.
struct Scene {
    modules: Modules,
    module: String,
    said: Arc<Said>,
    stage: Arc<Stage>,
    theme: Theme,
    words: Option<Arc<OwnWords>>,
    locale: String,
    ambiguous_currencies: bool,
}
impl Guests {
    /// Puts what modules have said into their places, and takes away the places of those that have said nothing.
    pub async fn show(mut self, web: &Web, v: &Visit, dress: &Dress, blocks: &mut Blocks) {
        let ambiguous_currencies = rc_theme::same_sign(v.front.currencies.iter().map(|c| c.code.as_str()));
        let mut all = Vec::new();
        while let Some(answer) = self.0.join_next().await {
            let Ok((id, module, Some(said))) = answer else { continue };
            let Some(stage) = web.wardrobe.stage(web, &module) else { continue };
            let scene = Scene {
                modules: web.modules.clone(),
                words: web.wardrobe.words(v, &module),
                theme: dress.theme.clone(),
                locale: v.locale.clone(),
                module,
                said,
                stage,
                ambiguous_currencies,
            };
            // Each for itself: a slow one takes away only its own place.
            all.push(async move {
                let (modules, module) = (scene.modules.clone(), scene.module.clone());
                let html = tokio::time::timeout(PATIENCE, scene.show()).await.unwrap_or_else(|_| {
                    modules.complain(&module, &format!("showing the block takes longer than {} ms", PATIENCE.as_millis()));
                    None
                });
                (id, html)
            });
        }
        let mut ready: HashMap<Uuid, Option<Arc<str>>> = futures::future::join_all(all).await.into_iter().collect();
        for shown in blocks.values_mut() {
            shown.retain_mut(|b| match &mut b.content {
                BlockShown::Module { html, .. } => {
                    *html = ready.remove(&b.id).flatten().as_deref().unwrap_or_default().to_string();
                    !html.is_empty()
                }
                _ => true,
            });
        }
        blocks.retain(|_, all| !all.is_empty());
    }
}
impl Scene {
    /// Whatever changes how the same answer looks.
    fn look(&self) -> String {
        format!("{}/{}/{}", self.theme.id(), self.words.as_ref().map_or(0, |w| w.id()), self.ambiguous_currencies)
    }
    async fn show(self) -> Option<Arc<str>> {
        let look = self.look();
        if let Some(html) = self.modules.html(&self.said, &look) {
            return Some(html);
        }
        let turn = self.stage.turns.clone().acquire_owned().await.ok()?;
        // Somebody may have done it while this one was waiting.
        if let Some(html) = self.modules.html(&self.said, &look) {
            return Some(html);
        }
        // On a thread for heavy work: a template of a stranger must not hold those who serve pages.
        let work = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            // What could not be shown once cannot be shown again, so this is remembered as well.
            let html: Arc<str> = match self.render() {
                Ok(html) => html.into(),
                Err(e) => {
                    self.modules.complain(&self.module, &format!("the block has not been shown: {e}"));
                    "".into()
                }
            };
            self.modules.keep_html(&self.said, look, html.clone());
            html
        });
        work.await.ok()
    }
    fn render(&self) -> Result<String, String> {
        let data = serde_json::from_str(&self.said.data).map_err(|e| e.to_string())?;
        let direction = rc_theme::direction(&self.locale);
        let model = Model { locale: &self.locale, direction, ambiguous_currencies: self.ambiguous_currencies, data };
        let (template, guest, words) = (&self.said.template, &self.stage.guest, self.words.as_ref());
        // The owner has chosen the theme and trusts it. A template of the module is cleaned like any other text.
        match self.theme.render_guest(&self.module, template, guest, &model, words) {
            Some(done) => done.map_err(|e| e.to_string()),
            None => clean_block(&guest.render(template, &model, words).map_err(|e| e.to_string())?),
        }
    }
}

fn build(shown: &Shown) -> Result<Guest, String> {
    Guest::build(&shown.templates, &shown.locales).map_err(|e| e.to_string())
}
/// Whether everything in the package can be shown. The rest is checked when it is being installed.
pub fn check_package(bytes: &[u8]) -> Result<(), String> {
    build(&Package::open(bytes)?.shown).map(drop)
}
