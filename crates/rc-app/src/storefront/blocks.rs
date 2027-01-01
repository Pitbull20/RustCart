//! Blocks that the owner has put on a page. Products of all blocks are read together, and so is everything else that
//! they mention, so ten blocks cost as much as one. What has nothing to show is not there: an empty heading only confuses.

use super::card::{Card, Picture, cards};
use super::filter::Chosen;
use super::links::{Mentioned, Things, way};
use super::stock::Goods;
use super::{Said, Tile, Tree, Visit};
use crate::content::layout::{Block, BlockContent, ModuleContent, PageKind, ProductSource, Slide, Slots, standard};
use crate::error::Result;
use crate::exec::App;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// By places of the theme.
pub type Blocks = BTreeMap<String, Vec<BlockView>>;

#[derive(Clone, Debug, Serialize)]
pub struct BlockView {
    pub id: Uuid,
    #[serde(flatten)]
    pub content: BlockShown,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockShown {
    Text {
        html: String,
        lang: Option<String>,
    },
    Slides {
        slides: Vec<SlideShown>,
    },
    Products {
        title: Said,
        source: &'static str,
        products: Vec<Card>,
    },
    Categories {
        title: Said,
        tiles: Vec<Tile>,
    },
    /// Whoever can talk to modules fills it in.
    Module {
        module: String,
        block: String,
        html: String,
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct SlideShown {
    pub picture: Picture,
    pub narrow: Option<Picture>,
    /// Empty if the title says everything.
    pub alt: Said,
    pub title: Said,
    pub text: Said,
    pub url: Option<String>,
}

/// What stands on one page, in this language and at this time.
#[derive(Clone, Debug, Default)]
pub(super) struct Arranged {
    kind: Option<PageKind>,
    blocks: Vec<(String, Block)>,
}
impl Arranged {
    pub fn mentioned(&self, out: &mut Mentioned) {
        for (_, b) in &self.blocks {
            match &b.content {
                BlockContent::Categories { ids, .. } => out.pages.extend(ids),
                BlockContent::Products { source: ProductSource::Category { id }, .. } => out.sources.push(*id),
                BlockContent::Slides { slides } => {
                    out.pages.extend(slides.iter().filter_map(|s| s.link.as_ref()?.id()));
                    out.pictures.extend(slides.iter().flat_map(|s| std::iter::once(s.media_id).chain(s.narrow_media_id)));
                }
                _ => {}
            }
        }
    }
}
impl Visit {
    /// Goes before the page itself is read, so that everything that blocks mention is read together with the menu.
    /// `draft` is shown instead of what everybody sees.
    pub fn arrange(&mut self, kind: PageKind, entity: Option<Uuid>, draft: Option<&Slots>) {
        let standard = standard(kind);
        let all = draft.or_else(|| self.front.look.layout(kind, entity)).unwrap_or(&standard);
        let shown = |b: &&Block| {
            (b.locales.is_empty() || b.locales.contains(&self.locale))
                && b.from.is_none_or(|t| t <= self.now)
                && b.until.is_none_or(|t| t > self.now)
        };
        let blocks = all.iter().flat_map(|(slot, all)| all.iter().filter(shown).map(|b| (slot.clone(), b.clone()))).collect();
        self.arranged = Arranged { kind: Some(kind), blocks };
    }
}

impl Visit {
    /// Those that modules have to be asked about.
    pub fn module_blocks(&self) -> impl Iterator<Item = (Uuid, &ModuleContent)> {
        self.arranged.blocks.iter().filter_map(|(_, b)| if let BlockContent::Module(m) = &b.content { Some((b.id, m)) } else { None })
    }
}

/// `tree` is of the same page.
pub async fn blocks(app: &App, v: &Visit, tree: &Tree) -> Result<Blocks> {
    let all = &v.arranged.blocks;
    let mut chosen: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut found: HashMap<Uuid, Card> = HashMap::new();
    if all.iter().any(|(_, b)| matches!(b.content, BlockContent::Products { .. })) {
        let mut db = app.db.acquire().await?;
        // Pages with a list of products have already asked what is new, a moment ago.
        if !matches!(v.arranged.kind, Some(PageKind::Category | PageKind::Search)) {
            app.stock.catch_up(&mut db).await?;
        }
        chosen = app.stock.look(|goods| {
            let one = |b: &Block| match &b.content {
                BlockContent::Products { source, limit, .. } => Some((b.id, choose(goods, v, source, *limit, &tree.things))),
                _ => None,
            };
            all.iter().filter_map(|(_, b)| one(b)).collect()
        });
        let mut ids: Vec<Uuid> = chosen.values().flatten().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            found = cards(&mut db, v, &ids, &Chosen::default()).await?.into_iter().map(|c| (c.id, c)).collect();
        }
    }
    let ready = Ready { chosen, cards: found, tree };
    let mut out = Blocks::new();
    for (slot, b) in all {
        if let Some(content) = ready.show(v, b) {
            out.entry(slot.clone()).or_default().push(BlockView { id: b.id, content });
        }
    }
    Ok(out)
}
fn choose(goods: &Goods, v: &Visit, source: &ProductSource, limit: usize, things: &Things) -> Vec<Uuid> {
    match source {
        ProductSource::Newest => goods.newest(v.front.id, v.now, limit, |_| true),
        ProductSource::Discounted => goods.newest(v.front.id, v.now, limit, |i| i.prices.iter().any(|p| p.list == v.list && p.was_higher)),
        ProductSource::Category { id } => goods.first_of(things.get(id).map_or(&[], |t| &t.inside), v.front.id, v.now, limit),
        ProductSource::Chosen { ids } => goods.on_sale(ids, v.front.id, v.now, limit),
    }
}

/// Everything that has been read for the blocks of one page.
struct Ready<'a> {
    chosen: HashMap<Uuid, Vec<Uuid>>,
    cards: HashMap<Uuid, Card>,
    tree: &'a Tree,
}
impl Ready<'_> {
    fn show(&self, v: &Visit, b: &Block) -> Option<BlockShown> {
        match &b.content {
            BlockContent::Text { html } => {
                let said = v.pick(html);
                Some(BlockShown::Text { html: said.text, lang: said.lang })
            }
            BlockContent::Slides { slides } => {
                let slides: Vec<SlideShown> = slides.iter().filter_map(|s| self.slide(v, s)).collect();
                (!slides.is_empty()).then_some(BlockShown::Slides { slides })
            }
            BlockContent::Products { title, source, .. } => {
                let products: Vec<Card> = self.chosen.get(&b.id)?.iter().filter_map(|id| self.cards.get(id).cloned()).collect();
                let source = match source {
                    ProductSource::Newest => "newest",
                    ProductSource::Discounted => "discounted",
                    ProductSource::Category { .. } => "category",
                    ProductSource::Chosen { .. } => "chosen",
                };
                (!products.is_empty()).then(|| BlockShown::Products { title: v.own(title), source, products })
            }
            BlockContent::Categories { title, ids } => {
                let tile = |id: &Uuid| {
                    let t = self.tree.things.get(id)?;
                    Some(Tile { name: t.name.clone(), lang: t.lang.clone(), url: t.url.clone(), picture: t.picture.clone() })
                };
                let tiles: Vec<Tile> = if ids.is_empty() {
                    self.tree.menu.iter().map(|m| m.tile.clone()).collect()
                } else {
                    ids.iter().filter_map(tile).collect()
                };
                (!tiles.is_empty()).then(|| BlockShown::Categories { title: v.own(title), tiles })
            }
            BlockContent::Module(m) => Some(BlockShown::Module { module: m.module.clone(), block: m.block.clone(), html: String::new() }),
        }
    }
    fn slide(&self, v: &Visit, s: &Slide) -> Option<SlideShown> {
        Some(SlideShown {
            picture: self.tree.things.picture(&s.media_id)?.clone(),
            narrow: s.narrow_media_id.and_then(|id| self.tree.things.picture(&id).cloned()),
            alt: v.pick(&s.alt),
            title: v.pick(&s.title),
            text: v.pick(&s.text),
            // What it led to may be gone; the picture itself is still worth showing.
            url: s.link.as_ref().and_then(|t| way(v, &self.tree.things, t)).map(|w| w.url),
        })
    }
}
