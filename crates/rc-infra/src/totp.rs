//! One-time codes from an authenticator app (RFC 6238): SHA-1, 6 digits, 30 seconds. Half of the apps
//! do not understand any other settings.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

const STEP: i64 = 30;

fn code(secret: &[u8], step: i64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("HMAC accepts a key of any length");
    mac.update(&step.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let at = usize::from(h[19] & 0xf);
    (u32::from_be_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]) & 0x7fff_ffff) % 1_000_000
}

/// The time step the code matches, or `None`. Adjacent steps are allowed because clocks drift,
/// but a step already used before is not accepted: an intercepted code will not work a second time.
pub fn check(secret: &[u8], given: &str, unix: i64, last_used: Option<i64>) -> Option<i64> {
    let given: u32 = (given.len() == 6 && given.bytes().all(|b| b.is_ascii_digit())).then(|| given.parse().ok())??;
    let now = unix.div_euclid(STEP);
    (now - 1..=now + 1).find(|s| last_used.is_none_or(|l| *s > l) && code(secret, *s) == given)
}

pub fn current(secret: &[u8], unix: i64) -> String {
    format!("{:06}", code(secret, unix.div_euclid(STEP)))
}

/// Base32 without padding: this is how authenticator apps expect the secret.
pub fn base32(bytes: &[u8]) -> String {
    const ABC: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0);
    for b in bytes {
        buf = (buf << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ABC[(buf >> bits) as usize & 31]));
        }
    }
    if bits > 0 {
        out.push(char::from(ABC[(buf << (5 - bits)) as usize & 31]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rfc_6238_and_refuses_reuse() {
        let secret = b"12345678901234567890";
        for (t, want) in [(59, "287082"), (1111111109, "081804"), (1234567890, "005924"), (20000000000, "353130")] {
            assert_eq!(current(secret, t), want);
        }
        let step = check(secret, "287082", 59 + 30, None).unwrap();
        assert_eq!(step, 1);
        assert_eq!(check(secret, "287082", 59, Some(step)), None, "the same code a second time");
        assert_eq!(check(secret, "287082", 59 + 61, None), None, "expired");
        for bad in ["", "28708", "2870820", "28708a", "+87082", "２８７０８２"] {
            assert_eq!(check(secret, bad, 59, None), None);
        }
    }
    #[test]
    fn base32_matches_rfc_4648() {
        for (a, b) in [("f", "MY"), ("fo", "MZXQ"), ("foobar", "MZXW6YTBOI")] {
            assert_eq!(base32(a.as_bytes()), b);
        }
    }
}
