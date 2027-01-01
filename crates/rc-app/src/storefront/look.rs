//! How a store looks: menus, blocks and own words, in memory. They go with every page and change once a week, so
//! only their number is asked for, together with the store itself.

use crate::content::layout::{PageKind, Slots};
use crate::content::menu::MenuLine;
use crate::content::stored;
use crate::error::Result;
use serde_json::{Map, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct StoreLook {
    /// By places of the theme.
    pub(super) menus: HashMap<String, Vec<MenuLine>>,
    layouts: HashMap<(PageKind, Option<Uuid>), Slots>,
    /// By language and key.
    words: HashMap<String, Arc<HashMap<String, String>>>,
    /// By theme: what the owner has set in its form.
    tuned: HashMap<String, Map<String, Value>>,
}
impl StoreLook {
    /// What stands on this page: its own blocks, or those of all such pages.
    pub(super) fn layout(&self, kind: PageKind, entity: Option<Uuid>) -> Option<&Slots> {
        entity.and_then(|e| self.layouts.get(&(kind, Some(e)))).or_else(|| self.layouts.get(&(kind, None)))
    }
    pub fn words(&self, locale: &str) -> Option<Arc<HashMap<String, String>>> {
        self.words.get(locale).cloned()
    }

    /// Only what differs from the defaults of the theme.
    pub fn tuned(&self, theme: &str) -> Option<&Map<String, Value>> {
        self.tuned.get(theme)
    }

    async fn load(db: &PgPool, store: Uuid) -> Result<Self> {
        let menus = sqlx::query!("select slot, items from menu where store_id = $1", store);
        let layouts = sqlx::query!(
            "select l.page_kind, l.entity_id, r.blocks from page_layout l join page_layout_revision r on r.layout_id = l.id and r.number = l.live
             where l.store_id = $1",
            store
        );
        let words = sqlx::query!("select locale as \"locale: String\", key, value from text_override where store_id = $1", store);
        let tuned = sqlx::query!("select theme, values from theme_setting where store_id = $1", store);
        let (menus, layouts, words, tuned) =
            tokio::try_join!(menus.fetch_all(db), layouts.fetch_all(db), words.fetch_all(db), tuned.fetch_all(db))?;
        let mut look = StoreLook::default();
        let mut unread = 0;
        for m in menus {
            let (lines, lost) = stored::lines(m.items);
            unread += lost;
            look.menus.insert(m.slot, lines);
        }
        for l in layouts {
            let Ok(kind) = serde_json::from_value(l.page_kind.into()) else { continue };
            let (slots, lost) = stored::slots(l.blocks);
            unread += lost;
            look.layouts.insert((kind, l.entity_id), slots);
        }
        if unread > 0 {
            tracing::warn!(%store, unread, "a newer version has made menus or blocks that this one does not know, so they are not shown");
        }
        let mut by_locale: HashMap<String, HashMap<String, String>> = HashMap::new();
        for w in words {
            by_locale.entry(w.locale).or_default().insert(w.key, w.value);
        }
        look.words = by_locale.into_iter().map(|(l, w)| (l, Arc::new(w))).collect();
        let object = |v| if let Value::Object(v) = v { v } else { Map::new() };
        look.tuned = tuned.into_iter().map(|t| (t.theme, object(t.values))).collect();
        Ok(look)
    }
}

/// Of all stores that somebody has visited since the start.
#[derive(Default)]
pub struct Looks(Mutex<HashMap<Uuid, (i64, Arc<StoreLook>)>>);
impl Looks {
    /// `version` has been read before, so what is loaded here is of that version or newer. In the second case the
    /// next visitor brings a bigger number, and it is loaded once more.
    pub(super) async fn get(&self, db: &PgPool, store: Uuid, version: i64) -> Result<Arc<StoreLook>> {
        if let Some((_, look)) = self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&store).filter(|l| l.0 == version) {
            return Ok(look.clone());
        }
        let look = Arc::new(StoreLook::load(db, store).await?);
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Somebody who has read the store later may have been faster.
        if all.get(&store).is_none_or(|l| l.0 <= version) {
            all.insert(store, (version, look.clone()));
        }
        Ok(look)
    }
}
