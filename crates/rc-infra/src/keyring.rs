//! Master key. The database holds only ciphertext, so a copy of the database alone reveals no secrets.
//!
//! The file holds `id:key` lines. The first key encrypts new data, the others only open old data:
//! this is how the key is changed without downtime.

use base64::prelude::{BASE64_STANDARD, Engine};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::Rng;
use sha2::Sha256;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("key file: {0}")]
    Io(#[from] std::io::Error),
    #[error("key file is corrupted")]
    Malformed,
    #[error("no key '{0}': the secret was encrypted with a different master key")]
    Unknown(String),
    #[error("decryption failed: the data was altered or the key is wrong")]
    Broken,
}

pub struct Sealed {
    pub key_id: String,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

type Keys = Arc<Vec<(String, [u8; 32])>>;
pub struct Keyring {
    keys: RwLock<Keys>,
    /// Where to look for a key that has appeared after the start.
    path: Option<PathBuf>,
}

impl Keyring {
    pub fn generate() -> Self {
        Keyring { keys: RwLock::new(vec![new_key()].into()), path: None }
    }
    fn keys(&self) -> Keys {
        self.keys.read().expect("keyring").clone()
    }
    /// Another process may have changed the master key while this one was running.
    fn reload(&self) -> Result<Keys, KeyError> {
        if let Some(path) = &self.path {
            *self.keys.write().expect("keyring") = parse(&std::fs::read_to_string(path)?)?;
        }
        Ok(self.keys())
    }

    /// Reads the file or creates a new one. The second return value says whether it was just created.
    pub fn load_or_create(path: &Path) -> Result<(Self, bool), KeyError> {
        let ring = |keys| Keyring { keys: RwLock::new(keys), path: Some(path.into()) };
        match std::fs::read_to_string(path) {
            Ok(text) => Ok((ring(parse(&text)?), false)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let new: Keys = vec![new_key()].into();
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                // If a second process starts at the same time, only one key wins. The file appears under
                // its name already complete, so nobody can read half of it.
                let draft = path.with_extension(format!("{:016x}", rand::random::<u64>()));
                write_private(&draft, &serialize(&new))?;
                let linked = std::fs::hard_link(&draft, path);
                std::fs::remove_file(&draft)?;
                match linked {
                    Ok(()) => Ok((ring(new), true)),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok((ring(parse(&std::fs::read_to_string(path)?)?), false)),
                    Err(e) => Err(e.into()),
                }
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Puts a new key first and saves the file. The old ones stay until everything is re-encrypted.
    pub fn rotate(&self, path: &Path) -> Result<(), KeyError> {
        let mut keys = self.keys().to_vec();
        keys.insert(0, new_key());
        self.save(path, keys)
    }
    /// Keeps only the current key: for when nothing is encrypted with the old ones anymore.
    pub fn drop_old(&self, path: &Path) -> Result<(), KeyError> {
        self.save(path, self.keys()[..1].to_vec())
    }
    fn save(&self, path: &Path, keys: Vec<(String, [u8; 32])>) -> Result<(), KeyError> {
        let tmp = path.with_extension("tmp");
        write_private(&tmp, &serialize(&keys))?;
        std::fs::rename(tmp, path)?;
        *self.keys.write().expect("keyring") = keys.into();
        Ok(())
    }

    pub fn current_id(&self) -> String {
        self.keys()[0].0.clone()
    }

    /// `place` is where the secret is stored. Ciphertext moved to another place will not open.
    pub fn seal(&self, place: &str, plain: &[u8]) -> Sealed {
        let keys = self.keys();
        let (id, key) = &keys[0];
        let mut nonce = [0u8; 24];
        rand::rng().fill_bytes(&mut nonce);
        let ciphertext = XChaCha20Poly1305::new(key.into())
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: place.as_bytes() })
            .expect("in-memory encryption cannot fail");
        Sealed { key_id: id.clone(), nonce: nonce.to_vec(), ciphertext }
    }
    pub fn open(&self, place: &str, sealed: &Sealed) -> Result<Vec<u8>, KeyError> {
        let find = |keys: Keys| keys.iter().find(|k| k.0 == sealed.key_id).map(|k| k.1);
        let key = match find(self.keys()) {
            Some(k) => k,
            None => find(self.reload()?).ok_or_else(|| KeyError::Unknown(sealed.key_id.clone()))?,
        };
        if sealed.nonce.len() != 24 {
            return Err(KeyError::Broken);
        }
        XChaCha20Poly1305::new((&key).into())
            .decrypt(XNonce::from_slice(&sealed.nonce), Payload { msg: &sealed.ciphertext, aad: place.as_bytes() })
            .map_err(|_| KeyError::Broken)
    }

    /// The same as a single byte string: `id length | id | nonce | ciphertext`.
    pub fn seal_blob(&self, place: &str, plain: &[u8]) -> Vec<u8> {
        let s = self.seal(place, plain);
        [&[s.key_id.len() as u8][..], s.key_id.as_bytes(), &s.nonce, &s.ciphertext].concat()
    }
    pub fn open_blob(&self, place: &str, blob: &[u8]) -> Result<Vec<u8>, KeyError> {
        let id_len = usize::from(*blob.first().ok_or(KeyError::Broken)?);
        let rest = &blob[1..];
        if rest.len() < id_len + 24 {
            return Err(KeyError::Broken);
        }
        let key_id = String::from_utf8(rest[..id_len].to_vec()).map_err(|_| KeyError::Broken)?;
        self.open(place, &Sealed { key_id, nonce: rest[id_len..id_len + 24].to_vec(), ciphertext: rest[id_len + 24..].to_vec() })
    }

    /// Separate keys for separate purposes: backups, signed links. One for each key in the ring.
    pub fn derive(&self, purpose: &str) -> Vec<(String, [u8; 32])> {
        let derived = |(id, key): &(String, [u8; 32])| {
            let mut out = [0u8; 32];
            Hkdf::<Sha256>::new(None, key).expand(purpose.as_bytes(), &mut out).expect("32 bytes is a valid length");
            (id.clone(), out)
        };
        self.keys().iter().map(derived).collect()
    }
    pub fn sign(&self, purpose: &str, message: &str) -> [u8; 32] {
        mac(&self.derive(purpose)[0].1, message).finalize().into_bytes().into()
    }
    pub fn verify(&self, purpose: &str, message: &str, signature: &[u8]) -> bool {
        self.derive(purpose).iter().any(|(_, key)| mac(key, message).verify_slice(signature).is_ok())
    }
}

/// Never empty.
fn parse(text: &str) -> Result<Keys, KeyError> {
    let keys: Option<Vec<_>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (id, key) = l.trim().split_once(':')?;
            Some((id.to_string(), BASE64_STANDARD.decode(key).ok()?.try_into().ok()?))
        })
        .collect();
    keys.filter(|k| !k.is_empty()).map(Arc::new).ok_or(KeyError::Malformed)
}
fn serialize(keys: &[(String, [u8; 32])]) -> String {
    keys.iter().map(|(id, k)| format!("{id}:{}\n", BASE64_STANDARD.encode(k))).collect()
}

fn mac(key: &[u8; 32], message: &str) -> Hmac<Sha256> {
    <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(key).expect("HMAC accepts a key of any length").chain_update(message)
}

fn new_key() -> (String, [u8; 32]) {
    let mut key = [0u8; 32];
    rand::rng().fill_bytes(&mut key);
    (format!("k{:08x}", rand::rng().next_u32()), key)
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_opens_only_in_its_place() {
        let ring = Keyring::generate();
        let blob = ring.seal_blob("module.acme|api_key", b"token");
        assert_eq!(ring.open_blob("module.acme|api_key", &blob).unwrap(), b"token");
        assert!(matches!(ring.open_blob("module.evil|api_key", &blob), Err(KeyError::Broken)));
        assert!(matches!(Keyring::generate().open_blob("module.acme|api_key", &blob), Err(KeyError::Unknown(_))));
        for cut in 0..blob.len() {
            assert!(ring.open_blob("module.acme|api_key", &blob[..cut]).is_err(), "truncated to {cut}");
        }
    }

    #[test]
    fn processes_starting_together_agree_on_one_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("master.key");
        let ids: Vec<String> = std::thread::scope(|s| {
            let all: Vec<_> = (0..16).map(|_| s.spawn(|| Keyring::load_or_create(&path).unwrap().0.current_id())).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(ids.iter().all(|i| *i == ids[0]), "{ids:?}");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no drafts are left");
    }

    #[test]
    fn rotation_keeps_old_secrets_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/master.key");
        let (ring, created) = Keyring::load_or_create(&path).unwrap();
        assert!(created);
        let old = ring.seal_blob("p", b"1");
        let link = ring.sign("files", "a.pdf");
        // A server that keeps running meets a secret sealed with a key it has not seen.
        let server = Keyring::load_or_create(&path).unwrap().0;
        ring.rotate(&path).unwrap();
        assert_eq!(server.open_blob("p", &ring.seal_blob("p", b"2")).unwrap(), b"2");
        assert_eq!(server.open_blob("p", &old).unwrap(), b"1");
        let (again, created) = Keyring::load_or_create(&path).unwrap();
        assert!(!created);
        assert_eq!(again.open_blob("p", &old).unwrap(), b"1");
        assert!(again.verify("files", "a.pdf", &link) && !again.verify("files", "b.pdf", &link) && !again.verify("other", "a.pdf", &link));
        ring.drop_old(&path).unwrap();
        assert!(Keyring::load_or_create(&path).unwrap().0.open_blob("p", &old).is_err());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
    }
}
