//! Configuration: a TOML file with environment variables layered on top.
//! `RUSTCART__DATABASE__HOST=db` overrides `[database] host`. All other settings are in the admin panel.

use ipnetwork::IpNetwork;
use serde::Deserialize;
use sqlx::postgres::PgConnectOptions;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub database: Database,
    #[serde(default = "listen")]
    pub listen: SocketAddr,
    /// The address the admin panel is opened at. The request origin check needs it.
    pub public_url: url::Url,
    /// Files, key, module cache, backups.
    #[serde(default = "data_dir")]
    pub data_dir: PathBuf,
    /// Defaults to `<data_dir>/master.key`; created on first run.
    pub master_key_file: Option<PathBuf>,
    #[serde(default)]
    pub storage: Storage,
    #[serde(default)]
    pub worker: Worker,
    #[serde(default)]
    pub modules: Modules,
    /// Addresses or networks of proxies whose `X-Forwarded-For` can be trusted. Empty means trust no one.
    #[serde(default, deserialize_with = "networks")]
    pub trusted_proxies: Vec<IpNetwork>,
    #[serde(default)]
    pub log: Log,
    #[serde(default)]
    pub telemetry: Telemetry,
}

/// What the shop tells about itself to those who look after it. Everything is off by default.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Telemetry {
    /// Numbers for Prometheus at `http://<address>/metrics`. An address of its own and not a page of the shop: behind
    /// a proxy all visitors look like neighbours, and this one simply is not given to the proxy.
    pub metrics: Option<SocketAddr>,
    /// Where to send traces by OTLP over HTTP: `http://collector:4318`.
    pub traces: Option<url::Url>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Database {
    pub host: String,
    #[serde(default = "pg_port")]
    pub port: u16,
    #[serde(default = "rustcart")]
    pub name: String,
    #[serde(default = "rustcart")]
    pub user: String,
    pub password: Option<String>,
    pub password_file: Option<PathBuf>,
    #[serde(default = "pool")]
    pub max_connections: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Storage {
    /// `<data_dir>/files`
    #[default]
    Local,
    S3 {
        bucket: String,
        region: Option<String>,
        endpoint: Option<String>,
        access_key: Option<String>,
        secret_key: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Worker {
    pub concurrency: usize,
    /// How many seconds a job belongs to a worker. If the worker crashes, another takes the job after that.
    pub lease_seconds: u32,
}
impl Default for Worker {
    fn default() -> Self {
        Worker { concurrency: 8, lease_seconds: 60 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Modules {
    /// Total memory ceiling of one module. Defaults to a quarter of the machine's memory, but at most 512 MB.
    pub memory_mb: Option<usize>,
    /// Disk space for the tables of one module, 1024 MB by default. Above it the module may only read.
    pub tables_mb: Option<u64>,
}
#[allow(clippy::derivable_impls)]
impl Default for Modules {
    fn default() -> Self {
        Modules { memory_mb: None, tables_mb: None }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Log {
    #[default]
    Text,
    Json,
}

/// A list, or one string with commas, which is easier to write in an environment variable.
fn networks<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<IpNetwork>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        List(Vec<String>),
        Text(String),
    }
    let list = match Either::deserialize(d)? {
        Either::List(l) => l,
        Either::Text(t) => t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
    };
    list.iter().map(|s| s.parse().map_err(|e| serde::de::Error::custom(format!("trusted_proxies: {s}: {e}")))).collect()
}

fn listen() -> SocketAddr {
    ([0, 0, 0, 0], 8080).into()
}
fn data_dir() -> PathBuf {
    "data".into()
}
fn pg_port() -> u16 {
    5432
}
fn rustcart() -> String {
    "rustcart".into()
}
fn pool() -> u32 {
    20
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {err}", path = .0.display(), err = .1)]
    Read(PathBuf, std::io::Error),
    #[error("configuration: {0}")]
    Parse(String),
}

impl Config {
    /// `path` may not exist: then everything comes from environment variables.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(ConfigError::Read(path.into(), e)),
        };
        Self::from_parts(&text, std::env::vars())
    }

    fn from_parts(text: &str, env: impl Iterator<Item = (String, String)>) -> Result<Self, ConfigError> {
        let mut root: toml::Table = text.parse().map_err(|e: toml::de::Error| ConfigError::Parse(e.to_string()))?;
        for (name, raw) in env {
            let Some(path) = name.strip_prefix("RUSTCART__") else { continue };
            let keys: Vec<String> = path.split("__").map(str::to_lowercase).collect();
            let Some((last, parents)) = keys.split_last() else { continue };
            let mut table = &mut root;
            for k in parents {
                table = table
                    .entry(k.clone())
                    .or_insert_with(|| toml::Table::new().into())
                    .as_table_mut()
                    .ok_or_else(|| ConfigError::Parse(format!("{name}: {k} is not a section")))?;
            }
            // A number, flag or list is read as TOML, anything else as a string.
            let value = format!("v = {raw}").parse::<toml::Table>().ok().and_then(|mut t| t.remove("v"));
            table.insert(last.clone(), value.unwrap_or(toml::Value::String(raw)));
        }
        root.try_into().map_err(|e: toml::de::Error| ConfigError::Parse(e.to_string()))
    }

    pub fn master_key_path(&self) -> PathBuf {
        self.master_key_file.clone().unwrap_or_else(|| self.data_dir.join("master.key"))
    }
}

impl Database {
    pub fn options(&self) -> Result<PgConnectOptions, ConfigError> {
        let mut o = PgConnectOptions::new_without_pgpass().host(&self.host).port(self.port).username(&self.user).database(&self.name);
        if let Some(file) = &self.password_file {
            let p = std::fs::read_to_string(file).map_err(|e| ConfigError::Read(file.clone(), e))?;
            o = o.password(p.trim());
        } else if let Some(p) = &self.password {
            o = o.password(p);
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str, env: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_parts(text, env.iter().map(|(a, b)| (a.to_string(), b.to_string())))
    }

    #[test]
    fn environment_wins_over_file() {
        let c = parse(
            "public_url = 'https://a.example'\n[database]\nhost = 'x'\nport = 1",
            &[
                ("RUSTCART__DATABASE__HOST", "db.local"),
                ("RUSTCART__DATABASE__PORT", "5433"),
                ("RUSTCART__TRUSTED_PROXIES", "['10.0.0.1']"),
                ("RUSTCART__STORAGE__KIND", "s3"),
                ("RUSTCART__STORAGE__BUCKET", "shop"),
                ("PATH", "/bin"),
            ],
        )
        .unwrap();
        assert_eq!((c.database.host.as_str(), c.database.port, c.trusted_proxies.len()), ("db.local", 5433, 1));
        assert!(matches!(c.storage, Storage::S3 { ref bucket, .. } if bucket == "shop"));
    }

    #[test]
    fn telemetry_is_off_until_it_is_asked_for() {
        let base = "public_url = 'https://a.example'\n[database]\nhost = 'x'";
        let off = parse(base, &[]).unwrap().telemetry;
        assert!(off.metrics.is_none() && off.traces.is_none());
        let on = [("RUSTCART__TELEMETRY__METRICS", "127.0.0.1:9464"), ("RUSTCART__TELEMETRY__TRACES", "http://collector:4318")];
        let on = parse(base, &on).unwrap().telemetry;
        assert_eq!((on.metrics.unwrap().port(), on.traces.unwrap().as_str()), (9464, "http://collector:4318/"));
    }

    #[test]
    fn proxies_are_a_list_or_a_line() {
        let count = |v: &str| {
            parse("public_url = 'https://a.example'\n[database]\nhost = 'x'", &[("RUSTCART__TRUSTED_PROXIES", v)])
                .map(|c| c.trusted_proxies.len())
        };
        assert_eq!(count("").unwrap(), 0);
        assert_eq!(count("172.16.0.0/12, 10.0.0.1").unwrap(), 2);
        assert_eq!(count("['2001:db8::/32']").unwrap(), 1);
        assert!(count("proxy.local").unwrap_err().to_string().contains("proxy.local"));
    }

    #[test]
    fn typo_is_an_error() {
        let e = parse("public_url = 'https://a.example'\n[database]\nhost = 'x'\nprot = 1", &[]).unwrap_err().to_string();
        assert!(e.contains("prot"), "{e}");
    }
}
