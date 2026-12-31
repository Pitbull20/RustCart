//! What has been found by words.

use super::card::{Card, cards};
use super::filter::Chosen;
use super::listing::Listed;
use super::shelf::{Look, Shelf, SortBy, Source, fill, listed};
use super::{Tree, Visit};
use crate::error::{AppError, Result};
use crate::exec::App;
use crate::search::{Seen, Understood};
use serde::Serialize;
use sqlx::{PgConnection, Postgres, Transaction};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::SemaphorePermit;
use uuid::Uuid;

/// The best ones are put in order here, where there is more to compare. The rest go as the database has put them.
const RANKED: usize = 240;

#[derive(Debug, Serialize)]
pub struct ResultsPage {
    /// As it was typed.
    pub text: String,
    /// Nothing has all the words, so these have some of them.
    pub loose: bool,
    #[serde(flatten)]
    pub shelf: Shelf,
    /// The address of the search itself.
    pub url: String,
    #[serde(skip)]
    pub tree: Tree,
}
pub const PATH: &str = "search";

/// `None` if there is no such page.
pub async fn results(app: &App, v: &Visit, text: &str, look: &Look) -> Result<Option<ResultsPage>> {
    let (_turn, mut db) = enter(app).await?;
    let chosen = Chosen::read(&mut db, &look.wanted).await?;
    let (found, loose) = find(app, &mut db, v, text, &chosen, look.sort).await?;
    let Some(shelf) = fill(&mut db, v, &chosen, &found, look).await? else { return Ok(None) };
    let tree = Tree::load(&mut db, v, &[]).await?;
    Ok(Some(ResultsPage { text: text.into(), loose, shelf, url: v.link(PATH), tree }))
}

#[derive(Debug, Serialize)]
pub struct Suggested {
    pub text: String,
    pub products: Vec<Card>,
    pub total: i64,
    /// Where all of them are.
    pub url: String,
}
/// The best few, while the visitor is still typing.
pub async fn suggest(app: &App, v: &Visit, text: &str) -> Result<Suggested> {
    const FEW: usize = 6;
    let (_turn, mut db) = enter(app).await?;
    let (found, _) = find(app, &mut db, v, text, &Chosen::default(), SortBy::Own).await?;
    let products = cards(&mut db, v, &found.ids[..found.ids.len().min(FEW)], &Chosen::default()).await?;
    Ok(Suggested { text: text.into(), products, total: found.ids.len() as i64, url: v.link(PATH) })
}

/// A search is the most expensive thing that a stranger can ask for, as often as they like. So only a few go at once,
/// the others wait for their turn, and nobody thinks for long. Everything else in the shop goes on meanwhile.
async fn enter(app: &App) -> Result<(SemaphorePermit<'_>, Transaction<'static, Postgres>)> {
    const PATIENCE: Duration = Duration::from_secs(5);
    let busy = || AppError::Unavailable("too many people are searching".into());
    let turn = tokio::time::timeout(PATIENCE, app.searches.acquire()).await.map_err(|_| busy())?.map_err(AppError::internal)?;
    Ok((turn, app.db.begin_with("begin read only; set local statement_timeout = '3s'").await?))
}

/// In which languages to look. People type in the one that they think in, so the main one goes too. Products that are
/// described in neither are shown in their own.
struct Languages {
    ours: Vec<String>,
    foreign: Vec<Uuid>,
    /// Ours, then those of foreign products.
    all: Vec<String>,
}
impl Languages {
    fn new(app: &App, v: &Visit) -> Self {
        let mut ours = vec![v.locale.clone(), v.default_locale().to_string()];
        ours.dedup();
        let (foreign, theirs) = app.stock.look(|goods| goods.foreign(&ours));
        Languages { all: ours.iter().cloned().chain(theirs).collect(), ours, foreign }
    }
}

/// The best first, and whether some of the words had to be given up.
async fn find(app: &App, db: &mut PgConnection, v: &Visit, text: &str, chosen: &Chosen, sort: SortBy) -> Result<(Listed, bool)> {
    app.stock.catch_up(&mut *db).await?;
    let languages = Languages::new(app, v);
    let mut query = Understood::read(&mut *db, text, &languages.all).await?;
    // Filters do not change what has been found, so they do not make the search looser either.
    let mut found = Listed::default();
    let mut loose = false;
    if let Some(condition) = query.condition(false) {
        found = listed(app, v, &having(&mut *db, &languages, &condition).await?, chosen, sort);
        if found.whole == 0
            && let Some(other) = query.clone().without_dead(&mut *db, &languages.all).await?
        {
            query = other;
            if let Some(condition) = query.condition(false) {
                found = listed(app, v, &having(&mut *db, &languages, &condition).await?, chosen, sort);
            }
        }
    }
    if found.whole == 0
        && let Some(condition) = query.condition(true)
    {
        loose = true;
        found = listed(app, v, &having(&mut *db, &languages, &condition).await?, chosen, sort);
    }
    if sort == SortBy::Own && !found.ids.is_empty() {
        let rest = found.ids.split_off(found.ids.len().min(RANKED));
        found.ids = best(db, &languages, &query, found.ids).await?;
        found.ids.extend(rest);
    }
    let some = found.whole > 0;
    Ok((found, some && (loose || query.lost)))
}
/// Products with these words, wherever they are sold.
async fn having(db: &mut PgConnection, l: &Languages, condition: &str) -> Result<Source> {
    let rows = sqlx::query!(
        "select product_id as \"id!\", max(ts_rank('{0.05, 0.3, 0.6, 1.0}', words, $1::text::tsquery, 1)) as \"rank!\" from (
            select product_id, words from product_words where words @@ $1::text::tsquery and locale::text = any($2)
            union all select product_id, words from product_words where product_id = any($3) and words @@ $1::text::tsquery) x
         group by 1",
        condition,
        &l.ours,
        &l.foreign
    )
    .fetch_all(db)
    .await?;
    Ok(Source::Found(rows.into_iter().map(|r| (r.id, r.rank)).collect()))
}
/// The same products, with what the person has most likely meant in front.
async fn best(db: &mut PgConnection, l: &Languages, query: &Understood, mut ids: Vec<Uuid>) -> Result<Vec<Uuid>> {
    let rows = sqlx::query!(
        "select w.product_id, t.name, t.locale as \"locale: String\",
                array(select ts_rank('{0.05, 0.3, 0.6, 1.0}', w.words, q::tsquery) from unnest($3::text[]) with ordinality e(q, n) order by n) as \"weights!\"
         from product_words w join product_translation t on t.product_id = w.product_id and t.locale = w.locale
         where w.product_id = any($1) and w.locale::text = any($2)",
        &ids,
        &l.all,
        &query.each()
    )
    .fetch_all(db)
    .await?;
    let mut scores: HashMap<Uuid, f32> = HashMap::new();
    for r in &rows {
        let score = query.score(&Seen { name: &r.name, locale: &r.locale, weights: &r.weights });
        let best = scores.entry(r.product_id).or_default();
        *best = best.max(score);
    }
    let of = |id: &Uuid| scores.get(id).copied().unwrap_or_default();
    ids.sort_by(|a, b| of(b).total_cmp(&of(a)));
    Ok(ids)
}
