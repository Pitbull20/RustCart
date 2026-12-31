//! English words that the common rules do not cover.

use rust_stemmers::{Algorithm, Stemmer};
use std::sync::LazyLock;

static ENGLISH: LazyLock<Stemmer> = LazyLock::new(|| Stemmer::create(Algorithm::English));

pub(super) fn stem(word: &str) -> String {
    ENGLISH.stem(&regular(word)).into_owned()
}
/// `knives` → `knife`. Those that shops sell.
pub(super) fn regular(word: &str) -> String {
    const ODD: &[(&str, &str)] = &[
        ("men", "man"),
        ("women", "woman"),
        ("children", "child"),
        ("feet", "foot"),
        ("teeth", "tooth"),
        ("mice", "mouse"),
        ("geese", "goose"),
        ("people", "person"),
        ("knives", "knife"),
        ("shelves", "shelf"),
        ("scarves", "scarf"),
        ("leaves", "leaf"),
        ("loaves", "loaf"),
        ("wolves", "wolf"),
        ("halves", "half"),
        ("dice", "die"),
    ];
    ODD.iter().find(|o| o.0 == word).map_or(word, |o| o.1).into()
}
