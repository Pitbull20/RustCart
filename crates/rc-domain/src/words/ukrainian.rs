//! Ukrainian words without endings. Not grammar, but its shadow: forms of one word have to give the same, and what
//! exactly they give nobody sees.

/// The longest first. Nouns, adjectives and the few verbs that get into names of goods.
const ENDINGS: &[&str] = &[
    "ішого",
    "ішому",
    "ішими",
    "ого",
    "ому",
    "ими",
    "іми",
    "има",
    "ями",
    "ами",
    "ові",
    "еві",
    "єві",
    "ією",
    "ьою",
    "істю",
    "ий",
    "ій",
    "їй",
    "их",
    "іх",
    "їх",
    "им",
    "ім",
    "їм",
    "ою",
    "ею",
    "єю",
    "ої",
    "ої",
    "ям",
    "ам",
    "ях",
    "ах",
    "ом",
    "ем",
    "єм",
    "ів",
    "їв",
    "ей",
    "єй",
    "ьо",
    "а",
    "я",
    "о",
    "е",
    "є",
    "у",
    "ю",
    "и",
    "і",
    "ї",
    "й",
    "ь",
];
const VOWELS: &str = "аеєиіїоуюя";

fn vowel(c: char) -> bool {
    VOWELS.contains(c)
}

pub(super) fn stem(word: &str) -> String {
    let mut s: Vec<char> = word.chars().collect();
    cut(&mut s);
    // `м'ясо` and `мясо` have become one before, and here the soft sign inside goes too: `різьба`, `різба`.
    s.retain(|c| *c != 'ь');
    without_running_vowel(&mut s);
    without_diminutive(&mut s);
    // `дощок`, `дошка`.
    if let [.., 'щ', 'к'] = s[..] {
        let at = s.len() - 2;
        s[at] = 'ш';
    }
    s.into_iter().collect()
}

/// What stays has to be a word still: at least two letters, one of them a vowel.
fn cut(s: &mut Vec<char>) {
    for ending in ENDINGS {
        let n = ending.chars().count();
        let Some(left) = s.len().checked_sub(n) else { continue };
        let fits = s[left..].iter().copied().eq(ending.chars());
        if fits && left >= 2 && s[..left].iter().any(|c| vowel(*c)) {
            s.truncate(left);
            // `вовна` → `вовн`, `шиї` → `ши`: a vowel at the end is a rest of the ending.
            while s.len() > 3 && s.last().is_some_and(|c| vowel(*c)) {
                s.pop();
            }
            return;
        }
    }
}

/// `чохол`, `чохла`; `прасок`, `праска`; `стіл`, `столи`; `ніж`, `ножі`: the vowel before the last consonant comes,
/// goes and changes, so it is always left out.
fn without_running_vowel(s: &mut Vec<char>) {
    if let [.., before, v, last] = s[..]
        && "оеєіїи".contains(v)
        && v != 'и'
        && !vowel(before)
        && !vowel(last)
    {
        s.remove(s.len() - 2);
    }
}

/// `чашечка` → `чашка`, `ложечка` → `ложка`.
fn without_diminutive(s: &mut Vec<char>) {
    if s.len() > 5
        && let [.., 'о' | 'е' | 'є', 'ч', 'к'] = s[..]
    {
        s.truncate(s.len() - 3);
        s.push('к');
    }
}

#[cfg(test)]
mod tests {
    use super::super::words;

    fn one(w: &str) -> String {
        words(w, "uk").remove(0).stem
    }

    #[test]
    fn forms_of_a_word_are_one_word() {
        for forms in [
            "чохол чохла чохлу чохлом чохли чохлів чохлами чохлах",
            "праска праски праску праскою прасок прасками",
            "стіл стола столу столом столи столів",
            "ніж ножа ножі ножів ножем",
            "чашка чашки чашок чашку чашечка чашечки чашечок",
            "сукня сукні суконь сукню сукнями",
            "кросівки кросівок кросівками",
            "чорний чорна чорне чорні чорного чорному чорним чорних чорною чорну чорної",
            "синій синя сині синього синім синіх синьою",
            "телефон телефони телефонів телефону телефоном",
            "двері дверей дверима",
            "кабель кабелі кабелів кабелю кабелем",
            "папір паперу папером",
            "крісло крісла крісел кріслом",
            "ложка ложки ложок ложечка",
            "рюкзак рюкзаки рюкзаків рюкзаком",
            "м'яч мяч м’ячі мячів",
            "дитячий дитяча дитячі дитячих дитячого",
            "ковдра ковдри ковдр ковдрою",
            "свічка свічки свічок свічкою",
            "штани штанів штанами",
            "лампа лампи ламп лампою",
            "дошка дошки дощок",
        ] {
            let all: Vec<(String, String)> = forms.split(' ').map(|w| (w.to_string(), one(w))).collect();
            let odd: Vec<_> = all.iter().filter(|w| w.1 != all[0].1).collect();
            assert!(odd.is_empty(), "{}: {odd:?}", all[0].1);
        }
    }

    #[test]
    fn different_words_stay_different() {
        for (a, b) in [
            ("чайник", "чай"),
            ("ручка", "рука"),
            ("ложка", "ложе"),
            ("стіл", "стілець"),
            ("ніж", "ножиці"),
            ("лампа", "лама"),
            ("куртка", "курка"),
            ("сумка", "сума"),
            ("каска", "казка"),
            ("мило", "мила"),
            ("миска", "мишка"),
            ("плита", "плитка"),
            ("килим", "килимок"),
        ] {
            if (a, b) == ("мило", "мила") {
                assert_eq!(one(a), one(b), "nobody can tell them apart without the sentence");
                continue;
            }
            assert_ne!(one(a), one(b), "{a} {b}");
        }
    }
}
