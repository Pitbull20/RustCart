//! Stripe counts in the smallest units too, but they are not always those of ISO 4217 that the shop counts in. A mistake
//! here takes a hundred times more or less, so only what is known for sure is taken, and everything else is refused.

use rustcart_sdk::{ModuleError, Money, Result};

/// Hundredths both here and there.
const HUNDREDTHS: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BMD BND BOB BRL BSD BWP BYN BZD CAD CDF CHF CNY COP \
    CRC CVE CZK DKK DOP DZD EGP ETB EUR FJD FKP GBP GEL GIP GMD GTQ GYD HKD HNL HTG HUF IDR ILS INR JMD KES KGS KHR KYD KZT LAK LBP LKR \
    LRD LSL MAD MDL MKD MMK MNT MOP MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD PAB PEN PGK PHP PKR PLN QAR RON RSD RUB SAR SBD SCR \
    SEK SGD SHP SLE SOS SRD SZL THB TJS TOP TRY TTD TWD TZS UAH USD UYU UZS WST XCD YER ZAR ZMW";
/// No smaller units. PYG is not here: nobody could confirm how Stripe counts it now. Nor is MGA: it has hundredths in
/// ISO 4217 and none in Stripe.
const WHOLE: &str = "BIF CLP DJF GNF JPY KMF KRW RWF VND VUV XAF XOF XPF";
/// None either, but for old times' sake Stripe wants hundredths, and they are always 00.
const WHOLE_WITH_ZEROS: &str = "ISK UGX";
/// Thousandths, and Stripe wants the last digit to be 0.
const THOUSANDTHS: &str = "BHD JOD KWD OMR TND";

fn among(list: &str, currency: &str) -> bool {
    list.split_ascii_whitespace().any(|c| c == currency)
}
pub fn taken(currency: &str) -> bool {
    [HUNDREDTHS, WHOLE, WHOLE_WITH_ZEROS, THOUSANDTHS].iter().any(|list| among(list, currency))
}
/// Below this Stripe refuses. In other currencies the limit depends on the rate of the day, so Stripe tells it itself.
pub fn least(currency: &str) -> Option<i64> {
    match currency {
        "USD" | "EUR" => Some(50),
        "GBP" => Some(30),
        "PLN" => Some(200),
        _ => None,
    }
}

/// A sum of the shop as Stripe wants it.
pub fn theirs(sum: &Money) -> Result<i64> {
    let bad = |why: String| Err(ModuleError::InvalidInput(why));
    if sum.minor <= 0 {
        return bad("the sum has to be more than nothing".into());
    }
    if !taken(&sum.currency) {
        return bad(format!("Stripe does not take {} here", sum.currency));
    }
    if among(THOUSANDTHS, &sum.currency) && sum.minor % 10 != 0 {
        return bad(format!("Stripe does not take thousandths of {}: the last digit has to be 0", sum.currency));
    }
    if among(WHOLE_WITH_ZEROS, &sum.currency) {
        return sum.minor.checked_mul(100).map_or_else(|| bad("the sum is too large".into()), Ok);
    }
    Ok(sum.minor)
}
/// A sum of Stripe as the shop counts it.
pub fn ours(amount: i64, currency: &str) -> Money {
    let currency = currency.to_ascii_uppercase();
    let minor = if among(WHOLE_WITH_ZEROS, &currency) { amount / 100 } else { amount };
    Money { minor, currency }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_the_same_on_both_sides() {
        for (minor, currency, stripe) in [(7050, "UAH", 7050), (500, "JPY", 500), (5, "ISK", 500), (5, "UGX", 500), (1230, "KWD", 1230)] {
            assert_eq!(theirs(&Money::new(minor, currency)).unwrap(), stripe, "{currency}");
            assert_eq!(ours(stripe, &currency.to_ascii_lowercase()).minor, minor, "{currency}");
        }
    }
    #[test]
    fn what_is_not_sure_is_not_taken() {
        for (minor, currency) in
            [(1234, "KWD"), (100, "MGA"), (100, "PYG"), (1000, "IQD"), (1000, "LYD"), (100, ""), (100, "uah"), (0, "UAH"), (-5, "UAH")]
        {
            assert!(theirs(&Money::new(minor, currency)).is_err(), "{minor} {currency}");
        }
        assert!(theirs(&Money::new(i64::MAX, "ISK")).is_err());
        assert!(!taken("MGA") && !taken("PYG") && !taken("UA") && !taken("UAH USD"));
    }
    #[test]
    fn no_currency_is_counted_in_two_ways() {
        let all: Vec<&str> = [HUNDREDTHS, WHOLE, WHOLE_WITH_ZEROS, THOUSANDTHS].iter().flat_map(|l| l.split_ascii_whitespace()).collect();
        let once: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(all.len(), once.len());
        assert!(all.iter().all(|c| c.len() == 3));
    }
}
