//! One-time codes from an app and recovery codes.

use super::throttle::{self, Limit};
use super::{close_sessions, session_of, token_hash};
use crate::access::{Permission, Scope, Who};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use rand::Rng;
use rc_infra::totp;
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) fn totp_place(user: Uuid) -> String {
    format!("totp|{user}")
}
fn code_limit(user: Uuid) -> Vec<Limit> {
    vec![Limit::personal(format!("code:{user}"), 5)]
}
fn recovery_hash(code: &str) -> String {
    let clean: String = code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    hex::encode(token_hash(&clean))
}

/// Accepts a code from the app or one of the recovery codes; each works once.
pub async fn enter_code(app: &App, who: &Who, code: &str) -> Result<()> {
    let (user, _) = session_of(who)?;
    throttle::attempt(app, &code_limit(user)).await?;
    if app.execute(who, &EnterCode { code: code.trim().into() }).await? {
        Ok(())
    } else {
        Err(AppError::invalid("bad_code", "code", "wrong code"))
    }
}
struct EnterCode {
    code: String,
}
impl Command for EnterCode {
    type Output = bool;
    const NAME: &'static str = "staff.second_factor";
    const PERMISSION: Permission = Permission::Anyone;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<bool> {
        let (user, session) = session_of(ctx.who)?;
        // The row lock makes "each code works once" hold for parallel requests too.
        let u = sqlx::query!("select totp_secret, totp_last_step, recovery_codes from staff_user where id = $1 for update", user)
            .fetch_one(&mut *ctx.db)
            .await?;
        let Some(sealed) = u.totp_secret else { return Err(AppError::conflict("mfa_off", "two-factor authentication is off")) };
        let secret = ctx.keys.open_blob(&totp_place(user), &sealed)?;
        let recovery = recovery_hash(&self.code);
        let how = if let Some(step) = totp::check(&secret, &self.code, ctx.now.unix(), u.totp_last_step) {
            sqlx::query!("update staff_user set totp_last_step = $2 where id = $1", user, step).execute(&mut *ctx.db).await?;
            "app"
        } else if u.recovery_codes.contains(&recovery) {
            sqlx::query!("update staff_user set recovery_codes = array_remove(recovery_codes, $2) where id = $1", user, recovery)
                .execute(&mut *ctx.db)
                .await?;
            "recovery_code"
        } else {
            ctx.audit("staff.second_factor_failed", Some(("staff", user.to_string())), None).await?;
            return Ok(false);
        };
        throttle::succeeded(&mut *ctx.db, &code_limit(user)).await?;
        sqlx::query!("update session set mfa_passed = true where token_hash = $1", &session[..]).execute(&mut *ctx.db).await?;
        ctx.audit(Self::NAME, Some(("staff", user.to_string())), Some(json!({ "with": how }))).await?;
        Ok(true)
    }
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct TotpOffer {
    /// For typing into the app by hand.
    pub secret: String,
    /// For the QR code.
    pub uri: String,
    /// Send it back with the first code. Nothing is stored until then.
    pub offer: String,
}
pub async fn offer_totp(app: &App, who: &Who) -> Result<TotpOffer> {
    app.authorize(who, Permission::Myself, Scope::All, true).await?;
    let (user, _) = session_of(who)?;
    let email = sqlx::query_scalar!("select email from staff_user where id = $1", user).fetch_one(&app.db).await?;
    let mut secret = [0u8; 20];
    rand::rng().fill_bytes(&mut secret);
    let text = totp::base32(&secret);
    let label: String = email
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b".-_@".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect();
    Ok(TotpOffer {
        uri: format!("otpauth://totp/RustCart:{label}?secret={text}&issuer=RustCart"),
        secret: text,
        offer: BASE64_URL_SAFE_NO_PAD.encode(app.keys.seal_blob(&totp_place(user), &secret)),
    })
}

/// Turns the second factor on (or replaces it) and returns new recovery codes. They are shown once.
pub struct EnableTotp {
    pub offer: String,
    pub code: String,
}
impl Command for EnableTotp {
    type Output = Vec<String>;
    const NAME: &'static str = "staff.mfa_on";
    const PERMISSION: Permission = Permission::Myself;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Vec<String>> {
        let (user, session) = session_of(ctx.who)?;
        let sealed = BASE64_URL_SAFE_NO_PAD.decode(&self.offer).map_err(|_| AppError::invalid("bad_offer", "offer", "start again"))?;
        let secret = ctx.keys.open_blob(&totp_place(user), &sealed).map_err(|_| AppError::invalid("bad_offer", "offer", "start again"))?;
        let Some(step) = totp::check(&secret, self.code.trim(), ctx.now.unix(), None) else {
            return Err(AppError::invalid("bad_code", "code", "wrong code"));
        };
        let codes: Vec<String> = (0..10)
            .map(|_| {
                let c = totp::base32(&rand::random::<[u8; 10]>()).to_lowercase();
                format!("{}-{}-{}", &c[..5], &c[5..10], &c[10..])
            })
            .collect();
        let hashes: Vec<String> = codes.iter().map(|c| recovery_hash(c)).collect();
        sqlx::query!(
            "update staff_user set totp_secret = $2, totp_last_step = $3, recovery_codes = $4 where id = $1",
            user,
            sealed,
            step,
            &hashes
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!("update session set mfa_passed = true where token_hash = $1", &session[..]).execute(&mut *ctx.db).await?;
        close_sessions(&mut *ctx.db, user, Some(&session)).await?;
        ctx.audit(Self::NAME, Some(("staff", user.to_string())), None).await?;
        Ok(codes)
    }
}

pub struct DisableTotp;
impl Command for DisableTotp {
    type Output = ();
    const NAME: &'static str = "staff.mfa_off";
    const PERMISSION: Permission = Permission::Myself;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let (user, _) = session_of(ctx.who)?;
        clear_totp(&mut *ctx.db, user).await?;
        ctx.audit(Self::NAME, Some(("staff", user.to_string())), None).await
    }
}
pub(crate) async fn clear_totp(db: &mut PgConnection, user: Uuid) -> Result<()> {
    sqlx::query!("update staff_user set totp_secret = null, totp_last_step = null, recovery_codes = '{}' where id = $1", user)
        .execute(db)
        .await?;
    Ok(())
}
