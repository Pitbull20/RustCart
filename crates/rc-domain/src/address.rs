//! What an address has to have. Countries differ, and nothing here refuses what a postman would understand: a shop that
//! knows better than its customer where they live loses them.

/// Whether a form asks for something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Needed,
    /// It may be left empty.
    Optional,
    No,
}

/// A parcel does not find its way without a state or a province.
const WITH_REGION: &[&str] = &["AE", "AU", "BR", "CA", "CN", "ES", "HK", "ID", "IN", "IT", "JP", "KR", "MX", "MY", "US"];
/// There are none at all, or nobody knows theirs.
const WITHOUT_POSTCODE: &[&str] = &[
    "AE", "AG", "AN", "AO", "AW", "BF", "BI", "BJ", "BO", "BS", "BW", "BZ", "CD", "CF", "CG", "CI", "CK", "CM", "CW", "DJ", "DM", "ER",
    "FJ", "GA", "GD", "GH", "GM", "GQ", "GY", "HK", "KI", "KM", "KN", "KP", "LY", "ML", "MO", "MR", "MW", "NR", "NU", "QA", "RW", "SB",
    "SC", "SL", "SR", "SS", "ST", "SX", "SY", "TD", "TF", "TG", "TK", "TL", "TO", "TV", "UG", "VU", "YE", "ZW",
];
/// They have them, but a parcel comes without one as well.
const POSTCODE_OPTIONAL: &[&str] = &[
    "BB", "BH", "CL", "CO", "EG", "GT", "HN", "IE", "JM", "JO", "KE", "KW", "LB", "LC", "MU", "NG", "NI", "OM", "PA", "PE", "PY", "SV",
    "TT", "TZ", "UA", "VC", "VE", "VN",
];

pub fn region(country: &str) -> Asked {
    if WITH_REGION.contains(&country) { Asked::Needed } else { Asked::Optional }
}
pub fn postcode(country: &str) -> Asked {
    match country {
        c if WITHOUT_POSTCODE.contains(&c) => Asked::No,
        c if POSTCODE_OPTIONAL.contains(&c) => Asked::Optional,
        _ => Asked::Needed,
    }
}

/// Something that a courier can call: `+380 (67) 123-45-67`.
pub fn good_phone(text: &str) -> bool {
    let digits = text.chars().filter(char::is_ascii_digit).count();
    (5..=15).contains(&digits) && text.chars().all(|c| c.is_ascii_digit() || " +-().".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_ask_for_different_things() {
        assert_eq!((region("US"), postcode("US")), (Asked::Needed, Asked::Needed));
        assert_eq!((region("UA"), postcode("UA")), (Asked::Optional, Asked::Optional));
        assert_eq!((region("HK"), postcode("HK")), (Asked::Needed, Asked::No));
        for list in [WITH_REGION, WITHOUT_POSTCODE, POSTCODE_OPTIONAL] {
            assert!(list.is_sorted(), "{list:?}");
        }
        assert!(!POSTCODE_OPTIONAL.iter().any(|c| WITHOUT_POSTCODE.contains(c)));
    }

    #[test]
    fn a_phone_is_what_can_be_dialled() {
        assert!(["+380 (67) 123-45-67", "0671234567", "112 00"].iter().all(|p| good_phone(p)));
        assert!(["", "1234", "call me", "+380671234567 Olena", "1234567890123456"].iter().all(|p| !good_phone(p)));
    }
}
