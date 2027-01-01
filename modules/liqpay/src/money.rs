//! Sums of LiqPay are decimal numbers such as 7.34. Here they are never floats.

use rustcart_sdk::serde_json::Number;
use rustcart_sdk::{ModuleError, Result};

/// The only ones that LiqPay takes, and all of them have hundredths.
pub const CURRENCIES: &[&str] = &["UAH", "USD", "EUR"];

/// 734 to 7.34
pub fn number(minor: i64) -> Result<Number> {
    format!("{}.{:02}", minor / 100, minor % 100).parse().map_err(|_| ModuleError::Internal(format!("{minor} is not a sum")))
}
/// "7.34" to 734. What is not clear to the last digit is not a sum.
pub fn minor(text: &str) -> Option<i64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(part) || part.bytes().skip(2).any(|b| b != b'0') {
        return None;
    }
    let part: String = part.chars().chain("00".chars()).take(2).collect();
    whole.parse::<i64>().ok()?.checked_mul(100)?.checked_add(part.parse().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kopecks_are_not_lost() {
        for (sum, text) in [(734, "7.34"), (5, "0.05"), (700, "7.00"), (99_999_999_999_999, "999999999999.99")] {
            assert_eq!(number(sum).unwrap().to_string(), text);
            assert_eq!(minor(text), Some(sum));
        }
        for (text, sum) in [("7", 700), ("7.3", 730), ("7.3400", 734), ("0.1", 10), ("0", 0)] {
            assert_eq!(minor(text), Some(sum), "{text}");
        }
        for text in ["", ".5", "7.345", "-7", "7,34", "7e2", " 7", "7.3.4", "99999999999999999999"] {
            assert_eq!(minor(text), None, "{text}");
        }
    }
}
