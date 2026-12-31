//! A signed-in person proves it is still them, or changes the password.

use super::throttle::{self, Limit};
use super::{check_password, close_sessions, session_of};
use crate::access::{Permission, Scope, Who};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use rc_infra::password;
use uuid::Uuid;

fn limit(user: Uuid) -> Vec<Limit> {
    vec![Limit::personal(format!("confirm:{user}"), 5)]
}
async fn own_password_is(app: &App, who: &Who, password: String) -> Result<Uuid> {
    app.authorize(who, Permission::Myself, Scope::All, false).await?;
    let (user, _) = session_of(who)?;
    throttle::attempt(app, &limit(user)).await?;
    let hash = sqlx::query_scalar!("select password_hash from staff_user where id = $1", user).fetch_one(&app.db).await?;
    if !password::verify(password, hash).await {
        app.execute(who, &WrongPassword).await?;
        return Err(AppError::invalid("bad_password", "password", "wrong password"));
    }
    Ok(user)
}
/// Leaves a trace in the audit log.
struct WrongPassword;
impl Command for WrongPassword {
    type Output = ();
    const NAME: &'static str = "staff.confirm_failed";
    const PERMISSION: Permission = Permission::Myself;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, _: &mut Ctx<'_>) -> Result<()> {
        Ok(())
    }
}

/// "It is still me": opens dangerous commands for a while.
pub async fn confirm(app: &App, who: &Who, password: String) -> Result<()> {
    own_password_is(app, who, password).await?;
    app.execute(who, &Confirmed).await
}
struct Confirmed;
impl Command for Confirmed {
    type Output = ();
    const NAME: &'static str = "staff.confirm";
    const PERMISSION: Permission = Permission::Myself;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let (user, session) = session_of(ctx.who)?;
        throttle::succeeded(&mut *ctx.db, &limit(user)).await?;
        sqlx::query!("update session set confirmed_at = $2 where token_hash = $1", &session[..], ctx.now).execute(&mut *ctx.db).await?;
        Ok(())
    }
}

/// Changing the password signs out all other devices.
pub async fn change_password(app: &App, who: &Who, old: String, new: String) -> Result<()> {
    check_password(&new)?;
    let user = own_password_is(app, who, old).await?;
    let (_, session) = session_of(who)?;
    app.execute(who, &SetPassword { user, hash: password::hash(new).await, keep: session }).await
}
struct SetPassword {
    user: Uuid,
    hash: String,
    keep: [u8; 32],
}
impl Command for SetPassword {
    type Output = ();
    const NAME: &'static str = "staff.password_changed";
    const PERMISSION: Permission = Permission::Myself;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        sqlx::query!("update staff_user set password_hash = $2 where id = $1", self.user, self.hash).execute(&mut *ctx.db).await?;
        throttle::succeeded(&mut *ctx.db, &limit(self.user)).await?;
        close_sessions(&mut *ctx.db, self.user, Some(&self.keep)).await?;
        ctx.audit(Self::NAME, Some(("staff", self.user.to_string())), None).await
    }
}
