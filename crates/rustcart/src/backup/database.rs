//! Dumping, restoring and comparing tables.

use crate::Result;
use futures::TryStreamExt;
use rc_infra::Config;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::path::Path;

pub type Tables = BTreeMap<String, TableSum>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableSum {
    pub rows: u64,
    /// Sum of hashes of all rows: does not depend on their order.
    hash: String,
}

/// Rows and hashes of all tables of a schema.
///
/// `COPY` gives out stored values and nothing else. `SELECT` would also calculate virtual columns, and in a
/// schema of a module that means running expressions of its author with the rights of the core.
pub async fn sums(db: &mut PgConnection, schema: &str) -> Result<Tables> {
    // The text of a row must not depend on who is asking.
    sqlx::raw_sql(
        "set timezone = 'UTC'; set datestyle = 'ISO, YMD'; set intervalstyle = 'postgres'; set extra_float_digits = 3; set bytea_output = 'hex'",
    )
    .execute(&mut *db)
    .await?;
    let names: Vec<(String, String)> = sqlx::query_as(
        "select c.relname::text, format('%I.%I', n.nspname, c.relname) from pg_class c join pg_namespace n on n.oid = c.relnamespace
         where n.nspname = $1 and c.relkind = 'r' order by 1",
    )
    .bind(schema)
    .fetch_all(&mut *db)
    .await?;
    let mut out = Tables::new();
    for (name, full) in names {
        // Changes while the backup itself is running.
        if full == "public.backup_run" {
            continue;
        }
        let mut sum = RowSum::default();
        let mut rows = db.copy_out_raw(&format!("copy {full} to stdout")).await?;
        while let Some(chunk) = rows.try_next().await? {
            sum.add(&chunk);
        }
        drop(rows);
        out.insert(name, TableSum { rows: sum.rows, hash: format!("{:032x}", sum.hash) });
    }
    Ok(out)
}

#[derive(Default)]
struct RowSum {
    rows: u64,
    hash: u128,
    /// The beginning of a row whose end has not come yet.
    rest: Vec<u8>,
}
impl RowSum {
    /// Rows end with a line break; a line break inside of a value is written as `\n`.
    fn add(&mut self, mut chunk: &[u8]) {
        while let Some(end) = chunk.iter().position(|b| *b == b'\n') {
            let mut h = Sha256::new();
            h.update(&self.rest);
            h.update(&chunk[..end]);
            self.rest.clear();
            self.hash = self.hash.wrapping_add(u128::from_be_bytes(h.finalize()[..16].try_into().expect("16 bytes")));
            self.rows += 1;
            chunk = &chunk[end + 1..];
        }
        self.rest.extend_from_slice(chunk);
    }
}

pub fn compare(saved: &Tables, restored: &Tables) -> Result {
    let differ: Vec<&String> = saved.iter().filter(|(t, s)| restored.get(*t) != Some(s)).map(|(t, _)| t).collect();
    if differ.is_empty() && saved.len() == restored.len() {
        return Ok(());
    }
    Err(format!("restored tables differ from the saved ones: {differ:?}").into())
}

/// Whose rights a PostgreSQL tool works with, and where.
#[derive(Clone)]
pub struct Login {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: Option<String>,
}
impl Login {
    pub fn core(config: &Config, database: &str) -> Result<Self> {
        let d = &config.database;
        let password = match &d.password_file {
            Some(f) => Some(std::fs::read_to_string(f)?.trim().to_string()),
            None => d.password.clone(),
        };
        Ok(Login { host: d.host.clone(), port: d.port, database: database.into(), user: d.user.clone(), password })
    }
}

async fn tool(name: &str, login: Option<&Login>, args: &[&str]) -> Result<String> {
    let mut c = tokio::process::Command::new(name);
    if let Some(l) = login {
        c.args(["--host", &l.host, "--port", &l.port.to_string(), "--username", &l.user, "--dbname", &l.database, "--no-password"]);
        // Through the environment: arguments are visible to everybody.
        if let Some(p) = &l.password {
            c.env("PGPASSWORD", p);
        }
    }
    let out = c
        .args(args)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("cannot run {name}: {e}. Install the PostgreSQL client of the server's version"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(format!("{name}: {}", String::from_utf8_lossy(&out.stderr).trim()).into())
}

/// `schema = None` dumps the shop without schemas of modules.
pub async fn dump(config: &Config, snapshot: &str, schema: Option<&str>, to: &Path) -> Result {
    let what = match schema {
        None => "--exclude-schema=mod_*".into(),
        Some(s) => format!("--schema={s}"),
    };
    let args = [
        "--format=custom",
        "--no-owner",
        "--no-privileges",
        "--no-large-objects",
        "--lock-wait-timeout=60s",
        &what,
        "--snapshot",
        snapshot,
        "--file",
        &to.to_string_lossy(),
    ];
    tool("pg_dump", Some(&Login::core(config, &config.database.name)?), &args).await.map(|_| ())
}

/// In one transaction: everything or nothing.
pub async fn restore_dump(login: &Login, schema: Option<&str>, from: &Path) -> Result {
    let file = from.to_string_lossy();
    let mut args = vec!["--no-owner", "--no-privileges", "--exit-on-error", "--single-transaction"];
    // The schema itself has been created together with its user.
    let list = from.with_extension("list");
    let list_name = list.to_string_lossy();
    match schema {
        Some(s) => args.extend(["--schema", s]),
        None => {
            // A cast belongs to no schema, so a cast between types of a module gets into the dump of the shop.
            // The shop has none of its own.
            let all = tool("pg_restore", None, &["--list", &file]).await?;
            let ours: Vec<&str> = all.lines().filter(|l| !is_cast(l)).collect();
            std::fs::write(&list, ours.join("\n"))?;
            args.extend(["--use-list", &list_name]);
        }
    }
    args.push(&file);
    tool("pg_restore", Some(login), &args).await.map(|_| ())
}
/// Lines look like `215; 2605 16402 CAST - CAST (a AS b) owner`.
fn is_cast(line: &str) -> bool {
    let kind = line.splitn(4, ' ').nth(3).unwrap_or_default();
    !line.starts_with(';') && (kind.starts_with("CAST ") || kind.starts_with("COMMENT - CAST "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sum_depends_on_rows_but_not_on_their_order_or_pieces() {
        let sum = |chunks: &[&str]| {
            let mut s = RowSum::default();
            chunks.iter().for_each(|c| s.add(c.as_bytes()));
            (s.rows, s.hash)
        };
        assert_eq!(sum(&["a\tb\nc\td\n"]), sum(&["c\t", "d\na\tb", "\n"]));
        assert_ne!(sum(&["a\tb\n"]), sum(&["a\tc\n"]));
        assert_eq!(sum(&["a\na\n"]).0, 2);
        assert_ne!(sum(&["a\na\n"]).1, 0, "equal rows do not cancel each other out");
    }

    #[test]
    fn casts_are_recognised() {
        assert!(is_cast("215; 2605 16402 CAST - CAST (mod_x.a AS mod_x.b) rustcart"));
        assert!(is_cast("216; 0 0 COMMENT - CAST (mod_x.a AS mod_x.b) rustcart"));
        assert!(!is_cast("217; 1259 16403 TABLE public CAST rustcart"));
        assert!(!is_cast("; CAST something"));
    }
}
