//! Signing in and sessions.
//!
//! Password hashing is slow on purpose, so it always happens outside of a transaction.

mod links;
mod own_password;
mod second_factor;
pub(crate) mod throttle;

pub(crate) use links::issue_link;
pub use links::{LinkInfo, link_info, setup_token, use_link};
pub use own_password::{change_password, confirm};
pub use second_factor::{DisableTotp, EnableTotp, TotpOffer, enter_code, offer_totp};
pub(crate) use second_factor::{clear_totp, totp_place};

use crate::access::{Actor, Grant, Mfa, Permission, Scope, Who};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use jiff::SignedDuration;
use rand::Rng;
use rc_infra::password;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

const IDLE: SignedDuration = SignedDuration::from_hours(12);
const LONGEST: SignedDuration = SignedDuration::from_hours(24 * 7);
pub const MIN_PASSWORD: usize = 10;
const MAX_EMAIL: usize = 254;

pub fn new_token() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill_bytes(&mut b);
    BASE64_URL_SAFE_NO_PAD.encode(b)
}
/// Tokens are random and long, so a fast hash is enough; the database never sees the token itself.
pub fn token_hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn check_password(p: &str) -> Result<()> {
    if p.chars().count() < MIN_PASSWORD || p.len() > 1024 {
        return Err(AppError::invalid("weak_password", "password", format!("at least {MIN_PASSWORD} characters")));
    }
    Ok(())
}
pub fn normalize_email(raw: &str) -> Result<String> {
    let e = raw.trim().to_lowercase();
    let ok = e.len() <= MAX_EMAIL
        && !e.contains(char::is_whitespace)
        && e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'));
    if ok { Ok(e) } else { Err(AppError::invalid("bad_email", "email", "not an e-mail address")) }
}

#[derive(Debug)]
pub struct SignedIn {
    pub token: String,
    /// The code from the app is still needed.
    pub needs_code: bool,
}

async fn open_session(ctx: &mut Ctx<'_>, user: Uuid, mfa_passed: bool, user_agent: Option<&str>) -> Result<String> {
    let token = new_token();
    sqlx::query(
        "insert into session (token_hash, subject_kind, subject_id, mfa_passed, confirmed_at, ip, user_agent, created_at, last_seen_at, expires_at)
         values ($1, 'staff', $2, $3, $4, $5, left($6, 300), $4, $4, $7)",
    )
    .bind(&token_hash(&token)[..])
    .bind(user)
    .bind(mfa_passed)
    .bind(ctx.now)
    .bind(ctx.who.ip.map(sqlx::types::ipnetwork::IpNetwork::from))
    .bind(user_agent)
    .bind(ctx.now + LONGEST)
    .execute(&mut *ctx.db)
    .await?;
    Ok(token)
}

pub async fn grants_of(db: impl sqlx::PgExecutor<'_>, user: Uuid) -> Result<Vec<Grant>> {
    Ok(sqlx::query!(
        "select r.permissions, g.store_id, g.vendor_id from staff_grant g join staff_role r on r.id = g.role_id where g.user_id = $1",
        user
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|r| Grant { permissions: r.permissions, store: r.store_id, vendor: r.vendor_id })
    .collect())
}

/// Turns a session token into the actor. Runs on every request.
pub async fn authenticate(app: &App, token: &str) -> Result<Actor> {
    let (hash, now) = (token_hash(token), app.now());
    let row = sqlx::query!(
        "select s.subject_id, s.mfa_passed, s.confirmed_at, s.last_seen_at, u.totp_secret is not null as \"has_totp!\"
         from session s join staff_user u on u.id = s.subject_id
         where s.token_hash = $1 and s.subject_kind = 'staff' and s.expires_at > $2 and s.last_seen_at > $3 and u.status = 'active'",
        &hash[..],
        now,
        now - IDLE
    )
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::Unauthenticated)?;
    // Once a minute is enough to know the session is alive.
    if now - row.last_seen_at > SignedDuration::from_mins(1) {
        sqlx::query!("update session set last_seen_at = $2 where token_hash = $1", &hash[..], now).execute(&app.db).await?;
    }
    let mfa = match (row.has_totp, row.mfa_passed) {
        (false, _) => Mfa::Off,
        (true, true) => Mfa::Passed,
        (true, false) => Mfa::Pending,
    };
    Ok(Actor::Staff {
        id: row.subject_id,
        session: hash,
        grants: grants_of(&app.db, row.subject_id).await?,
        mfa,
        confirmed_at: row.confirmed_at,
    })
}

/// The answer is the same for a wrong password, an unknown address and a disabled account,
/// and takes the same time.
pub async fn sign_in(app: &App, who: &Who, email: &str, password: String, user_agent: Option<&str>) -> Result<SignedIn> {
    let wrong = || AppError::invalid("bad_credentials", None, "wrong e-mail or password");
    let email = email.trim().to_lowercase();
    if email.len() > MAX_EMAIL {
        return Err(wrong());
    }
    let limits = throttle::sign_in_limits(app, who, &email).await?;
    throttle::attempt(app, &limits).await?;
    let user = sqlx::query!(
        "select id, password_hash, totp_secret is not null as \"has_totp!\" from staff_user where lower(email) = $1 and status = 'active'",
        email
    )
    .fetch_optional(&app.db)
    .await?;
    let ok = password::verify(password, user.as_ref().and_then(|u| u.password_hash.clone())).await;
    let user = user.filter(|_| ok).map(|u| (u.id, u.has_totp));
    app.execute(who, &FinishSignIn { user, limits, email, user_agent: user_agent.map(Into::into) }).await?.ok_or_else(wrong)
}

struct FinishSignIn {
    user: Option<(Uuid, bool)>,
    limits: Vec<throttle::Limit>,
    email: String,
    user_agent: Option<String>,
}
impl Command for FinishSignIn {
    /// `None` rather than an error, otherwise the audit record would be rolled back.
    type Output = Option<SignedIn>;
    const NAME: &'static str = "staff.sign_in";
    const PERMISSION: Permission = Permission::Anyone;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Option<SignedIn>> {
        let Some((user, has_totp)) = self.user else {
            ctx.audit("staff.sign_in_failed", None, Some(json!({ "email": self.email }))).await?;
            return Ok(None);
        };
        throttle::succeeded(&mut *ctx.db, &self.limits).await?;
        throttle::remember(&mut *ctx.db, ctx.who, &self.email, ctx.now).await?;
        let token = open_session(ctx, user, !has_totp, self.user_agent.as_deref()).await?;
        ctx.audit(Self::NAME, Some(("staff", user.to_string())), None).await?;
        Ok(Some(SignedIn { token, needs_code: has_totp }))
    }
}

fn session_of(who: &Who) -> Result<(Uuid, [u8; 32])> {
    match &who.actor {
        Actor::Staff { id, session, .. } => Ok((*id, *session)),
        _ => Err(AppError::Unauthenticated),
    }
}

pub struct SignOut;
impl Command for SignOut {
    type Output = ();
    const NAME: &'static str = "staff.sign_out";
    // Works with a half-open session too.
    const PERMISSION: Permission = Permission::Anyone;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let (_, session) = session_of(ctx.who)?;
        sqlx::query!("delete from session where token_hash = $1", &session[..]).execute(&mut *ctx.db).await?;
        Ok(())
    }
}

pub(crate) async fn close_sessions(db: &mut PgConnection, user: Uuid, except: Option<&[u8; 32]>) -> Result<()> {
    sqlx::query!(
        "delete from session where subject_kind = 'staff' and subject_id = $1 and token_hash is distinct from $2",
        user,
        except.map(|e| e.to_vec())
    )
    .execute(db)
    .await?;
    Ok(())
}
