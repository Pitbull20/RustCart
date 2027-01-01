//! Whether a message has really come from Stripe.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// The header is `t=…,v1=…[,v1=…]`: there are two of `v1` while the owner changes the secret, and one that fits is enough.
/// `v0` is for tests of Stripe itself and proves nothing.
///
/// Stripe advises to refuse what is older than five minutes, so that nobody repeats a message they have overheard. Here
/// that would be wrong: the shop keeps messages first, and a module that has been switched off for a day gets them a day
/// later. And it is not needed: a message only tells where to look, and the news itself is asked of Stripe anew.
pub fn genuine(secret: &str, header: &str, body: &[u8]) -> bool {
    let parts = || header.split(',').filter_map(|p| p.trim().split_once('='));
    let Some((_, time)) = parts().find(|(k, _)| *k == "t") else { return false };
    parts().filter(|(k, _)| *k == "v1").any(|(_, said)| {
        let (Ok(said), Ok(mut mac)) = (hex::decode(said), Hmac::<Sha256>::new_from_slice(secret.as_bytes())) else { return false };
        mac.update(time.as_bytes());
        mac.update(b".");
        mac.update(body);
        // Takes the same time for any wrong answer.
        mac.verify_slice(&said).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::genuine;

    // Made with `openssl dgst -sha256 -hmac`.
    const SECRET: &str = "whsec_test";
    const BODY: &[u8] = br#"{"id":"evt_1"}"#;
    const GOOD: &str = "c89214b5b5da833daed6f0b8c5bb6bd58cea9022bd80ccc78230f3942d632925";

    #[test]
    fn only_the_real_one_is_believed() {
        assert!(genuine(SECRET, &format!("t=1700000000,v1={GOOD}"), BODY));
        assert!(genuine(SECRET, &format!("t=1700000000,v1={},v1={GOOD},v0=00", "0".repeat(64)), BODY), "one of two is enough");
        for forged in [
            format!("t=1700000001,v1={GOOD}"),
            format!("t=1700000000,v0={GOOD}"),
            format!("t=1700000000,v1={}", &GOOD[..62]),
            format!("v1={GOOD}"),
            "t=1700000000,v1=".into(),
            "t=1700000000".into(),
            String::new(),
        ] {
            assert!(!genuine(SECRET, &forged, BODY), "{forged}");
        }
        assert!(!genuine("whsec_other", &format!("t=1700000000,v1={GOOD}"), BODY));
        assert!(!genuine(SECRET, &format!("t=1700000000,v1={GOOD}"), b"{}"));
    }
}
