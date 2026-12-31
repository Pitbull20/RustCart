//! Words of a text in the form that search compares: without endings, so that a person who types `чохли` finds
//! `чохол`. The same function reads products and queries, so whatever it does wrong, it does wrong on both sides.

mod english;
mod likeness;
mod service;
mod ukrainian;

pub use likeness::{by_ear, common_beginning, forgiven, mistakes, other_layout, with_one_mistake};
pub use service::is_service;

use rust_stemmers::{Algorithm, Stemmer};
use unicode_normalization::UnicodeNormalization;

/// One word, a number or a code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    /// As it is written, in lower case.
    pub text: String,
    /// What is compared.
    pub stem: String,
}

impl Word {
    /// What the stem would be if these two were one word: `doll’s house`, `dollhouse`.
    pub fn stem_with(&self, next: &Word) -> String {
        single(&format!("{}{}", self.stem, next.stem))
    }
    pub fn is_number(&self) -> bool {
        self.text.starts_with(|c: char| c.is_ascii_digit())
    }
}

/// Longer ones are not words, and PostgreSQL refuses them.
const LONGEST: usize = 60;

/// `Чайник 1,7л «Хвиля»` → `чайник`, `1.7`, `л`, `хвиля`.
pub fn words(text: &str, locale: &str) -> Vec<Word> {
    let stemmer = Stems::new(locale);
    split(text).into_iter().map(|text| Word { stem: stemmer.stem(&text), text }).collect()
}

/// Letters and digits apart: `500мл`, `500 мл` and `500-мл` are the same. A comma or a dot inside of a number is a
/// part of it.
fn split(text: &str) -> Vec<String> {
    // Some systems write `й` as two signs, `и` and a breve.
    let all: Vec<char> = text.nfc().flat_map(char::to_lowercase).filter_map(plain).collect();
    let mut out: Vec<String> = Vec::new();
    let mut word = String::new();
    for (i, &c) in all.iter().enumerate() {
        let digit_before = word.ends_with(|c: char| c.is_ascii_digit() || c == '.');
        let digit_after = all.get(i + 1).is_some_and(char::is_ascii_digit);
        if (c == ',' || c == '.') && digit_before && digit_after && !word.contains('.') {
            word.push('.');
        } else if c.is_alphanumeric() {
            if !word.is_empty() && digit_before != c.is_ascii_digit() {
                out.push(std::mem::take(&mut word));
            }
            word.push(c);
        } else if !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    out.push(word);
    out.retain(|w| !w.is_empty() && w.chars().count() <= LONGEST);
    // `2.50` and `2,5`.
    for w in &mut out {
        if w.contains('.') {
            w.truncate(w.trim_end_matches('0').trim_end_matches('.').len());
        }
    }
    out
}
/// Signs that people leave out or mix up. `None` for those that are not there at all: `м'яч` is `мяч`.
fn plain(c: char) -> Option<char> {
    match c {
        '\'' | '’' | 'ʼ' | '`' | '\u{ad}' | '\u{300}'..='\u{36f}' => None,
        'ґ' => Some('г'),
        'ё' => Some('е'),
        // Café is typed as cafe. Only Latin letters: in other alphabets such signs make another letter.
        c if ('\u{c0}'..='\u{24f}').contains(&c) => {
            deunicode::deunicode_char(c).and_then(|s| s.chars().next()).map(|c| c.to_ascii_lowercase())
        }
        c => Some(c),
    }
}

enum Stems {
    Ukrainian,
    /// The language of the text and English, because names of models are in English everywhere.
    Snowball(Option<Stemmer>),
}
impl Stems {
    fn new(locale: &str) -> Self {
        let language = locale.split('-').next().unwrap_or_default();
        if language == "uk" { Stems::Ukrainian } else { Stems::Snowball(algorithm(language).map(Stemmer::create)) }
    }
    fn stem(&self, word: &str) -> String {
        if word.starts_with(|c: char| c.is_ascii_digit()) {
            return word.into();
        }
        let latin = word.chars().all(|c| c.is_ascii_alphanumeric());
        let stem = match self {
            Stems::Ukrainian if latin => english::stem(word),
            Stems::Ukrainian => ukrainian::stem(word),
            Stems::Snowball(None) => word.into(),
            Stems::Snowball(Some(s)) => s.stem(&english::regular(word)).into_owned(),
        };
        match single(&stem) {
            // `ь` alone, `έως`: nothing but an ending.
            s if s.is_empty() => word.into(),
            s => s,
        }
    }
}
fn algorithm(language: &str) -> Option<Algorithm> {
    Some(match language {
        "ar" => Algorithm::Arabic,
        "da" => Algorithm::Danish,
        "nl" => Algorithm::Dutch,
        "en" => Algorithm::English,
        "fi" => Algorithm::Finnish,
        "fr" => Algorithm::French,
        "de" => Algorithm::German,
        "el" => Algorithm::Greek,
        "hu" => Algorithm::Hungarian,
        "it" => Algorithm::Italian,
        "nb" | "nn" | "no" => Algorithm::Norwegian,
        "pt" => Algorithm::Portuguese,
        "ro" => Algorithm::Romanian,
        "ru" => Algorithm::Russian,
        "es" => Algorithm::Spanish,
        "sv" => Algorithm::Swedish,
        "ta" => Algorithm::Tamil,
        "tr" => Algorithm::Turkish,
        _ => return None,
    })
}
/// `программа` and `програма`: doubled letters are the most common mistake, and almost never the only difference.
/// But in short words they are: AA and AAA, XL and XXL.
fn single(word: &str) -> String {
    if word.chars().count() <= 4 {
        return word.into();
    }
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stems(text: &str, locale: &str) -> Vec<String> {
        words(text, locale).into_iter().map(|w| w.stem).collect()
    }

    #[test]
    fn numbers_and_units_stand_apart() {
        let t = |s: &str| split(s);
        for same in ["1,7 л", "1.7л", "1,70Л"] {
            assert_eq!(t(same), ["1.7", "л"], "{same}");
        }
        assert_eq!(t("Кабель USB-C, 2 м"), ["кабель", "usb", "c", "2", "м"]);
        assert_eq!(t("WH-1000XM5"), ["wh", "1000", "xm", "5"]);
        assert_eq!(t("М’яч м'ячик Café"), ["мяч", "мячик", "cafe"]);
        assert_eq!(t("... , 3. 12.05.2027"), ["3", "12.05", "2027"]);
        assert!(t("—").is_empty());
        assert_eq!(t("чаи\u{306}ник İstanbul за\u{301}мок"), ["чайник", "istanbul", "замок"], "signs that are written apart");
    }

    #[test]
    fn a_word_never_disappears() {
        for (text, locale) in [("Ь", "uk"), ("а б ь", "uk"), ("έως", "el"), ("ـ", "ar"), ("s", "en"), ("ий", "uk"), ("ъ", "ru")]
        {
            assert!(words(text, locale).iter().all(|w| !w.stem.is_empty()), "{text}");
        }
    }

    #[test]
    fn sizes_are_different_words() {
        for (a, b) in [("AA", "AAA"), ("XL", "XXL"), ("XXL", "XXXL")] {
            assert_ne!(stems(a, "uk"), stems(b, "uk"));
            assert_ne!(stems(a, "en"), stems(b, "en"));
        }
        assert_eq!(stems("программа", "uk"), stems("програма", "uk"));
        let two = words("doll’s house", "en");
        assert_eq!([two[0].stem_with(&two[1])], stems("dollhouse", "en")[..]);
    }

    #[test]
    fn languages_have_their_own_rules() {
        assert_eq!(stems("knives", "en"), stems("knife", "en"));
        assert_eq!(stems("Kopfhörer", "de"), stems("kopfhorer", "de"));
        assert_eq!(stems("gaming headphones", "uk"), stems("headphone gaming", "uk").into_iter().rev().collect::<Vec<_>>());
        assert_eq!(stems("コーヒー", "ja"), ["コーヒー"], "nothing is broken where there are no rules");
    }
}
