//! One-time links: creating the owner, invitations, password resets.

use super::{SignedIn, check_password, close_sessions, grants_of, new_token, normalize_email, open_session, token_hash};
use crate::access::{EVERYTHING, Permission, Scope, Who, may_delegate};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx};
use jiff::SignedDuration;
use rc_infra::password;
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

const LIFETIME: SignedDuration = SignedDuration::from_hours(24 * 3);

pub(crate) async fn issue_link(ctx: &mut Ctx<'_>, kind: &str, user: Option<Uuid>) -> Result<String> {
    // A new link cancels the previous one.
    sqlx::query!("delete from auth_token where kind = $1 and user_id is not distinct from $2", kind, user).execute(&mut *ctx.db).await?;
    let token = new_token();
    sqlx::query!(
        "insert into auth_token (token_hash, kind, user_id, issued_by, expires_at) values ($1, $2, $3, $4, $5)",
        &token_hash(&token)[..],
        kind,
        user,
        ctx.who.actor.staff_id(),
        ctx.now + LIFETIME
    )
    .execute(&mut *ctx.db)
    .await?;
    Ok(token)
}

/// On a fresh installation returns the link token for creating the owner. `None` once there is anyone.
pub async fn setup_token(app: &App) -> Result<Option<String>> {
    if sqlx::query_scalar!("select exists (select from staff_user) as \"e!\"").fetch_one(&app.db).await? {
        return Ok(None);
    }
    app.execute(&Who::system(), &IssueSetup).await.map(Some)
}
struct IssueSetup;
impl Command for IssueSetup {
    type Output = String;
    const NAME: &'static str = "system.setup_link";
    const PERMISSION: Permission = Permission::System;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<String> {
        issue_link(ctx, "setup", None).await
    }
}

/// What the link is for, or an error if it is used up or expired.
#[derive(Serialize, utoipa::ToSchema)]
pub struct LinkInfo {
    /// `setup`, `invite` or `password_reset`.
    pub kind: String,
    pub email: Option<String>,
    pub name: Option<String>,
}
pub async fn link_info(app: &App, token: &str) -> Result<LinkInfo> {
    sqlx::query_as!(
        LinkInfo,
        "select t.kind, u.email as \"email?\", u.name as \"name?\" from auth_token t left join staff_user u on u.id = t.user_id
         where t.token_hash = $1 and t.expires_at > $2",
        &token_hash(token)[..],
        app.now()
    )
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::NotFound("link"))
}

/// Uses the link: creates the owner, or sets the password of the invited person. Signs in.
pub async fn use_link(
    app: &App,
    who: &Who,
    token: &str,
    password: String,
    owner: Option<(String, String)>,
    user_agent: Option<&str>,
) -> Result<SignedIn> {
    check_password(&password)?;
    link_info(app, token).await?;
    let hash = password::hash(password).await;
    let owner = owner.map(|(email, name)| Ok::<_, AppError>((normalize_email(&email)?, crate::staff::check_name(&name)?))).transpose()?;
    app.execute(who, &UseLink { token: token_hash(token), hash, owner, user_agent: user_agent.map(Into::into) }).await
}
struct UseLink {
    token: [u8; 32],
    hash: String,
    owner: Option<(String, String)>,
    user_agent: Option<String>,
}
impl Command for UseLink {
    type Output = SignedIn;
    const NAME: &'static str = "staff.link_used";
    const PERMISSION: Permission = Permission::Anyone;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<SignedIn> {
        // Deleting is what makes the link one-time: of two parallel requests only one gets the row.
        let link = sqlx::query!(
            "delete from auth_token where token_hash = $1 and expires_at > $2 returning kind, user_id, issued_by",
            &self.token[..],
            ctx.now
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or(AppError::NotFound("link"))?;
        let user = match link.user_id {
            Some(u) => {
                issuer_still_outranks(&mut *ctx.db, link.issued_by, u).await?;
                let n = sqlx::query!(
                    "update staff_user set password_hash = $2, status = 'active' where id = $1 and status <> 'disabled'",
                    u,
                    self.hash
                )
                .execute(&mut *ctx.db)
                .await?;
                if n.rows_affected() == 0 {
                    return Err(AppError::NotFound("link"));
                }
                close_sessions(&mut *ctx.db, u, None).await?;
                u
            }
            None => {
                let (email, name) = self.owner.as_ref().ok_or(AppError::invalid("required", "email", "the owner needs an e-mail"))?;
                sqlx::query!("lock table staff_user in share row exclusive mode").execute(&mut *ctx.db).await?;
                if sqlx::query_scalar!("select exists (select from staff_user) as \"e!\"").fetch_one(&mut *ctx.db).await? {
                    return Err(AppError::conflict("already_set_up", "the owner already exists"));
                }
                create_owner(&mut *ctx.db, email, name, &self.hash).await?
            }
        };
        // The second factor survives a password reset: otherwise a stolen link would be enough.
        let has_totp = sqlx::query_scalar!("select totp_secret is not null as \"t!\" from staff_user where id = $1", user)
            .fetch_one(&mut *ctx.db)
            .await?;
        let token = open_session(ctx, user, !has_totp, self.user_agent.as_deref()).await?;
        ctx.audit(Self::NAME, Some(("staff", user.to_string())), Some(json!({ "kind": link.kind }))).await?;
        Ok(SignedIn { token, needs_code: has_totp })
    }
}

/// Whoever issued the link may still hold a copy of it. If the person has been given more rights since then,
/// or the issuer has lost theirs, the old link would open more than the issuer is allowed to.
async fn issuer_still_outranks(db: &mut PgConnection, issuer: Option<Uuid>, user: Uuid) -> Result<()> {
    // Links from the command line have no issuer: whoever runs it owns the server.
    let Some(issuer) = issuer else { return Ok(()) };
    let active =
        sqlx::query_scalar!("select status = 'active' as \"a!\" from staff_user where id = $1", issuer).fetch_one(&mut *db).await?;
    let has = grants_of(&mut *db, issuer).await?;
    let outranks = grants_of(&mut *db, user).await?.iter().all(|g| may_delegate(&has, &g.permissions, g.store, g.vendor));
    if active && outranks { Ok(()) } else { Err(AppError::NotFound("link")) }
}

async fn create_owner(db: &mut PgConnection, email: &str, name: &str, hash: &str) -> Result<Uuid> {
    let user = Uuid::now_v7();
    sqlx::query!("insert into staff_user (id, email, name, password_hash) values ($1, $2, $3, $4)", user, email, name, hash)
        .execute(&mut *db)
        .await?;
    let role = sqlx::query_scalar!(
        "insert into staff_role (id, name, permissions) values ($1, 'Owner', array[$2]) on conflict (name) do update set permissions = excluded.permissions returning id",
        Uuid::now_v7(),
        EVERYTHING
    )
    .fetch_one(&mut *db)
    .await?;
    sqlx::query!("insert into staff_grant (id, user_id, role_id) values ($1, $2, $3)", Uuid::now_v7(), user, role).execute(db).await?;
    Ok(user)
}
