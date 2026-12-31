//! How close a typed word is to a known one.

/// The number of mistakes between two words: a letter is missing, extra, wrong, or two of them have changed places.
/// Stops counting after `most`.
pub fn mistakes(a: &str, b: &str, most: usize) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    // Three rows of the usual table are enough.
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            let mut best = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + usize::from(!same));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row.push(best);
        }
        if row.iter().all(|n| *n > most) {
            return None;
        }
        before = std::mem::replace(&mut last, row);
    }
    Some(last[b.len()]).filter(|n| *n <= most)
}
/// How many mistakes a word of this length may have and still be recognized.
pub fn forgiven(word: &str) -> usize {
    match word.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Everything that a word may be if there is one mistake in it, for `LIKE`: `_` stands for any letter. Similarity by
/// parts of three letters does not see mistakes in short words: `чшака` and `чашка` have almost nothing in common.
pub fn with_one_mistake(word: &str) -> Vec<String> {
    let c: Vec<char> = word.chars().collect();
    let text = |parts: &[&[char]]| parts.concat().into_iter().collect::<String>();
    let mut out = Vec::new();
    for n in 0..=c.len() {
        let (before, after) = c.split_at(n);
        out.push(text(&[before, &['_'], after]));
        if let [here, rest @ ..] = after {
            out.push(text(&[before, &['_'], rest]));
            out.push(text(&[before, rest]));
            if let [next, rest @ ..] = rest {
                out.push(text(&[before, &[*next, *here], rest]));
            }
        }
    }
    out
}

/// How many letters two words have in common at the beginning.
pub fn common_beginning(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}
/// Latin letters as they are heard. There are several ways to write Ukrainian in them, and people do not know which
/// one is official: `vishivanka`, `vyshyvanka`.
pub fn by_ear(latin: &str) -> String {
    let mut s = latin.to_lowercase();
    for (from, to) in [("shch", "sch"), ("kh", "h"), ("ck", "k"), ("x", "ks"), ("w", "v"), ("j", "i"), ("y", "i"), ("ii", "i"), ("g", "h")]
    {
        s = s.replace(from, to);
    }
    s
}

const LATIN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,./`";
const UKRAINIAN: &str = "йцукенгшщзхїфівапролджєячсмитьбю.'";
/// The same keys in the other layout: `aen,jkrf` → `футболка`, `шзрщту` → `iphone`. `None` if there is nothing to change.
pub fn other_layout(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    let swap = |from: &str, to: &str| -> String {
        text.chars().map(|c| from.chars().position(|x| x == c).and_then(|n| to.chars().nth(n)).unwrap_or(c)).collect()
    };
    let cyrillic = text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    let latin = text.chars().any(|c| c.is_ascii_alphabetic());
    match (cyrillic, latin) {
        (true, false) => Some(swap(UKRAINIAN, LATIN)),
        (false, true) => Some(swap(LATIN, UKRAINIAN)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_counted() {
        for (a, b, n) in [
            ("чохол", "чохол", Some(0)),
            ("чохл", "чохол", Some(1)),
            ("навушинки", "навушники", Some(1)),
            ("телефон", "тилифон", Some(2)),
            ("стіл", "крісло", None),
            ("kettle", "ketle", Some(1)),
            ("", "ab", Some(2)),
        ] {
            assert_eq!((mistakes(a, b, 2), mistakes(b, a, 2)), (n, n), "{a} {b}");
        }
        assert_eq!(mistakes("ніж", "ложка", 2), None);
    }

    #[test]
    fn one_mistake_may_be_anywhere() {
        let fits = |pattern: &str, word: &str| {
            pattern.chars().count() == word.chars().count() && pattern.chars().zip(word.chars()).all(|(p, w)| p == '_' || p == w)
        };
        let found = |typed: &str, word: &str| with_one_mistake(typed).iter().any(|p| fits(p, word));
        for typed in ["чшака", "ашка", "чашк", "чаашка", "чажка", "пчашка", "чашак", "чашкк"] {
            assert!(found(typed, "чашка") && mistakes(typed, "чашка", 1).is_some(), "{typed}");
        }
        assert!(!found("чшкаа", "чашка"));
    }

    #[test]
    fn latin_letters_are_heard() {
        assert_eq!(by_ear("vishivanka"), by_ear("vyshyvanka"));
        assert_eq!(by_ear("yabluko"), by_ear("iabluko"));
        assert_eq!(common_beginning("гантельки", "гантелі"), 6);
    }

    #[test]
    fn a_wrong_layout_is_read() {
        assert_eq!(other_layout("aen,jkrf").as_deref(), Some("футболка"));
        assert_eq!(other_layout("Шзрщту").as_deref(), Some("iphone"));
        assert_eq!(other_layout("чохол iphone"), None, "both are here, so the person knows what they are doing");
    }
}
