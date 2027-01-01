//! Files of one theme: from the program itself, from a folder on the disk, from the admin panel.

use crate::ThemeError;
use rust_embed::RustEmbed;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

/// By the path inside of the theme, with `/` between its parts.
pub type Files = BTreeMap<String, Cow<'static, [u8]>>;

/// A debug build reads the files from the disk every time.
#[derive(RustEmbed)]
#[folder = "../../themes/default/"]
struct Standard;
pub fn standard() -> Files {
    Standard::iter().filter_map(|n| Some((n.to_string(), Standard::get(&n)?.data))).collect()
}

const MOST_FILES: usize = 1000;
const LARGEST: u64 = 5 << 20;
const DEEPEST: usize = 6;
/// What can be written in the admin panel: the rest are not texts.
pub const TEXTS: &[&str] = &["html", "css", "js", "ftl", "svg", "txt", "toml"];
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "avif", "gif", "ico", "woff2"];

const FOLDERS: &[&str] = &["layouts", "pages", "partials", "mail", "modules", "locales", "assets"];

/// Where a file may lie, and what it may be. Everything else in the folder of a theme is not looked at: a designer
/// keeps sources and notes there.
pub fn allowed(path: &str) -> bool {
    let good =
        |part: &str| !part.is_empty() && !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if path.len() > 200 || !path.split('/').all(good) {
        return false;
    }
    if path == "theme.toml" {
        return true;
    }
    let Some((folder, rest)) = path.split_once('/') else { return false };
    let extension = rest.rsplit_once('.').map_or("", |x| x.1);
    match folder {
        "layouts" | "pages" | "partials" | "mail" | "modules" => extension == "html",
        "locales" => extension == "ftl" && !rest.contains('/'),
        "assets" => !rest.contains('/') && extension != "html" && (TEXTS.contains(&extension) || PICTURES.contains(&extension)),
        _ => false,
    }
}

/// The line of a brace in a style that has no pair. Browsers forgive it silently and drop half of the styles.
pub fn unclosed(css: &str) -> Option<usize> {
    let (mut open, mut line) = (Vec::new(), 1);
    let mut rest = css.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '\n' => line += 1,
            '\\' => _ = rest.next(),
            '/' if rest.peek() == Some(&'*') => {
                rest.next();
                let mut last = ' ';
                for c in rest.by_ref() {
                    line += usize::from(c == '\n');
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '"' | '\'' => {
                // A text ends at the end of the line even if nobody has closed it.
                while let Some(x) = rest.next_if(|x| *x != '\n') {
                    match x {
                        '\\' => _ = rest.next(),
                        x if x == c => break,
                        _ => {}
                    }
                }
            }
            '{' => open.push(line),
            '}' if open.pop().is_none() => return Some(line),
            _ => {}
        }
    }
    open.pop()
}

/// The manifest alone, to learn the name of a theme and its parent.
pub fn manifest(root: &Path) -> Result<Vec<u8>, ThemeError> {
    let path = root.join("theme.toml");
    let bad = |e: String| ThemeError::Files(format!("theme.toml: {e}"));
    let meta = path.symlink_metadata().map_err(|e| bad(e.to_string()))?;
    if !meta.is_file() || meta.len() > LARGEST {
        return Err(bad("not a file, or a very large one".into()));
    }
    std::fs::read(&path).map_err(|e| bad(e.to_string()))
}
/// Names, sizes and times of all files. If it is the same, nothing has been changed.
pub fn fingerprint(root: &Path) -> std::io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    for (path, meta) in walk(root)? {
        let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
        hash.update(format!("{path}|{}|{}\n", meta.len(), time.as_nanos()));
    }
    Ok(hash.finalize().into())
}
pub fn read(root: &Path) -> Result<Files, ThemeError> {
    let bad = |e: std::io::Error| ThemeError::Files(e.to_string());
    let mut out = Files::new();
    for (path, meta) in walk(root).map_err(bad)? {
        if meta.len() > LARGEST {
            return Err(ThemeError::Files(format!("{path} is larger than {} MB", LARGEST >> 20)));
        }
        let data = std::fs::read(root.join(&path)).map_err(|e| ThemeError::Files(format!("{path}: {e}")))?;
        out.insert(path, data.into());
    }
    Ok(out)
}
/// Links are not followed: a theme is often somebody else's, and it must not bring along the key of the shop.
fn walk(root: &Path) -> std::io::Result<BTreeMap<String, std::fs::Metadata>> {
    fn inside(dir: &Path, at: &str, depth: usize, out: &mut BTreeMap<String, std::fs::Metadata>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            let path = if at.is_empty() { name } else { format!("{at}/{name}") };
            // Of the thing itself, not of what a link leads to.
            let meta = entry.path().symlink_metadata()?;
            // `node_modules` and `.git` are none of the shop's business, and it looks here every second.
            let ours = match at {
                "" => FOLDERS.contains(&path.as_str()),
                "assets" | "locales" => false,
                _ => !path.ends_with("/node_modules") && !path.contains("/."),
            };
            if meta.is_dir() && ours && depth < DEEPEST {
                inside(&entry.path(), &path, depth + 1, out)?;
            } else if meta.is_file() && allowed(&path) {
                if out.len() >= MOST_FILES {
                    return Err(std::io::Error::other(format!("more than {MOST_FILES} files")));
                }
                out.insert(path, meta);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    inside(root, "", 0, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_of_a_theme_are_taken() {
        for good in [
            "theme.toml",
            "pages/home.html",
            "partials/deep/card.html",
            "modules/acme.reviews/stars.html",
            "locales/pt-BR.ftl",
            "assets/a.woff2",
        ] {
            assert!(allowed(good), "{good}");
        }
        for bad in [
            "",
            "/pages/home.html",
            "../master.key",
            "pages/../../x.html",
            "pages//x.html",
            "pages/.x.html",
            "assets/evil.html",
            "assets/a/b.css",
            "notes.txt",
            "pages/home.js",
            "assets/x",
            "assets/x.exe",
            "pages\\home.html",
            "locales/a/uk.ftl",
            "pages/х.html",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
        for path in standard().keys() {
            assert!(allowed(path), "{path}");
        }
    }

    #[test]
    fn a_folder_is_read_without_what_links_lead_to() {
        let root = std::env::temp_dir().join(format!("theme-{}", std::process::id()));
        std::fs::create_dir_all(root.join("pages")).unwrap();
        std::fs::write(root.join("theme.toml"), "x").unwrap();
        std::fs::write(root.join("pages/home.html"), "one").unwrap();
        std::fs::write(root.join("secret.key"), "x").unwrap();
        for not_ours in ["node_modules/pages", "pages/.git", "pages/node_modules"] {
            std::fs::create_dir_all(root.join(not_ours)).unwrap();
            std::fs::write(root.join(not_ours).join("x.html"), "x").unwrap();
        }
        assert_eq!(manifest(&root).unwrap(), b"x");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret.key"), root.join("pages/leak.html")).unwrap();
            std::fs::create_dir(root.join("other")).unwrap();
            std::os::unix::fs::symlink(root.join("secret.key"), root.join("other/theme.toml")).unwrap();
            assert!(manifest(&root.join("other")).is_err());
        }
        assert_eq!(read(&root).unwrap().keys().collect::<Vec<_>>(), ["pages/home.html", "theme.toml"]);
        let before = fingerprint(&root).unwrap();
        assert_eq!(fingerprint(&root).unwrap(), before);
        std::fs::write(root.join("pages/home.html"), "three").unwrap();
        assert_ne!(fingerprint(&root).unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_lost_brace_is_found() {
        for good in ["", "a{}", "@media (x) {\n a { b: \"}\" }\n}", "/* { */ a { content: '\\'{' }", "a { b: url(x{y) } }"] {
            assert_eq!(unclosed(good), None, "{good}");
        }
        for (bad, line) in [("a {", 1), ("a {}\n}\n", 2), ("a {}\nb {\n c: d;\n", 2), ("/* x\n */ a {", 2), ("a { b: \"x }\n", 1)] {
            assert_eq!(unclosed(bad), Some(line), "{bad}");
        }
    }
}
