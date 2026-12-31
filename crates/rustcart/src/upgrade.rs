//! `rustcart upgrade ./rustcart-new`. Every step can be undone until the new version has proved to work.

use crate::{Result, VERSION, open};
use ed25519_dalek::{Signature, VerifyingKey};
use rc_infra::Config;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Public key of official releases. Set by the release build.
const RELEASE_KEY: Option<&str> = option_env!("RUSTCART_SIGNED_BY");

#[derive(clap::Args)]
pub struct Args {
    /// The new program. Its signature lies next to it as `<file>.sig`.
    #[arg(required_unless_present = "rollback")]
    new: Option<PathBuf>,
    /// Install a program without a signature, for example your own build.
    #[arg(long)]
    allow_unsigned: bool,
    /// How to restart the server, for example "systemctl restart rustcart".
    #[arg(long)]
    restart: Option<String>,
    /// Where the restarted server answers.
    #[arg(long, default_value = "http://127.0.0.1:8080/health/ready")]
    check: String,
    /// How long to wait for the answer.
    #[arg(long, default_value_t = 60)]
    check_seconds: u64,
    /// Return to the version before the last upgrade.
    #[arg(long, conflicts_with = "new")]
    rollback: bool,
}

#[derive(Deserialize)]
struct About {
    version: String,
    module_api: String,
}

fn about(program: &Path) -> Result<About> {
    let out = Command::new(program).arg("version-json").output().map_err(|e| format!("{} does not run: {e}", program.display()))?;
    Ok(serde_json::from_slice(&out.stdout).map_err(|_| format!("{} is not RustCart", program.display()))?)
}
fn numbers(v: &str) -> Vec<u32> {
    v.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

fn check_signature(file: &Path, allow_unsigned: bool) -> Result {
    let sig = file.with_file_name(format!("{}.sig", file.file_name().unwrap_or_default().to_string_lossy()));
    let bad = || "the signature of the new program is wrong";
    match (std::fs::read(&sig), RELEASE_KEY) {
        (Ok(s), Some(key)) => {
            let key: [u8; 32] = hex::decode(key)?.try_into().map_err(|_| "bad release key in this build")?;
            let s: [u8; 64] = s.try_into().map_err(|_| bad())?;
            Ok(VerifyingKey::from_bytes(&key)?.verify_strict(&std::fs::read(file)?, &Signature::from_bytes(&s)).map_err(|_| bad())?)
        }
        // A signature that cannot be checked is not better than none.
        _ if allow_unsigned => Ok(()),
        _ => Err(format!("{} is not signed by RustCart. Use --allow-unsigned for your own build", file.display()).into()),
    }
}

pub async fn run(config: Config, args: Args) -> Result {
    let current = std::env::current_exe()?;
    let previous = current.with_extension("previous");
    let restart = |why: &str| -> Result {
        let Some(command) = &args.restart else { return Ok(()) };
        println!("{why}: {command}");
        let ok = Command::new("sh").args(["-c", command]).status()?.success();
        if ok { Ok(()) } else { Err(format!("`{command}` has failed").into()) }
    };
    if args.rollback {
        if !previous.exists() {
            return Err("there is no previous version".into());
        }
        std::fs::rename(&previous, &current)?;
        restart("restarting the previous version")?;
        println!("the previous version is back. The database stays as it is: the previous version understands it");
        return Ok(());
    }
    let new = args.new.as_deref().ok_or("which program?")?;

    check_signature(new, args.allow_unsigned)?;
    let next = about(new)?;
    if numbers(&next.version) <= numbers(VERSION) {
        return Err(format!("{} is not newer than {VERSION}", next.version).into());
    }
    let app = open(&config).await?;
    let stuck: Vec<String> = sqlx::query_scalar(
        "select id || ' (' || api_version || ')' from module where state in ('active', 'degraded') and api_version <> $1",
    )
    .bind(&next.module_api)
    .fetch_all(&app.db)
    .await?;
    if !stuck.is_empty() {
        return Err(format!("these modules do not work with {}: {}. Update or disable them first", next.version, stuck.join(", ")).into());
    }
    println!("{VERSION} → {}", next.version);
    // Separate processes, because they give up the rights of root, and this one may need them to replace the program.
    let this = |program: &Path, what: &[&str]| -> Result<String> {
        let out = Command::new(program)
            .args(std::env::args_os().skip(1).take_while(|a| a != "upgrade"))
            .args(what)
            .stderr(std::process::Stdio::inherit())
            .output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().into())
        } else {
            Err(format!("`{}` has failed", what.join(" ")).into())
        }
    };
    println!("backup: {}", this(&current, &["backup", "create", "--no-verify"])?);

    // The new file is placed next to the old one first: renaming within a disk is atomic, copying is not.
    let staged = current.with_extension("new");
    std::fs::copy(new, &staged)?;
    std::fs::set_permissions(&staged, std::fs::metadata(&current)?.permissions())?;
    // Expands the schema only: the old version keeps serving while this runs and will still work if we return to it.
    if let Err(e) = this(&staged, &["migrate"]) {
        std::fs::remove_file(&staged)?;
        return Err(format!("{e}, the old version keeps working").into());
    }
    // Becomes "previous" only after success: a failed upgrade must not cost the version before this one.
    let aside = current.with_extension("old");
    std::fs::copy(&current, &aside)?;
    std::fs::rename(&staged, &current)?;

    let result = match restart("restarting") {
        Ok(()) if args.restart.is_some() => healthy(&args.check, &next.version, Duration::from_secs(args.check_seconds)).await,
        r => r,
    };
    if let Err(e) = result {
        println!("the new version does not work: {e}");
        std::fs::rename(&aside, &current)?;
        restart("returning to the old version")?;
        return Err(format!("nothing has changed, {VERSION} is back").into());
    }
    std::fs::rename(&aside, &previous)?;
    println!("{} is installed{}", next.version, if args.restart.is_some() { "" } else { ". Restart the server" });
    Ok(())
}

async fn healthy(url: &str, version: &str, wait: Duration) -> Result {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).no_proxy().build()?;
    let began = Instant::now();
    // Three answers in a row: a server that crashes after a second must not pass.
    let (mut good, mut last) = (0, String::from("no answer"));
    while began.elapsed() < wait {
        match client.get(url).send().await {
            Ok(r) if r.status().is_success() => match r.headers().get("x-rustcart-version").and_then(|v| v.to_str().ok()) {
                // The old process may still be answering if the restart did not really happen.
                Some(v) if v != version => (good, last) = (0, format!("version {v} answers")),
                _ => good += 1,
            },
            Ok(r) => (good, last) = (0, r.status().to_string()),
            Err(e) => (good, last) = (0, e.without_url().to_string()),
        }
        if good == 3 {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(format!("{url} does not answer: {last}").into())
}
