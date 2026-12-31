use serde::{Deserialize, Serialize};
use std::fmt;

/// Language in BCP 47 format: `uk`, `pt-BR`, `es-419`, `zh-Hant-TW`. Same check as in the `locale_code` domain.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Locale(String);

#[derive(Debug, thiserror::Error)]
#[error("'{0}' does not look like a language code")]
pub struct LocaleError(String);

impl Locale {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn valid(s: &str) -> bool {
    let lower = |p: &str| p.bytes().all(|b| b.is_ascii_lowercase());
    let upper = |p: &str| p.bytes().all(|b| b.is_ascii_uppercase());
    let script = |p: &str| p.len() == 4 && upper(&p[..1]) && lower(&p[1..]);
    let region = |p: &str| (p.len() == 2 && upper(p)) || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()));
    if !s.is_ascii() {
        return false;
    }
    let parts: Vec<&str> = s.split('-').collect();
    (2..=3).contains(&parts[0].len())
        && lower(parts[0])
        && match parts[1..] {
            [] => true,
            [a] => script(a) || region(a),
            [a, b] => script(a) && region(b),
            _ => false,
        }
}

impl TryFrom<String> for Locale {
    type Error = LocaleError;
    fn try_from(s: String) -> Result<Self, LocaleError> {
        if valid(&s) { Ok(Locale(s)) } else { Err(LocaleError(s)) }
    }
}
impl std::str::FromStr for Locale {
    type Err = LocaleError;
    fn from_str(s: &str) -> Result<Self, LocaleError> {
        s.to_string().try_into()
    }
}
impl From<Locale> for String {
    fn from(l: Locale) -> String {
        l.0
    }
}
impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_canonical_codes() {
        for ok in ["uk", "en", "fil", "pt-BR", "es-419", "zh-Hant", "zh-Hant-TW"] {
            assert!(ok.parse::<Locale>().is_ok(), "{ok}");
        }
        for bad in ["", "u", "UK", "uk_UA", "uk-ua", "ukrainian", "pt-BR-Hant", "zh-hant", "у-UA", "en-", "en-GB-x"] {
            assert!(bad.parse::<Locale>().is_err(), "{bad}");
        }
    }
}
