//! `.rcm`: a zip with the manifest, the component, migrations, translations and a signature.

use crate::manifest::Manifest;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;

pub const MAX_PACKAGE: usize = 64 << 20;
const MAX_UNPACKED: u64 = 128 << 20;
const MAX_FILES: usize = 2_000;
const SIGNATURE: &str = "signature";

pub struct Package {
    pub manifest: Manifest,
    pub wasm: Vec<u8>,
    pub settings_schema: Option<Value>,
    /// Name and SQL, in order.
    pub migrations: Vec<(String, String)>,
    /// Language and Fluent source.
    pub locales: BTreeMap<String, String>,
    pub sha256: [u8; 32],
    /// Key of the publisher, if the signature is right.
    pub signed_by: Option<[u8; 32]>,
}

impl Package {
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_PACKAGE {
            return Err(format!("the package is larger than {} MB", MAX_PACKAGE >> 20));
        }
        let mut files = unpack(bytes)?;
        let signed_by = match files.remove(SIGNATURE) {
            Some(s) => Some(check_signature(&files, &s)?),
            None => None,
        };
        let mut text =
            |name: &str| files.remove(name).map(|b| String::from_utf8(b).map_err(|_| format!("{name} is not UTF-8"))).transpose();
        let manifest = Manifest::parse(&text("module.toml")?.ok_or("no module.toml")?).map_err(|e| format!("module.toml: {e}"))?;
        let settings_schema = text("settings.schema.json")?
            .map(|s| serde_json::from_str(&s).map_err(|e| format!("settings.schema.json: {e}")))
            .transpose()?;
        if let Some(s) = &settings_schema {
            settings_validator(s)?;
            check_secrets(s)?;
        }
        let wasm = files.remove("module.wasm").ok_or("no module.wasm")?;
        // Only portable code: ready machine code would go around all isolation.
        if wasmtime::Engine::detect_precompiled(&wasm).is_some() {
            return Err("module.wasm contains machine code".into());
        }
        let folder = |dir: &str, ext: &str| -> Result<Vec<(String, String)>, String> {
            files
                .iter()
                .filter_map(|(n, b)| Some((n.strip_prefix(dir)?.strip_suffix(ext)?.to_string(), b)))
                .map(|(n, b)| Ok((n, String::from_utf8(b.clone()).map_err(|_| format!("{dir} contains a file that is not UTF-8"))?)))
                .collect()
        };
        let migrations = folder("migrations/", ".sql")?;
        if !migrations.is_empty() && !manifest.permissions.db {
            return Err("migrations need permissions.db".into());
        }
        Ok(Package {
            locales: folder("locales/", ".ftl")?.into_iter().collect(),
            manifest,
            wasm,
            settings_schema,
            migrations,
            sha256: Sha256::digest(bytes).into(),
            signed_by,
        })
    }
}

pub fn is_secret(property: &Value) -> bool {
    property["x-secret"] == Value::Bool(true)
}
/// Only whole settings are encrypted. A mark deeper inside would promise what does not happen.
fn check_secrets(schema: &Value) -> Result<(), String> {
    fn marked(v: &Value) -> bool {
        match v {
            Value::Object(o) => o.contains_key("x-secret") || o.values().any(marked),
            Value::Array(a) => a.iter().any(marked),
            _ => false,
        }
    }
    for (name, p) in schema["properties"].as_object().into_iter().flatten() {
        let deeper = p.as_object().is_some_and(|o| o.values().any(marked));
        if deeper || (is_secret(p) && p["type"] != "string") {
            return Err(format!("settings.schema.json: {name}: x-secret is for strings at the top level only"));
        }
    }
    Ok(())
}

pub fn settings_validator(schema: &Value) -> Result<jsonschema::Validator, String> {
    // The linear-time engine: a pattern from a module must not be able to hang the server.
    jsonschema::options()
        .with_pattern_options(jsonschema::PatternOptions::regex())
        .build(schema)
        .map_err(|e| format!("settings.schema.json: {e}"))
}

/// Reads everything into memory. The declared sizes are not trusted: reading stops at the limit.
fn unpack(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a module package: {e}"))?;
    if zip.len() > MAX_FILES {
        return Err(format!("more than {MAX_FILES} files in the package"));
    }
    let mut out = BTreeMap::new();
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        let ok = !f.is_symlink()
            && name.len() <= 200
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            && name.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
        if !ok {
            return Err(format!("bad file name in the package: {name:?}"));
        }
        let mut data = Vec::new();
        f.take(left + 1).read_to_end(&mut data).map_err(|e| format!("{name}: {e}"))?;
        left = left.checked_sub(data.len() as u64).ok_or(format!("the package unpacks to more than {} MB", MAX_UNPACKED >> 20))?;
        if out.insert(name.clone(), data).is_some() {
            return Err(format!("{name} is in the package twice"));
        }
    }
    Ok(out)
}

/// What is signed: names and hashes of all files, sorted. Repacking the zip does not break the signature,
/// adding or changing a file does.
fn digest(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut text = b"rustcart-module-v1\n".to_vec();
    for (name, data) in files {
        text.extend_from_slice(format!("{} {name}\n", hex::encode(Sha256::digest(data))).as_bytes());
    }
    text
}
fn check_signature(files: &BTreeMap<String, Vec<u8>>, raw: &[u8]) -> Result<[u8; 32], String> {
    let bad = || "the signature of the package is wrong".to_string();
    let (key, sig): (&[u8; 32], &[u8; 64]) =
        (raw.get(..32).and_then(|k| k.try_into().ok()).ok_or_else(bad)?, raw.get(32..).and_then(|s| s.try_into().ok()).ok_or_else(bad)?);
    let v = VerifyingKey::from_bytes(key).map_err(|_| bad())?;
    v.verify_strict(&digest(files), &Signature::from_bytes(sig)).map_err(|_| bad())?;
    Ok(*key)
}

/// Builds a package from files, optionally signing it with the publisher's key.
pub fn pack(files: &BTreeMap<String, Vec<u8>>, key: Option<&[u8; 32]>) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    // A fixed date, so that the same files give the same package.
    let options = SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    let mut add = |name: &str, data: &[u8]| -> Result<(), String> {
        z.start_file(name, options).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())
    };
    for (name, data) in files {
        add(name, data)?;
    }
    if let Some(k) = key {
        let k = SigningKey::from_bytes(k);
        add(SIGNATURE, &[&k.verifying_key().to_bytes()[..], &k.sign(&digest(files)).to_bytes()].concat())?;
    }
    let bytes = z.finish().map_err(|e| e.to_string())?.into_inner();
    // Whoever packs learns about mistakes right away, not the owner of a shop later.
    Package::open(&bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> BTreeMap<String, Vec<u8>> {
        let mut f = BTreeMap::new();
        f.insert(
            "module.toml".into(),
            b"id = 'acme.x'\nversion = '1.0.0'\napi = '0.2'\nname = { en = 'X' }\n[permissions]\ndb = true".to_vec(),
        );
        f.insert("module.wasm".into(), b"\0asm".to_vec());
        f.insert("migrations/0002_b.sql".into(), b"select 2".to_vec());
        f.insert("migrations/0001_a.sql".into(), b"select 1".to_vec());
        f
    }
    fn raw(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in entries {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn signature_covers_every_file() {
        let key = [7u8; 32];
        let good = pack(&files(), Some(&key)).unwrap();
        let p = Package::open(&good).unwrap();
        assert_eq!(p.signed_by, Some(SigningKey::from_bytes(&key).verifying_key().to_bytes()));
        assert_eq!(p.migrations.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["0001_a", "0002_b"]);
        assert_eq!(pack(&files(), Some(&key)).unwrap(), good, "reproducible");

        let mut entries = unpack(&good).unwrap();
        let rebuilt = |e: &BTreeMap<String, Vec<u8>>| raw(&e.iter().map(|(n, d)| (n.as_str(), &d[..])).collect::<Vec<_>>());
        assert!(Package::open(&rebuilt(&entries)).unwrap().signed_by.is_some());
        entries.insert("migrations/0003_evil.sql".into(), b"drop".to_vec());
        assert!(Package::open(&rebuilt(&entries)).err().unwrap().contains("signature"));
        entries.remove("migrations/0003_evil.sql");
        entries.insert("module.wasm".into(), b"\0asm2".to_vec());
        assert!(Package::open(&rebuilt(&entries)).err().unwrap().contains("signature"));
    }

    #[test]
    fn refuses_dangerous_archives() {
        for name in ["../evil", "/etc/passwd", "a/../../b", "a\\b", "a//b", "нова.sql", "a b"] {
            assert!(Package::open(&raw(&[(name, b"x")])).err().unwrap().contains("bad file name"), "{name}");
        }
        assert!(Package::open(b"not a zip").is_err());
        let zeros = vec![0u8; 140 << 20];
        let bomb = raw(&[("module.wasm", &zeros)]);
        assert!(bomb.len() < 1 << 20, "a bomb is small until it is opened");
        assert!(Package::open(&bomb).err().unwrap().contains("unpacks to more"));
        for cut in (0..200).step_by(7) {
            let good = pack(&files(), None).unwrap();
            assert!(Package::open(&good[..good.len() - 1 - cut]).is_err());
        }
    }
}
