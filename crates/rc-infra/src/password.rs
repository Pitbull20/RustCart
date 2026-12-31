//! Passwords. The hash is deliberately slow, so it is computed off the server threads, only a few at a time:
//! otherwise a dozen login attempts would bring the store to a halt.

use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use argon2::{Algorithm, Argon2, Params, Version};
use std::sync::{Arc, LazyLock};
use tokio::sync::Semaphore;

static SLOTS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)))));
/// A hash nobody knows: we spend the same amount of time on a user that does not exist.
static NOBODY: LazyLock<String> = LazyLock::new(|| hash_now(&format!("{:032x}", rand::random::<u128>())));

fn argon() -> Argon2<'static> {
    // OWASP: Argon2id, 19 MB, 2 passes.
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(19 * 1024, 2, 1, None).expect("constant parameters"))
}
fn hash_now(password: &str) -> String {
    argon().hash_password(password.as_bytes()).expect("password hash").to_string()
}

/// The slot travels with the work: a dropped request does not stop a thread that is already hashing,
/// so freeing the slot early would let anybody exceed the limit by hanging up.
async fn slowly<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let slot = SLOTS.clone().acquire_owned().await.expect("never closed");
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        work()
    })
    .await
    .expect("hashing thread")
}

pub async fn hash(password: String) -> String {
    slowly(move || hash_now(&password)).await
}

/// `stored = None` means no such user, or a user without a password. The response time is the same.
pub async fn verify(password: String, stored: Option<String>) -> bool {
    slowly(move || {
        let known = stored.is_some();
        let stored = stored.unwrap_or_else(|| NOBODY.clone());
        let ok = PasswordHash::new(&stored).is_ok_and(|h| argon().verify_password(password.as_bytes(), &h).is_ok());
        ok && known
    })
    .await
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn verifies() {
        let h = super::hash("correct horse".into()).await;
        assert!(h.starts_with("$argon2id$"));
        assert!(super::verify("correct horse".into(), Some(h.clone())).await);
        assert!(!super::verify("wrong".into(), Some(h)).await);
        assert!(!super::verify("wrong".into(), None).await);
        assert!(!super::verify("x".into(), Some("not a hash".into())).await);
    }
}
