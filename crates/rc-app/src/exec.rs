//! The only way to change data.

use crate::access::{Actor, Mfa, Permission, Scope, Who};
use crate::content::theme::InForce;
use crate::error::{AppError, Result};
use crate::queue::{self, NewJob};
use crate::settings;
use crate::storefront::{Looks, Stock};
use crate::worker::Lease;
use jiff::SignedDuration;
use rc_db::Time;
use rc_infra::{Files, Keyring};
use rc_kernel::Clock;
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use std::borrow::Cow;
use std::future::Future;
use std::ops::Deref;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tracing::Instrument;
use uuid::Uuid;

/// How long an entered password lets dangerous commands through.
const CONFIRMED_FOR: SignedDuration = SignedDuration::from_mins(15);
const ATTEMPTS: u32 = 3;

/// A change of data. Forgetting to say who may run it does not compile:
///
/// ```compile_fail,E0046
/// use rc_app::*;
/// struct WipeEverything;
/// impl Command for WipeEverything {
///     type Output = ();
///     const NAME: &'static str = "wipe";
///     fn scope(&self) -> Scope { Scope::All }
///     async fn run(&self, _: &mut Ctx<'_>) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// The same command with a permission compiles:
///
/// ```
/// use rc_app::*;
/// struct WipeEverything;
/// impl Command for WipeEverything {
///     type Output = ();
///     const NAME: &'static str = "wipe";
///     const PERMISSION: Permission = Permission::System;
///     fn scope(&self) -> Scope { Scope::All }
///     async fn run(&self, _: &mut Ctx<'_>) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// `run` may be executed again after a deadlock, hence `&self`. It must not touch the network:
/// the context deliberately has no HTTP client.
pub trait Command: Send + Sync {
    type Output: Send;
    /// Goes to the audit log, e.g. `store.update`.
    const NAME: &'static str;
    const PERMISSION: Permission;
    /// Dangerous things ask for the password again.
    const CONFIRM: bool = false;
    /// Whether a run leaves an audit record even if the command writes none itself.
    const AUDIT: bool = true;
    fn scope(&self) -> Scope;
    fn run(&self, ctx: &mut Ctx<'_>) -> impl Future<Output = Result<Self::Output>> + Send;
}

/// A read. Same rules, but no transaction, audit or events.
pub trait Query: Send + Sync {
    type Output: Send;
    const PERMISSION: Permission;
    fn scope(&self) -> Scope;
    fn run(&self, ctx: &ReadCtx<'_>) -> impl Future<Output = Result<Self::Output>> + Send;
}

pub struct ReadCtx<'a> {
    pub db: &'a PgPool,
    pub who: &'a Who,
    pub now: Time,
}

/// An open transaction and everything that has to be written together with the change.
pub struct Ctx<'a> {
    pub db: &'a mut PgConnection,
    pub who: &'a Who,
    pub now: Time,
    pub keys: &'a Keyring,
    audited: bool,
    woken: bool,
}

/// A fact about one entity. Subscribers get the facts of the same entity in order.
pub struct Event {
    pub kind: Cow<'static, str>,
    pub entity: (&'static str, Uuid),
    pub store: Option<Uuid>,
    pub payload: Value,
}

impl Ctx<'_> {
    /// Adds an audit record. Commands that call nothing still get one with just the name.
    pub async fn audit(&mut self, action: &str, target: Option<(&str, String)>, diff: Option<Value>) -> Result<()> {
        let (kind, id) = self.who.actor.audit();
        sqlx::query(
            "insert into audit_log (id, at, actor_kind, actor_id, action, target_kind, target_id, diff, request_id, ip)
             values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(Uuid::now_v7())
        .bind(self.now)
        .bind(kind)
        .bind(id)
        .bind(action)
        .bind(target.as_ref().map(|t| t.0))
        .bind(target.as_ref().map(|t| t.1.as_str()))
        .bind(diff)
        .bind(&self.who.request_id)
        .bind(self.who.ip.map(sqlx::types::ipnetwork::IpNetwork::from))
        .execute(&mut *self.db)
        .await?;
        self.audited = true;
        Ok(())
    }

    /// The command has found that everything is already as asked. Saving a form without changes is not news.
    pub fn nothing_changed(&mut self) -> Result<()> {
        self.audited = true;
        Ok(())
    }

    /// Writes the event in this very transaction: there is no change without its event and vice versa.
    pub async fn emit(&mut self, event: Event) -> Result<()> {
        // The row lock queues up transactions of the same entity, so numbers are committed in order.
        let sequence: i64 = sqlx::query_scalar!(
            "insert into event_sequence (aggregate_id, last) values ($1, 1)
             on conflict (aggregate_id) do update set last = event_sequence.last + 1 returning last",
            event.entity.1
        )
        .fetch_one(&mut *self.db)
        .await?;
        sqlx::query!(
            "insert into event_outbox (id, kind, aggregate_kind, aggregate_id, sequence, store_id, payload, occurred_at)
             values ($1, $2, $3, $4, $5, $6, $7, $8)",
            Uuid::now_v7(),
            event.kind.as_ref(),
            event.entity.0,
            event.entity.1,
            sequence,
            event.store,
            event.payload,
            self.now
        )
        .execute(&mut *self.db)
        .await?;
        // Workers are woken by the commit, so once is enough for any number of events.
        if !self.woken {
            self.woken = true;
            queue::wake(&mut *self.db).await?;
        }
        Ok(())
    }

    pub async fn enqueue(&mut self, job: NewJob) -> Result<Option<Uuid>> {
        queue::enqueue(&mut *self.db, job).await
    }
}

/// Shared services of a process. Cheap to clone.
#[derive(Clone)]
pub struct App(Arc<Services>);
pub struct Services {
    pub db: PgPool,
    pub clock: Arc<dyn Clock>,
    pub keys: Keyring,
    pub files: Files,
    pub(crate) stock: Stock,
    pub(crate) looks: Looks,
    pub(crate) theme_edits: InForce,
    /// How many people may search at once: fewer than there are connections to the database.
    pub(crate) searches: Semaphore,
}
impl Deref for App {
    type Target = Services;
    fn deref(&self) -> &Services {
        &self.0
    }
}

impl App {
    pub fn new(db: PgPool, clock: Arc<dyn Clock>, keys: Keyring, files: Files) -> Self {
        App(Arc::new(Services {
            db,
            clock,
            keys,
            files,
            stock: Stock::default(),
            looks: Looks::default(),
            theme_edits: InForce::default(),
            searches: Semaphore::new(4),
        }))
    }
    pub fn now(&self) -> Time {
        self.clock.now().into()
    }

    pub async fn execute<C: Command>(&self, who: &Who, command: &C) -> Result<C::Output> {
        self.run(who, command, None).await
    }

    /// Runs the command and finishes the job or delivery in one transaction. If the worker dies
    /// halfway, neither happens; if the job was taken over by another worker, this one changes nothing.
    pub async fn execute_leased<C: Command>(&self, who: &Who, command: &C, lease: &Lease) -> Result<C::Output> {
        self.run(who, command, Some(lease)).await
    }

    async fn run<C: Command>(&self, who: &Who, command: &C, lease: Option<&Lease>) -> Result<C::Output> {
        let began = std::time::Instant::now();
        let done = self.try_hard(who, command, lease).instrument(tracing::info_span!("command", name = C::NAME)).await;
        let result = done.as_ref().map_or_else(AppError::code, |_| "ok");
        metrics::counter!("rustcart_commands_total", "command" => C::NAME, "result" => result).increment(1);
        metrics::histogram!("rustcart_command_seconds", "command" => C::NAME).record(began.elapsed());
        done
    }
    async fn try_hard<C: Command>(&self, who: &Who, command: &C, lease: Option<&Lease>) -> Result<C::Output> {
        self.authorize(who, C::PERMISSION, command.scope(), C::CONFIRM).await?;
        let mut attempt = 1;
        loop {
            let error = match self.attempt(who, command, lease).await {
                Ok(out) => {
                    if let Some(l) = lease {
                        l.settled();
                    }
                    return Ok(out);
                }
                Err(e) if e.is_retryable() && attempt < ATTEMPTS => e,
                Err(e) => return Err(e),
            };
            tracing::debug!(command = C::NAME, attempt, %error, "transaction conflict, running again");
            tokio::time::sleep(std::time::Duration::from_millis(u64::from(attempt) * rand::random_range(5..30))).await;
            attempt += 1;
        }
    }

    async fn attempt<C: Command>(&self, who: &Who, command: &C, lease: Option<&Lease>) -> Result<C::Output> {
        let mut tx = self.db.begin().await?;
        if let Some(l) = lease {
            l.complete(&mut tx).await?;
        }
        let mut ctx = Ctx { db: &mut tx, who, now: self.now(), keys: &self.keys, audited: false, woken: false };
        let out = command.run(&mut ctx).await?;
        if C::AUDIT && !ctx.audited {
            ctx.audit(C::NAME, None, None).await?;
        }
        tx.commit().await?;
        Ok(out)
    }

    pub async fn query<Q: Query>(&self, who: &Who, query: &Q) -> Result<Q::Output> {
        self.authorize(who, Q::PERMISSION, query.scope(), false).await?;
        query.run(&ReadCtx { db: &self.db, who, now: self.now() }).await
    }

    /// Also called directly before slow work that precedes a command, such as compiling a module.
    pub async fn authorize(&self, who: &Who, permission: Permission, scope: Scope, confirm: bool) -> Result<()> {
        if !who.actor.may(permission, scope) {
            return Err(match who.actor {
                Actor::Anonymous | Actor::Staff { mfa: Mfa::Pending, .. } => AppError::Unauthenticated,
                _ => AppError::Denied(permission),
            });
        }
        if let Actor::Staff { mfa: Mfa::Off, .. } = who.actor
            && permission.strong()
            && settings::mfa_required(&self.db).await?
        {
            return Err(AppError::MfaSetupRequired);
        }
        if confirm {
            match &who.actor {
                Actor::System => {}
                Actor::Staff { confirmed_at, .. } if self.now() - *confirmed_at < CONFIRMED_FOR => {}
                Actor::Staff { .. } => return Err(AppError::ConfirmRequired),
                // A leaked key must not be enough for irreversible things.
                _ => return Err(AppError::Denied(permission)),
            }
        }
        Ok(())
    }
}
