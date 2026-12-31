//! Codes and addresses out of names: `Чорна футболка` → `chorna-futbolka`.

use deunicode::deunicode_char;

/// Longer ones are cut at a word.
const MAX: usize = 80;

/// Ukrainian by the official table of 2010. `None` for characters of other alphabets.
fn ukrainian(c: char, starts_word: bool) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "h",
        'ґ' => "g",
        'д' => "d",
        'е' => "e",
        'є' => ["ie", "ye"][usize::from(starts_word)],
        'ж' => "zh",
        'з' => "z",
        'и' => "y",
        'і' => "i",
        'ї' => ["i", "yi"][usize::from(starts_word)],
        'й' => ["i", "y"][usize::from(starts_word)],
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ь' => "",
        'ю' => ["iu", "yu"][usize::from(starts_word)],
        'я' => ["ia", "ya"][usize::from(starts_word)],
        _ => return None,
    })
}

/// Lowercase Latin letters, digits and dashes. Empty if the text has nothing to make it from.
/// `locale` matters where alphabets look the same but are read differently.
pub fn slug(text: &str, locale: &str) -> String {
    let mut out = String::new();
    let mut previous = ' ';
    let lower: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    for (i, c) in lower.iter().copied().enumerate() {
        // An apostrophe is a part of the word: `м'яч` → `miach`.
        if matches!(c, '\'' | '’' | 'ʼ' | '`') {
            continue;
        }
        let piece = match ukrainian(c, !previous.is_alphanumeric()) {
            // `зг` is written as `zgh`, not to be mistaken for `ж`.
            Some("h") if previous == 'з' && i > 0 && locale == "uk" => "gh",
            Some(p) if locale == "uk" => p,
            _ => deunicode_char(c).unwrap_or(""),
        };
        previous = c;
        if !c.is_alphanumeric() {
            if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
            continue;
        }
        out.extend(piece.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()));
    }
    if out.len() > MAX {
        let cut = out[..=MAX].rfind('-').unwrap_or(MAX);
        out.truncate(cut);
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::slug;

    #[test]
    fn names_become_addresses() {
        for (text, locale, expected) in [
            ("Чорна футболка", "uk", "chorna-futbolka"),
            ("Єгипетська ягода, м'яч і Їжак", "uk", "yehypetska-yahoda-miach-i-yizhak"),
            ("Згорани Розгін", "uk", "zghorany-rozghin"),
            ("Щось  —  нове!", "uk", "shchos-nove"),
            ("Füße & Größe", "de", "fusse-grosse"),
            ("Crème brûlée 100%", "fr", "creme-brulee-100"),
            ("iPhone 17 Pro (256 ГБ)", "uk", "iphone-17-pro-256-hb"),
            ("!!!", "uk", ""),
        ] {
            assert_eq!(slug(text, locale), expected, "{text}");
        }
        let long = slug(&"довга назва ".repeat(20), "uk");
        assert!(long.len() <= 80 && long.split('-').all(|w| ["dovha", "nazva"].contains(&w)), "{long}");
    }
}
