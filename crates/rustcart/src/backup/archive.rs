//! The file of a backup: a tar inside of the encryption.

use super::database::Tables;
use crate::crypt::{Opener, Sealer};
use crate::{Result, VERSION};
use rc_app::Time;
use rc_infra::{Files, Keyring};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;
use tempfile::TempDir;

const FORMAT: u32 = 1;
pub const CORE: &str = "database.dump";
pub fn module(i: usize) -> String {
    format!("modules/{i}.dump")
}
pub fn file(i: usize) -> String {
    format!("files/{i}")
}
fn of_theme(i: usize) -> String {
    format!("themes/{i}")
}

#[derive(Serialize, Deserialize)]
pub struct Contents {
    format: u32,
    version: String,
    pub created_at: Time,
    pub tables: Tables,
    pub modules: Vec<SavedModule>,
    pub files: BTreeMap<String, FileSum>,
    /// Files of themes by their paths, `sea/pages/home.html`. Older copies do not have them.
    #[serde(default)]
    pub themes: BTreeMap<String, FileSum>,
}
#[derive(Serialize, Deserialize)]
pub struct SavedModule {
    pub id: String,
    pub schema: String,
    pub tables: Tables,
    /// Why the tables are not in the backup.
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct FileSum {
    bytes: u64,
    sha256: String,
}
impl Contents {
    pub fn new(tables: Tables, modules: Vec<SavedModule>, files: BTreeMap<String, FileSum>, themes: BTreeMap<String, FileSum>) -> Self {
        Contents { format: FORMAT, version: VERSION.into(), created_at: Time::now(), tables, modules, files, themes }
    }
}

/// Copies all files of the shop into the working folder.
pub async fn fetch_files(files: &Files, work: &Path) -> Result<BTreeMap<String, FileSum>> {
    use futures::TryStreamExt;
    std::fs::create_dir(work.join("files"))?;
    let mut out = BTreeMap::new();
    // Small copies of pictures are made again when somebody asks for them.
    let all = files.list().await?.into_iter().filter(|f| !f.0.starts_with(rc_app::thumbnail::FOLDER));
    for (i, (key, bytes)) in all.enumerate() {
        let (_, mut stream) = files.stream(&key).await?;
        let (mut to, mut hash) = (BufWriter::new(File::create(work.join(file(i)))?), Sha256::new());
        while let Some(b) = stream.try_next().await? {
            hash.update(&b);
            to.write_all(&b)?;
        }
        to.flush()?;
        out.insert(key, FileSum { bytes, sha256: hex::encode(hash.finalize()) });
    }
    Ok(out)
}

/// Without them the restored shop would silently look like the standard one. What a designer keeps in the folder
/// besides the theme itself is not taken.
pub fn fetch_themes(root: &Path, work: &Path) -> Result<BTreeMap<String, FileSum>> {
    std::fs::create_dir(work.join("themes"))?;
    let mut all = BTreeMap::new();
    for code in rc_theme::folders(root) {
        match rc_theme::files::read(&root.join(&code)) {
            Ok(files) => all.extend(files.into_iter().map(|(path, data)| (format!("{code}/{path}"), data))),
            Err(e) => tracing::error!(theme = code, error = %e, "a theme is not in the backup"),
        }
    }
    let mut out = BTreeMap::new();
    for (i, (path, data)) in all.into_iter().enumerate() {
        std::fs::write(work.join(of_theme(i)), &data)?;
        out.insert(path, FileSum { bytes: data.len() as u64, sha256: hex::encode(Sha256::digest(&data)) });
    }
    Ok(out)
}
/// A theme that is already there is left as it is: nobody knows which of the two is newer.
pub fn put_themes(contents: &Contents, work: &Path, root: &Path) -> Result {
    let there = rc_theme::folders(root);
    for (i, path) in contents.themes.keys().enumerate() {
        let Some((code, inside)) = path.split_once('/') else { continue };
        if !rc_theme::good_code(code) || !rc_theme::files::allowed(inside) || there.iter().any(|t| t == code) {
            tracing::warn!(file = path, "not restored: there is a theme with this name already");
            continue;
        }
        let to = root.join(code).join(inside);
        std::fs::create_dir_all(to.parent().unwrap_or(root))?;
        std::fs::copy(work.join(of_theme(i)), to)?;
    }
    Ok(())
}

/// The file appears under its name only when it is complete.
pub fn pack(work: TempDir, contents: &Contents, ring: &Keyring, to: &Path) -> Result {
    let draft = work.path().join("ready");
    let mut tar = tar::Builder::new(Sealer::new(BufWriter::new(File::create(&draft)?), ring)?);
    let list = serde_json::to_vec_pretty(contents)?;
    let mut h = tar::Header::new_gnu();
    h.set_size(list.len() as u64);
    h.set_mode(0o600);
    tar.append_data(&mut h, "contents.json", &list[..])?;
    let modules = contents.modules.iter().enumerate().filter(|(_, m)| m.error.is_none()).map(|(i, _)| module(i));
    let files = (0..contents.files.len()).map(file).chain((0..contents.themes.len()).map(of_theme));
    for name in std::iter::once(CORE.to_string()).chain(modules).chain(files) {
        tar.append_path_with_name(work.path().join(&name), &name)?;
    }
    tar.into_inner()?.finish()?.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(std::fs::rename(&draft, to)?)
}

/// Decrypts into a temporary folder and checks files.
pub fn unpack(dir: &Path, ring: &Keyring, from: &Path) -> Result<(TempDir, Contents)> {
    std::fs::create_dir_all(dir)?;
    let work = tempfile::Builder::new().prefix(".opening-").tempdir_in(dir)?;
    let input = File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let mut tar = tar::Archive::new(Opener::new(BufReader::new(input), ring)?);
    // unpack refuses to write outside of the folder. Its own message hides the cause, which is ours.
    tar.unpack(work.path()).map_err(|e| {
        let mut cause: &dyn std::error::Error = &e;
        while let Some(next) = cause.source() {
            cause = next;
        }
        cause.to_string()
    })?;
    // Reading to the very end notices a cut-off tail that tar itself does not care about.
    std::io::copy(&mut tar.into_inner(), &mut std::io::sink())?;
    let contents: Contents = serde_json::from_slice(&std::fs::read(work.path().join("contents.json"))?)?;
    if contents.format != FORMAT {
        return Err(format!("the backup is made by another RustCart, {}", contents.version).into());
    }
    let files = contents.files.iter().enumerate().map(|(i, f)| (file(i), f));
    let themes = contents.themes.iter().enumerate().map(|(i, f)| (of_theme(i), f));
    for (name, (key, sum)) in files.chain(themes) {
        if hash_file(&work.path().join(name))? != sum.sha256 {
            return Err(format!("file {key} in the backup is damaged").into());
        }
    }
    Ok((work, contents))
}
fn hash_file(path: &Path) -> Result<String> {
    let (mut f, mut hash, mut buf) = (File::open(path)?, Sha256::new(), vec![0u8; 1 << 16]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(hex::encode(hash.finalize())),
            n => hash.update(&buf[..n]),
        }
    }
}
