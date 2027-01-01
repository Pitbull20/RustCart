//! The `rustcart` program: server, worker and maintenance.

mod backup;
mod crypt;
mod metrics;
mod owner;
mod serve;
mod upgrade;

use clap::{Parser, Subcommand};
use rc_app::{App, Who};
use rc_infra::{Config, Files, Keyring};
use rc_modules::compile::{Cache, Compiler, compile_file};
use rc_modules::net::Upstream;
use rc_modules::{InstallOptions, Modules, NoCommerce, Shares};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T = (), E = Error> = std::result::Result<T, E>;

/// A build may carry another version, which is how updates are tested.
pub const VERSION: &str = match option_env!("RUSTCART_BUILD_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Parser)]
#[command(name = "rustcart", version = VERSION, about = "Self-hosted e-commerce platform")]
struct Cli {
    /// Settings may also come from variables such as RUSTCART__DATABASE__HOST.
    #[arg(long, global = true, default_value = "rustcart.toml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Do,
}

#[derive(Subcommand)]
enum Do {
    /// Start the server. Prepares the database on the first start and updates it after an upgrade.
    Serve {
        /// Do not process events and jobs here: `rustcart worker` runs elsewhere.
        #[arg(long)]
        no_worker: bool,
    },
    /// Process events, jobs and the schedule without serving requests.
    Worker,
    /// Bring the database schema up to date.
    Migrate,
    /// Check the installation and explain what is wrong.
    Doctor,
    /// Print a link for creating the owner, or for restoring access to an account.
    AccessLink {
        /// E-mail of an existing account. Its second factor will be switched off.
        #[arg(long)]
        email: Option<String>,
    },
    /// Backup copies.
    #[command(subcommand)]
    Backup(Backup),
    /// Replace this program with a newer one: copy, migrate, switch, check, return if it does not work.
    Upgrade(upgrade::Args),
    /// Modules.
    #[command(subcommand)]
    Module(Module),
    /// Themes.
    #[command(subcommand)]
    Theme(Theme),
    /// Change the master key and re-encrypt all secrets.
    RotateKey,
    /// Print the description of the Admin API.
    Openapi,
    /// Print the version for programs.
    #[command(hide = true)]
    VersionJson,
    #[command(hide = true)]
    ModuleCompile { input: PathBuf, output: PathBuf },
}
#[derive(Subcommand)]
enum Backup {
    /// Make a copy of the database, files and modules, and check that it restores.
    Create {
        #[arg(long)]
        no_verify: bool,
    },
    /// Restore a copy into a temporary database and compare it with what was saved. The latest one by default.
    Verify {
        file: Option<PathBuf>,
    },
    /// Restore a copy into an empty database.
    Restore {
        file: PathBuf,
    },
    List,
}
#[derive(Subcommand)]
enum Theme {
    /// Write the files of the standard theme into a new folder, to look at them and to copy parts of them.
    Unpack { out: PathBuf },
    /// Say what is wrong with a theme. Its parents have to lie next to it.
    Check { dir: PathBuf },
}
#[derive(Subcommand)]
enum Module {
    /// Make a package from a folder with module.toml and module.wasm.
    Pack {
        dir: PathBuf,
        /// The component, if it is not in the folder.
        #[arg(long)]
        wasm: Option<PathBuf>,
        /// Publisher's key made by `module keygen`.
        #[arg(long)]
        key: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Make a publisher's key. Keep the file: updates must be signed by the same key.
    Keygen {
        out: PathBuf,
    },
    /// Install or update from a file, agreeing to everything it asks for.
    Install {
        file: PathBuf,
        #[arg(long)]
        allow_unsigned: bool,
    },
    List,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Runs with almost no memory allowed and no environment, so before everything else.
    if let Do::ModuleCompile { input, output } = &cli.command {
        return match compile_file(input, output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let rt = tokio::runtime::Runtime::new().expect("threads");
    match rt.block_on(run(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result {
    // Need neither the configuration nor the database.
    match &cli.command {
        Do::Openapi => {
            println!("{}", rc_web::openapi().to_pretty_json()?);
            return Ok(());
        }
        Do::VersionJson => {
            println!("{}", serde_json::json!({ "version": VERSION, "module_api": rc_modules::API }));
            return Ok(());
        }
        Do::Module(Module::Pack { dir, wasm, key, out }) => return pack(dir, wasm.as_deref(), key.as_deref(), out),
        Do::Module(Module::Keygen { out }) => return keygen(out),
        Do::Theme(Theme::Unpack { out }) => return unpack_theme(out),
        Do::Theme(Theme::Check { dir }) => return check_theme(dir),
        _ => {}
    }
    let config = Config::load(&cli.config)?;
    if !matches!(cli.command, Do::Upgrade(_)) {
        owner::become_owner(&config)?;
    }
    // Lives until the end: the last traces are sent when it goes.
    let _telemetry = rc_infra::telemetry::init(config.log, &config.telemetry).map_err(|e| e.to_string())?;
    match cli.command {
        Do::Serve { no_worker } => serve::serve(config, !no_worker).await,
        Do::Worker => serve::worker(config).await,
        Do::Migrate => {
            prepare(&config).await?;
            println!("the database is up to date");
            Ok(())
        }
        Do::Doctor => serve::doctor(config).await,
        Do::AccessLink { email } => {
            let app = open(&config).await?;
            println!("{}", serve::access_link(&app, &config, email.as_deref()).await?);
            Ok(())
        }
        Do::Backup(b) => match b {
            Backup::Create { no_verify } => {
                let app = open(&config).await?;
                let file = if no_verify {
                    backup::create(&app, &config).await?
                } else {
                    let (file, report) = backup::create_checked(&app, &config).await?;
                    warn_about(&report);
                    file
                };
                println!("{}", file.display());
                Ok(())
            }
            Backup::Verify { file } => {
                let file = file.or_else(|| backup::latest(&config)).ok_or("there are no backups yet")?;
                let r = backup::verify(&open(&config).await?, &config, &file).await?;
                warn_about(&r);
                println!("{}: ok, {} tables, {} rows, {} files", file.display(), r.tables, r.rows, r.files);
                Ok(())
            }
            Backup::Restore { file } => {
                let r = backup::restore(&config, &file).await?;
                warn_about(&r);
                println!("restored: {} tables, {} rows, {} files", r.tables, r.rows, r.files);
                Ok(())
            }
            Backup::List => {
                for f in backup::list(&config) {
                    println!("{}", f.display());
                }
                Ok(())
            }
        },
        Do::Upgrade(args) => upgrade::run(config, args).await,
        Do::Module(Module::Install { file, allow_unsigned }) => {
            let app = open(&config).await?;
            let modules = modules(&app, &config).await?;
            let bytes: bytes::Bytes = std::fs::read(&file)?.into();
            rc_web::check_package(&bytes)?;
            let asks = modules.inspect(&Who::system(), &bytes).await?.asks;
            let accept = asks.into_iter().map(|a| a.key).collect();
            let m = modules.install(&Who::system(), bytes, InstallOptions { accept, allow_unsigned }).await?;
            println!("{} {}: {}{}", m.id, m.version, m.state, m.last_error.map(|e| format!(" ({e})")).unwrap_or_default());
            Ok(())
        }
        Do::Module(_) => {
            let app = open(&config).await?;
            for m in modules(&app, &config).await?.list(&Who::system()).await? {
                println!("{:30} {:10} {}", m.id, m.version, m.state);
            }
            Ok(())
        }
        Do::RotateKey => rotate_key(&config).await,
        Do::Openapi | Do::VersionJson | Do::Theme(_) | Do::ModuleCompile { .. } => unreachable!("handled above"),
    }
}

fn warn_about(r: &backup::Report) {
    if !r.broken.is_empty() {
        eprintln!("warning: {}", backup::describe(&r.broken));
    }
}

/// Version of this program as numbers, to compare with what the schema demands.
fn version() -> rc_db::Version {
    let mut n = VERSION.split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0));
    [n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0)]
}

/// Migrates if needed. A shop that already has data is copied first.
pub async fn prepare(config: &Config) -> Result {
    let options = config.database.options()?;
    let pool = wait_for_database(config).await?;
    let pending = rc_db::pending(&pool).await?;
    if pending > 0 {
        let has_data: bool = sqlx::query_scalar("select to_regclass('public.staff_user') is not null").fetch_one(&pool).await?;
        if has_data {
            tracing::info!(pending, "backing up before changing the database");
            let app = App::new(pool.clone(), Arc::new(rc_kernel::SystemClock), keys(config)?, Files::open(config)?);
            backup::create(&app, config).await.map_err(|e| format!("no migration without a backup: {e}"))?;
        }
        rc_db::migrate(&options).await?;
        tracing::info!(pending, "the database has been migrated");
    }
    Ok(rc_db::check(&pool, version()).await?)
}

/// In Docker both containers start at once, so the database may need a moment.
async fn wait_for_database(config: &Config) -> Result<sqlx::PgPool> {
    let mut left = 30;
    loop {
        match rc_db::connect(config.database.options()?, config.database.max_connections).await {
            Ok(p) => return Ok(p),
            Err(e) if left == 0 => return Err(format!("cannot connect to PostgreSQL: {e}").into()),
            Err(e) => tracing::info!(error = %e, "waiting for the database"),
        }
        left -= 1;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

pub fn keys(config: &Config) -> Result<Keyring> {
    let path = config.master_key_path();
    let (ring, created) = Keyring::load_or_create(&path)?;
    if created {
        tracing::warn!(path = %path.display(), "a new master key has been created. Keep a copy of this file apart from backups: without it secrets and backups cannot be opened");
    }
    Ok(ring)
}

/// The application over a database that is already up to date.
pub async fn open(config: &Config) -> Result<App> {
    let pool = wait_for_database(config).await?;
    rc_db::check(&pool, version()).await?;
    Ok(App::new(pool, Arc::new(rc_kernel::SystemClock), keys(config)?, Files::open(config)?))
}

pub async fn modules(app: &App, config: &Config) -> Result<Modules> {
    let cache = Cache::new(config.data_dir.join("cache/modules"), Compiler::Process(std::env::current_exe()?))?;
    let shares = Shares { memory: config.modules.memory_mb.map(|m| m << 20), tables: config.modules.tables_mb.map(|m| m << 20) };
    Ok(Modules::new(app.clone(), config.database.options()?, cache, Upstream::internet(Default::default()), Arc::new(NoCommerce), shares)
        .await?)
}

async fn rotate_key(config: &Config) -> Result {
    let app = open(config).await?;
    let path = config.master_key_path();
    let ring = keys(config)?;
    // Both keys are in the file while secrets are being changed, so a failure half-way loses nothing.
    ring.rotate(&path)?;
    let mut tx = app.db.begin().await?;
    let n = rc_app::secrets::reseal(&mut tx, &ring).await?;
    tx.commit().await?;
    println!("a new master key is in {}, {n} secrets re-encrypted", path.display());
    println!("a running server notices the new key by itself; the old one stays in the file, because older backups are encrypted with it");
    Ok(())
}

fn keygen(out: &Path) -> Result {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let secret: [u8; 32] = rand::random();
    writeln!(o.open(out)?, "{}", hex::encode(secret))?;
    println!("public key: {}", hex::encode(ed25519_dalek::SigningKey::from_bytes(&secret).verifying_key().to_bytes()));
    Ok(())
}

fn pack(dir: &Path, wasm: Option<&Path>, key: Option<&Path>, out: &Path) -> Result {
    let mut files = BTreeMap::new();
    for name in ["module.toml", "module.wasm", "settings.schema.json"] {
        if let Ok(data) = std::fs::read(dir.join(name)) {
            files.insert(name.to_string(), data);
        }
    }
    if let Some(w) = wasm {
        files.insert("module.wasm".into(), std::fs::read(w)?);
    }
    for sub in ["migrations", "locales", "templates", "blocks", "assets"] {
        add_folder(&mut files, &dir.join(sub), sub)?;
    }
    let key = key
        .map(|k| -> Result<[u8; 32]> {
            Ok(hex::decode(std::fs::read_to_string(k)?.trim())?.try_into().map_err(|_| "this is not a key made by `module keygen`")?)
        })
        .transpose()?;
    let bytes = rc_modules::pack(&files, key.as_ref())?;
    rc_web::check_package(&bytes)?;
    std::fs::write(out, &bytes)?;
    println!("{}: {} KB, {} files{}", out.display(), bytes.len() / 1024, files.len(), if key.is_some() { ", signed" } else { "" });
    Ok(())
}
fn unpack_theme(out: &Path) -> Result {
    if out.exists() {
        return Err(format!("{} is already there", out.display()).into());
    }
    let files = rc_theme::files::standard();
    for (path, data) in &files {
        let path = out.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(out))?;
        std::fs::write(path, data)?;
    }
    println!("{}: {} files", out.display(), files.len());
    Ok(())
}
fn check_theme(dir: &Path) -> Result {
    let dir = std::fs::canonicalize(dir)?;
    let code = dir.file_name().and_then(|n| n.to_str()).ok_or("the folder has no name")?;
    let themes = rc_theme::Themes::new(dir.parent().map(Into::into))?;
    match themes.get(code, &Default::default(), false).1 {
        Some(problem) => Err(problem.into()),
        None => {
            println!("{code} can be put on. What depends on a page is seen only on that page.");
            Ok(())
        }
    }
}
fn add_folder(files: &mut BTreeMap<String, Vec<u8>>, dir: &Path, prefix: &str) -> Result {
    let Ok(list) = std::fs::read_dir(dir) else { return Ok(()) };
    for f in list {
        let f = f?;
        let name = format!("{prefix}/{}", f.file_name().to_string_lossy());
        if f.file_type()?.is_dir() {
            add_folder(files, &f.path(), &name)?;
        } else {
            files.insert(name, std::fs::read(f.path())?);
        }
    }
    Ok(())
}
