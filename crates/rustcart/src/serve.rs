//! Starting and stopping the server and the worker.

use crate::{Result, backup, metrics, modules, open, prepare};
use rc_app::order::payment::{self, Till};
use rc_app::worker::{JobError, Worker};
use rc_app::{App, AppError, Who, auth, staff, system};
use rc_infra::Config;
use rc_modules::Modules;
use rc_web::letters::Post;
use rc_web::{Options, Web};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Ctrl+C or SIGTERM from Docker and systemd.
async fn asked_to_stop() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signals");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

fn themes(config: &Config) -> Result<rc_theme::Themes> {
    Ok(rc_theme::Themes::new(Some(config.data_dir.join("themes")))?)
}
fn till(app: &App, modules: &Modules, config: &Config) -> Till {
    Till::new(app.clone(), Arc::new(modules.clone()), &config.public_url)
}
fn build_worker(app: &App, modules: &Modules, themes: rc_theme::Themes, config: &Config) -> Worker {
    let w = Worker::new(app.clone(), config.worker.concurrency, Duration::from_secs(config.worker.lease_seconds.max(10).into()));
    let w = Post { themes, public_url: config.public_url.clone() }.register(w);
    let w = till(app, modules, config).register(w);
    let config = Arc::new(config.clone());
    modules.register(system::register(w)).job("core.backup", move |app, _, _| {
        let config = config.clone();
        Box::pin(async move { backup::create_checked(app, &config).await.map(|_| ()).map_err(|e| JobError::Retry(e.to_string())) })
    })
}

pub async fn serve(config: Config, with_worker: bool) -> Result {
    prepare(&config).await?;
    let app = open(&config).await?;
    backup::clean_up(&config).await?;
    if config.public_url.scheme() == "https" && config.trusted_proxies.is_empty() {
        tracing::warn!(
            "trusted_proxies is empty, so all visitors look like one address, and wrong passwords of one of them block everybody"
        );
    }
    metrics::serve(&app, &config).await?;
    system::ensure_schedules(&app).await?;
    rc_app::catalog::ready::mend_later(&app).await?;
    // A big shop is read for a second or two, and it is better if the first visitor does not wait for that.
    rc_app::storefront::warm(&app).await?;
    let modules = modules(&app, &config).await?;
    tokio::spawn(modules.clone().follow());

    let (stop, themes) = (CancellationToken::new(), themes(&config)?);
    let worker = with_worker.then(|| tokio::spawn(build_worker(&app, &modules, themes.clone(), &config).run(stop.clone())));
    let web = Web {
        app: app.clone(),
        till: till(&app, &modules, &config),
        modules,
        themes,
        wardrobe: Default::default(),
        config: Arc::new(Options {
            public_url: config.public_url.clone(),
            trusted_proxies: config.trusted_proxies.clone(),
            version: crate::VERSION,
        }),
    };
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    tracing::info!(address = %listener.local_addr()?, version = crate::VERSION, "listening");
    if let Some(token) = auth::setup_token(&app).await? {
        // The only secret that is ever printed: without it nobody could create the first account.
        println!("\n  Open this link to create the owner of the shop (valid for 3 days):\n  {}\n", link(&config, &token));
    }
    let service = rc_web::router(web).into_make_service_with_connect_info::<SocketAddr>();
    let done = stop.clone();
    axum::serve(listener, service)
        .with_graceful_shutdown(async move {
            asked_to_stop().await;
            tracing::info!("stopping");
            done.cancel();
        })
        .await?;
    if let Some(w) = worker {
        w.await?;
    }
    Ok(())
}

pub async fn worker(config: Config) -> Result {
    let app = open(&config).await?;
    metrics::serve(&app, &config).await?;
    let modules = modules(&app, &config).await?;
    tokio::spawn(modules.clone().follow());
    let stop = CancellationToken::new();
    let run = tokio::spawn(build_worker(&app, &modules, themes(&config)?, &config).run(stop.clone()));
    asked_to_stop().await;
    stop.cancel();
    run.await?;
    Ok(())
}

fn link(config: &Config, token: &str) -> String {
    format!("{}admin/link#{token}", config.public_url)
}

pub async fn access_link(app: &App, config: &Config, email: Option<&str>) -> Result<String> {
    let token = match email {
        None => auth::setup_token(app).await?.ok_or("the owner already exists; use --email to restore access to an account")?,
        Some(e) => {
            let id = staff::find(app, e).await?.ok_or(AppError::NotFound("account"))?;
            app.execute(&Who::system(), &staff::ResetAccess { id, drop_mfa: true }).await?
        }
    };
    Ok(link(config, &token))
}

/// Everything an owner may have got wrong, with an explanation.
pub async fn doctor(config: Config) -> Result {
    let mut bad = 0;
    let mut say = |ok: bool, text: String| {
        bad += u32::from(!ok);
        println!("{} {text}", if ok { "ok  " } else { "BAD " });
    };
    let app = open(&config).await?;
    say(true, "the database answers and its schema fits".into());
    let closed = rc_db::modules_allowed(&app.db).await?.err();
    say(closed.is_none(), format!("modules may have their own tables{}", closed.map(|w| format!(": no, {w}")).unwrap_or_default()));
    say(
        config.public_url.scheme() == "https",
        format!(
            "public_url is {}{}",
            config.public_url,
            if config.public_url.scheme() == "https" { "" } else { ", passwords travel unprotected" }
        ),
    );
    say(
        config.public_url.scheme() != "https" || !config.trusted_proxies.is_empty(),
        "trusted_proxies names the proxy, so visitors are told apart".into(),
    );
    #[cfg(unix)]
    {
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(config.master_key_path())?.permissions()) & 0o077;
        say(mode == 0, "the master key is readable only by its owner".into());
    }
    let trial = payment::on_trial(&app).await?;
    say(
        trial.is_empty(),
        if trial.is_empty() {
            "no open store takes trial payments".into()
        } else {
            format!("trial payments are on in {}: anybody can order there without paying", trial.join(", "))
        },
    );
    let dump = std::process::Command::new("pg_dump").arg("--version").output();
    say(dump.is_ok(), "pg_dump is available for backups".into());
    let h = app.query(&Who::system(), &system::GetHealth).await?;
    say(h.oldest_wait < 300, format!("the queue moves: {} jobs waiting, the oldest for {} s", h.jobs_waiting, h.oldest_wait));
    say(h.failed.is_empty(), format!("{} jobs and deliveries have failed for good", h.failed.len()));
    let age = backup::age_of_last_checked(&app).await?.map(|a| a.as_hours());
    say(
        age.is_some_and(|a| a < 48),
        age.map_or("there is no verified backup yet".into(), |a| format!("the last verified backup is {a} h old")),
    );
    for m in h.modules {
        let why = m.last_error.map(|e| format!(", {e}")).unwrap_or_default();
        say(why.is_empty() && m.state != "degraded", format!("module {}: {}{why}", m.id, m.state));
    }
    if bad > 0 { Err(format!("{bad} problems").into()) } else { Ok(()) }
}
