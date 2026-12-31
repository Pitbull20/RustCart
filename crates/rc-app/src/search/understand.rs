//! What a person has meant: every typed word becomes words that the shop really has.

use crate::error::Result;
use rc_domain::words::{Word, by_ear, common_beginning, forgiven, is_service, mistakes, other_layout, with_one_mistake, words};
use sqlx::PgConnection;
use std::collections::{BTreeMap, HashSet};

/// Longer queries are read up to here.
const MOST_WORDS: usize = 8;
/// How many words of the shop all words of a query may mean together. The more there are, the longer the database
/// thinks, and a stranger may ask as often as they like.
const MOST_MEANINGS: usize = 40;
/// In letters.
const SHORT: usize = 7;

/// One typed word and what it may mean: words of products without endings, each with how sure we are, from 0 to 1.
#[derive(Clone, Debug)]
pub(super) struct Meaning {
    pub typed: Word,
    pub stems: BTreeMap<String, f32>,
}
impl Meaning {
    fn add(&mut self, stem: String, sure: f32) {
        let now = self.stems.entry(stem).or_default();
        *now = now.max(sure);
    }
    /// `15` alone says nothing about what it is. A long number is an SKU or a barcode.
    fn tells(&self) -> bool {
        !self.typed.is_number() || self.typed.text.len() > 3
    }
    fn condition(&self) -> String {
        // A number may be a beginning of a code: nobody types all of `4820000000017`.
        let part = if self.typed.is_number() && self.typed.text.len() > 2 { ":*" } else { "" };
        let quoted = self.stems.keys().map(|s| quote(s) + part);
        format!("({})", quoted.collect::<Vec<_>>().join(" | "))
    }
}

/// A query in words of the shop.
#[derive(Clone, Debug)]
pub(crate) struct Understood {
    pub(super) all: Vec<Meaning>,
    /// Some of the words mean nothing here: `купити чохол` is about `чохол`.
    pub lost: bool,
}
impl Understood {
    /// `locales`: the language of the visitor, then others in which products are described.
    pub async fn read(db: &mut PgConnection, text: &str, locales: &[String]) -> Result<Self> {
        let locale = locales.first().map(String::as_str).unwrap_or_default();
        let found = Self::of(&mut *db, words(text, locale), locales, locale).await?;
        // Nothing at all: maybe the keyboard was in another language.
        match other_layout(text) {
            Some(t) if found.all.is_empty() => Self::of(db, words(&t, locale), locales, locale).await,
            _ => Ok(found),
        }
    }
    async fn of(db: &mut PgConnection, mut typed: Vec<Word>, locales: &[String], locale: &str) -> Result<Self> {
        if typed.iter().any(|w| !is_service(&w.text, locale)) {
            typed.retain(|w| !is_service(&w.text, locale));
        }
        typed.truncate(MOST_WORDS);
        let mut all: Vec<Meaning> = typed.into_iter().map(|typed| Meaning { typed, stems: BTreeMap::new() }).collect();
        straight(&mut *db, &mut all, locales).await?;
        together(&mut *db, &mut all, locales, locale).await?;
        Self::guess(db, all, locales, locale, &HashSet::new()).await
    }
    /// Looks for what unknown words may be, but not among `dead` ones.
    async fn guess(db: &mut PgConnection, mut all: Vec<Meaning>, locales: &[String], locale: &str, dead: &HashSet<String>) -> Result<Self> {
        if all.iter().any(|m| m.stems.is_empty()) {
            apart(&mut *db, &mut all, locales, locale, dead).await?;
            similar(db, &mut all, locales, dead).await?;
        }
        let lost = all.iter().any(|m| m.stems.is_empty());
        // Nobody has an iPhone here, so `iphone 15` is not about lamps of 15 W.
        let about = |known: bool| all.iter().any(|m| m.tells() && m.stems.is_empty() != known);
        if about(false) && !about(true) {
            all.clear();
        }
        all.retain(|m| !m.stems.is_empty());
        Ok(Self { all, lost })
    }
    /// Nothing has been found. The dictionary remembers words that products do not have any more: somebody has put
    /// `Футблка` right, and now it is a mistake again. `None` if it is not about them.
    pub async fn without_dead(mut self, db: &mut PgConnection, locales: &[String]) -> Result<Option<Self>> {
        let numbers: HashSet<&str> = self.all.iter().filter(|m| m.typed.is_number()).map(|m| m.typed.text.as_str()).collect();
        let stems = self.all.iter().flat_map(|m| m.stems.keys()).filter(|s| !numbers.contains(s.as_str()));
        let stems: Vec<String> = stems.collect::<HashSet<_>>().into_iter().cloned().collect();
        let quoted: Vec<String> = stems.iter().map(|s| quote(s)).collect();
        let dead = sqlx::query_scalar!(
            "select s as \"s!\" from unnest($1::text[], $2::text[]) x(s, q)
             where not exists (select from product_words p where p.words @@ x.q::tsquery and p.locale::text = any($3))",
            &stems,
            &quoted,
            locales
        );
        let dead: HashSet<String> = dead.fetch_all(&mut *db).await?.into_iter().collect();
        if dead.is_empty() {
            return Ok(None);
        }
        self.all.iter_mut().for_each(|m| m.stems.retain(|s, _| !dead.contains(s)));
        let locale = locales.first().map(String::as_str).unwrap_or_default();
        Self::guess(db, self.all, locales, locale, &dead).await.map(Some)
    }
    /// For the database: `('чохл' | 'чохлик') & 'xm'`. `None` if there is nothing to look for, or if to be loose is
    /// the same as not to be.
    pub fn condition(&self, loose: bool) -> Option<String> {
        let sign = if loose { " | " } else { " & " };
        (self.all.len() > usize::from(loose)).then(|| self.each().join(sign))
    }
    /// The same for every word apart.
    pub fn each(&self) -> Vec<String> {
        self.all.iter().map(Meaning::condition).collect()
    }
}
fn quote(stem: &str) -> String {
    format!("'{}'", stem.replace('\\', "").replace('\'', "''"))
}

/// The word itself, its other forms, words that begin like this, and the same in Latin letters.
async fn straight(db: &mut PgConnection, all: &mut [Meaning], locales: &[String]) -> Result<()> {
    let texts: Vec<String> = all.iter().map(|m| m.typed.text.clone()).collect();
    let stems: Vec<String> = all.iter().map(|m| m.typed.stem.clone()).collect();
    let most = (MOST_MEANINGS / all.len().max(1)) as i64;
    // Half of the shop begins with two letters. It makes sense only while they are all that has been typed.
    let shortest = if all.len() > 1 { 3 } else { 2 };
    let heard: Vec<String> = texts.iter().map(|t| if t.is_ascii() { by_ear(t) } else { String::new() }).collect();
    let rows = sqlx::query!(
        "select t.n::int as \"n!\", w.word as \"word!\", w.stem as \"stem!\", w.how as \"how!\"
         from unnest($1::text[], $2::text[], $4::text[]) with ordinality t(text, stem, heard, n) cross join lateral (
            (select word, stem, 0 as how from search_word where locale::text = any($3) and stem = t.stem limit 1)
            union all
            (select word, stem, 1 from search_word where locale::text = any($3) and length(t.text) >= $6 and word like t.text || '%' order by length(word), word limit $5)
            union all
            (select word, stem, 2 from search_word where locale::text = any($3) and latin <> word and length(t.heard) > 2 and latin like t.heard || '%' order by length(word), word limit $5)
         ) w",
        &texts,
        &stems,
        locales,
        &heard,
        most,
        shortest
    )
    .fetch_all(db)
    .await?;
    for m in all.iter_mut().filter(|m| m.typed.is_number()) {
        m.add(m.typed.text.clone(), 1.0);
    }
    for r in rows {
        let Some(m) = all.get_mut(r.n as usize - 1) else { continue };
        let whole = m.typed.text.chars().count() as f32 / r.word.chars().count().max(1) as f32;
        let sure = match r.how {
            0 => 1.0,
            1 => 0.5 + 0.4 * whole,
            _ => 0.4 + 0.4 * whole,
        };
        m.add(r.stem, sure);
    }
    Ok(())
}

/// `павер банк` and `павербанк`: two words may be one in the shop.
async fn together(db: &mut PgConnection, all: &mut [Meaning], locales: &[String], locale: &str) -> Result<()> {
    // `SKU 77777` stays two words even if it is written as one.
    let one = |p: &[Meaning]| match &words(&(p[0].typed.text.clone() + &p[1].typed.text), locale)[..] {
        [w] => w.stem.clone(),
        _ => String::new(),
    };
    let pairs: Vec<String> = all.windows(2).map(one).collect();
    // `doll’s house` too.
    let stems: Vec<String> = all.windows(2).map(|p| p[0].typed.stem_with(&p[1].typed)).collect();
    let wanted: Vec<String> = pairs.iter().chain(&stems).cloned().collect();
    let there = stems_of(db, &wanted, locales).await?;
    for n in 0..pairs.len() {
        for stem in [&pairs[n], &stems[n]] {
            if there.contains(stem) {
                all[n].add(stem.clone(), 0.9);
                all[n + 1].add(stem.clone(), 0.9);
            }
        }
    }
    Ok(())
}
/// Those of them that some products have.
async fn stems_of(db: &mut PgConnection, stems: &[String], locales: &[String]) -> Result<HashSet<String>> {
    let found =
        sqlx::query_scalar!("select distinct stem from search_word where locale::text = any($1) and stem = any($2)", locales, stems);
    Ok(found.fetch_all(db).await?.into_iter().collect())
}

/// `павербанк` and `павер банк`: one unknown word may be two known ones.
async fn apart(db: &mut PgConnection, all: &mut Vec<Meaning>, locales: &[String], locale: &str, dead: &HashSet<String>) -> Result<()> {
    const SHORTEST: usize = 3;
    let halves = |text: &str| -> Vec<(Word, Word)> {
        let c: Vec<char> = text.chars().collect();
        let word = |c: &[char]| words(&c.iter().collect::<String>(), locale).into_iter().next();
        (SHORTEST..=c.len().saturating_sub(SHORTEST)).filter_map(|n| Some((word(&c[..n])?, word(&c[n..])?))).collect()
    };
    let unknown: Vec<(usize, Vec<(Word, Word)>)> =
        all.iter().enumerate().filter(|(_, m)| m.stems.is_empty()).map(|(n, m)| (n, halves(&m.typed.text))).collect();
    let wanted: Vec<String> = unknown.iter().flat_map(|u| u.1.iter().flat_map(|(a, b)| [a.stem.clone(), b.stem.clone()])).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let mut there = stems_of(db, &wanted, locales).await?;
    there.retain(|s| !dead.contains(s));
    for (n, halves) in unknown.into_iter().rev() {
        let good = halves.into_iter().filter(|(a, b)| there.contains(&a.stem) && there.contains(&b.stem));
        // The more even the parts, the less likely it is an accident.
        let Some((a, b)) = good.max_by_key(|(a, b)| a.text.chars().count().min(b.text.chars().count())) else { continue };
        let one = |typed: Word| Meaning { stems: BTreeMap::from([(typed.stem.clone(), 0.8)]), typed };
        all.splice(n..=n, [one(a), one(b)]);
    }
    Ok(())
}

/// Words with a mistake or two, then those that sound alike, then those of the same root: `гантельки`, `гантелі`.
async fn similar(db: &mut PgConnection, all: &mut [Meaning], locales: &[String], dead: &HashSet<String>) -> Result<()> {
    let unknown: Vec<String> = all.iter().filter(|m| m.stems.is_empty()).map(|m| m.typed.text.clone()).collect();
    if unknown.is_empty() {
        return Ok(());
    }
    // Longer words are similar enough even with a mistake.
    let mut patterns: Vec<(&str, String, bool)> = Vec::new();
    for w in all.iter().filter(|m| m.stems.is_empty() && !m.typed.is_number()).map(|m| &m.typed) {
        for (text, stem) in [(&w.text, false), (&w.stem, true)] {
            if (4..=SHORT).contains(&text.chars().count()) {
                patterns.extend(with_one_mistake(text).into_iter().map(|p| (w.text.as_str(), p, stem)));
            }
        }
    }
    let of: Vec<&str> = patterns.iter().map(|p| p.0).collect();
    let stems: Vec<bool> = patterns.iter().map(|p| p.2).collect();
    let patterns: Vec<String> = patterns.iter().map(|p| p.1.clone()).collect();
    let rows = sqlx::query!(
        "select t.text as \"text!\", w.word as \"word!\", w.stem as \"stem!\", w.latin as \"latin!\" from unnest($1::text[]) t(text) cross join lateral (
            (select word, stem, latin from search_word where locale::text = any($2) and word % t.text order by similarity(word, t.text) desc, word limit 60)
            union
            (select word, stem, latin from search_word where locale::text = any($2) and t.text ~ '^[a-z]' and latin % t.text order by similarity(latin, t.text) desc, word limit 30)) w
         where length(t.text) > 3 and t.text !~ '^[0-9]'
         union select p.text, w.word, w.stem, w.latin from unnest($3::text[], $4::text[], $5::bool[]) p(text, pattern, stem)
         join search_word w on w.word like p.pattern and w.locale::text = any($2) where not p.stem
         union select p.text, w.word, w.stem, w.latin from unnest($3::text[], $4::text[], $5::bool[]) p(text, pattern, stem)
         join search_word w on w.stem like p.pattern and w.locale::text = any($2) where p.stem",
        &unknown,
        locales,
        &of as &[&str],
        &patterns,
        &stems
    )
    .fetch_all(db)
    .await?;
    for m in all.iter_mut().filter(|m| m.stems.is_empty()) {
        let typed = m.typed.text.clone();
        let (most, letters) = (forgiven(&typed), typed.chars().count());
        let near: Vec<NearWord> = rows
            .iter()
            .filter(|r| r.text == typed && !dead.contains(&r.stem))
            .map(|r| NearWord { word: &r.word, stem: &r.stem, latin: &r.latin })
            .collect();
        // `футбалок` is far from `футболка`, but without endings only one letter is wrong.
        let stem = m.typed.stem.clone();
        let bare = |r: &NearWord| if forgiven(&stem) > 0 { mistakes(&stem, r.stem, 1) } else { None };
        let wrong = |r: &NearWord| [mistakes(&typed, r.word, most), bare(r)].into_iter().flatten().min();
        if let Some(best) = near.iter().filter_map(&wrong).min() {
            for r in near.iter().filter(|r| wrong(r) == Some(best)) {
                m.add(r.stem.into(), 0.75 - 0.15 * best as f32);
            }
            continue;
        }
        let ear = by_ear(&typed);
        for r in near.iter().filter(|r| mistakes(&ear, r.latin, most.min(1)).is_some()) {
            m.add(r.stem.into(), 0.5);
        }
        if !m.stems.is_empty() {
            continue;
        }
        let root = |r: &NearWord| {
            let same = common_beginning(&typed, r.word);
            Some(same).filter(|n| *n >= 4 && n * 10 >= letters * 6 && n * 10 >= r.word.chars().count() * 6)
        };
        if let Some(best) = near.iter().filter_map(&root).max() {
            for r in near.iter().filter(|r| root(r) == Some(best)) {
                m.add(r.stem.into(), 0.4);
            }
        }
    }
    Ok(())
}
struct NearWord<'a> {
    word: &'a str,
    stem: &'a str,
    latin: &'a str,
}
