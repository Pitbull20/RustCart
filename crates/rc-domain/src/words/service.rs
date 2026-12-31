//! Words that say nothing about a thing: `чохол для телефону` is `чохол` and `телефон`.

const UKRAINIAN: &[&str] =
    &["для", "до", "від", "з", "із", "зі", "на", "в", "у", "та", "і", "й", "або", "чи", "під", "по", "за", "без", "про", "як", "що", "це"];
const ENGLISH: &[&str] = &["for", "with", "the", "a", "an", "of", "and", "or", "in", "on", "to", "by", "from", "s"];
const OTHERS: &[(&str, &[&str])] = &[
    ("ru", &["для", "до", "от", "с", "со", "на", "в", "и", "или", "под", "по", "за", "без", "к"]),
    ("pl", &["dla", "do", "od", "z", "ze", "na", "w", "i", "oraz", "lub", "pod", "po", "za", "bez"]),
    ("de", &["fur", "mit", "der", "die", "das", "den", "dem", "ein", "eine", "und", "oder", "in", "im", "zu", "von", "auf", "ohne"]),
    ("fr", &["pour", "avec", "le", "la", "les", "un", "une", "des", "du", "de", "et", "ou", "en", "a", "sans", "d", "l"]),
    ("es", &["para", "con", "el", "la", "los", "las", "un", "una", "de", "del", "y", "o", "en", "a", "sin"]),
    ("it", &["per", "con", "il", "lo", "la", "i", "gli", "le", "un", "una", "di", "del", "e", "o", "in", "a", "senza", "da"]),
];

/// `word` is as `words` gives it: in lower case, without signs above Latin letters.
pub fn is_service(word: &str, locale: &str) -> bool {
    let language = locale.split('-').next().unwrap_or_default();
    match language {
        "uk" => UKRAINIAN.contains(&word),
        "en" => ENGLISH.contains(&word),
        l => OTHERS.iter().any(|o| o.0 == l && o.1.contains(&word)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_written_as_words_are_read() {
        let all = [("uk", UKRAINIAN), ("en", ENGLISH)].into_iter().chain(OTHERS.iter().copied());
        for (locale, list) in all {
            for w in list {
                let read = super::super::words(w, locale);
                assert!(read.len() == 1 && is_service(&read[0].text, locale), "{w} in {locale}");
            }
        }
    }
}
