//! Staff, roles and who may do what.

use crate::access::{EVERYTHING, Permission, Scope};
use crate::auth::{clear_totp, close_sessions, grants_of, issue_link, normalize_email};
use crate::error::{AppError, Result, violated};
use crate::exec::{Command, Ctx, Query, ReadCtx};
use rc_db::Time;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) fn check_name(raw: &str) -> Result<String> {
    let n = raw.trim();
    if n.is_empty() || n.chars().count() > 200 { Err(AppError::invalid("bad_name", "name", "1 to 200 characters")) } else { Ok(n.into()) }
}

/// A role given for everything, one store or one vendor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RoleGrant {
    pub role_id: Uuid,
    pub store_id: Option<Uuid>,
    pub vendor_id: Option<Uuid>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct StaffView {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    /// `invited`, `active` or `disabled`.
    pub status: String,
    pub mfa: bool,
    pub grants: Vec<RoleGrant>,
    pub created_at: Time,
}

/// For the command line, where people are named by address.
pub async fn find(app: &crate::App, email: &str) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar!("select id from staff_user where lower(email) = lower($1)", email.trim()).fetch_optional(&app.db).await?)
}

/// E-mail and name for the person's own profile.
pub async fn name_of(app: &crate::App, id: Uuid) -> Result<(String, String)> {
    let u = sqlx::query!("select email, name from staff_user where id = $1", id)
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::Unauthenticated)?;
    Ok((u.email, u.name))
}

pub struct ListStaff;
impl Query for ListStaff {
    type Output = Vec<StaffView>;
    const PERMISSION: Permission = Permission::StaffRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<StaffView>> {
        let mut grants =
            sqlx::query!("select user_id, role_id, store_id, vendor_id from staff_grant order by id").fetch_all(ctx.db).await?;
        let users = sqlx::query!(
            "select id, email, name, status, totp_secret is not null as \"mfa!\", created_at from staff_user order by name, id"
        )
        .fetch_all(ctx.db)
        .await?;
        Ok(users
            .into_iter()
            .map(|u| StaffView {
                grants: grants
                    .extract_if(.., |g| g.user_id == u.id)
                    .map(|g| RoleGrant { role_id: g.role_id, store_id: g.store_id, vendor_id: g.vendor_id })
                    .collect(),
                id: u.id,
                email: u.email,
                name: u.name,
                status: u.status,
                mfa: u.mfa,
                created_at: u.created_at,
            })
            .collect())
    }
}

/// Replaces the grants. Nobody gives more than they have.
async fn set_grants(ctx: &mut Ctx<'_>, user: Uuid, grants: &[RoleGrant]) -> Result<()> {
    for g in grants {
        let role = sqlx::query_scalar!("select permissions from staff_role where id = $1", g.role_id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("role"))?;
        if !ctx.who.actor.may_delegate(&role, g.store_id, g.vendor_id) {
            return Err(AppError::invalid("cannot_delegate", "grants", "the role allows more than you may do yourself"));
        }
    }
    sqlx::query!("delete from staff_grant where user_id = $1", user).execute(&mut *ctx.db).await?;
    for g in grants {
        sqlx::query!(
            "insert into staff_grant (id, user_id, role_id, store_id, vendor_id) values ($1, $2, $3, $4, $5) on conflict do nothing",
            Uuid::now_v7(),
            user,
            g.role_id,
            g.store_id,
            g.vendor_id
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| if violated(&e).is_some() { AppError::NotFound("store or vendor") } else { e.into() })?;
    }
    Ok(())
}

/// Someone stronger than you is off limits: otherwise resetting the owner's password would make you the owner.
async fn must_outrank(ctx: &mut Ctx<'_>, user: Uuid) -> Result<()> {
    for g in grants_of(&mut *ctx.db, user).await? {
        if !ctx.who.actor.may_delegate(&g.permissions, g.store, g.vendor) {
            return Err(AppError::invalid("outranks_you", None, "this person has rights you do not have"));
        }
    }
    Ok(())
}

/// Locks the grants so that two owners cannot remove each other at the same moment.
async fn must_leave_an_owner(db: &mut PgConnection) -> Result<()> {
    let left = sqlx::query_scalar!(
        "select exists (select from staff_grant g join staff_role r on r.id = g.role_id join staff_user u on u.id = g.user_id
                        where u.status = 'active' and g.store_id is null and g.vendor_id is null and $1 = any(r.permissions)) as \"e!\"",
        EVERYTHING
    )
    .fetch_one(db)
    .await?;
    if left { Ok(()) } else { Err(AppError::conflict("last_owner", "somebody must keep full access")) }
}
async fn lock_grants(db: &mut PgConnection) -> Result<()> {
    sqlx::query!("lock table staff_grant in share row exclusive mode").execute(db).await?;
    Ok(())
}

pub struct InviteStaff {
    pub email: String,
    pub name: String,
    pub grants: Vec<RoleGrant>,
}
impl Command for InviteStaff {
    /// The person and the token of the invitation link.
    type Output = (Uuid, String);
    const NAME: &'static str = "staff.invite";
    const PERMISSION: Permission = Permission::StaffWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<(Uuid, String)> {
        let (id, email, name) = (Uuid::now_v7(), normalize_email(&self.email)?, check_name(&self.name)?);
        sqlx::query!("insert into staff_user (id, email, name, status) values ($1, $2, $3, 'invited')", id, email, name)
            .execute(&mut *ctx.db)
            .await
            .map_err(|e| match violated(&e) {
                Some("staff_user_email") => AppError::invalid("email_taken", "email", "already a member of staff"),
                _ => e.into(),
            })?;
        set_grants(ctx, id, &self.grants).await?;
        let token = issue_link(ctx, "invite", Some(id)).await?;
        ctx.audit(Self::NAME, Some(("staff", id.to_string())), Some(json!({ "email": email, "grants": self.grants }))).await?;
        Ok((id, token))
    }
}

/// `None` leaves the field as it is.
#[derive(Default)]
pub struct UpdateStaff {
    pub id: Uuid,
    pub name: Option<String>,
    pub grants: Option<Vec<RoleGrant>>,
    pub disabled: Option<bool>,
}
impl Command for UpdateStaff {
    type Output = ();
    const NAME: &'static str = "staff.update";
    const PERMISSION: Permission = Permission::StaffWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        lock_grants(&mut *ctx.db).await?;
        let old = sqlx::query!("select name, status from staff_user where id = $1 for update", self.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("staff member"))?;
        must_outrank(ctx, self.id).await?;
        let mut diff = serde_json::Map::new();
        if let Some(name) = &self.name {
            let name = check_name(name)?;
            sqlx::query!("update staff_user set name = $2 where id = $1", self.id, name).execute(&mut *ctx.db).await?;
            diff.insert("name".into(), json!({ "from": old.name, "to": name }));
        }
        if let Some(grants) = &self.grants {
            set_grants(ctx, self.id, grants).await?;
            diff.insert("grants".into(), json!(grants));
        }
        if let Some(disabled) = self.disabled {
            if disabled {
                close_sessions(&mut *ctx.db, self.id, None).await?;
                sqlx::query!("delete from auth_token where user_id = $1", self.id).execute(&mut *ctx.db).await?;
            }
            // Someone who has never set a password goes back to being invited.
            let status = sqlx::query_scalar!(
                "update staff_user set status = case when $2 then 'disabled' when password_hash is null then 'invited' else 'active' end
                 where id = $1 returning status",
                self.id,
                disabled
            )
            .fetch_one(&mut *ctx.db)
            .await?;
            diff.insert("status".into(), json!({ "from": old.status, "to": status }));
        }
        must_leave_an_owner(&mut *ctx.db).await?;
        ctx.audit(Self::NAME, Some(("staff", self.id.to_string())), Some(diff.into())).await
    }
}

/// A new link: for an invitation that has expired or a forgotten password. Optionally drops the
/// second factor of a person who has lost the phone and the recovery codes.
pub struct ResetAccess {
    pub id: Uuid,
    pub drop_mfa: bool,
}
impl Command for ResetAccess {
    type Output = String;
    const NAME: &'static str = "staff.reset_access";
    const PERMISSION: Permission = Permission::StaffWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<String> {
        let status = sqlx::query_scalar!("select status from staff_user where id = $1 for update", self.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("staff member"))?;
        must_outrank(ctx, self.id).await?;
        let kind = match status.as_str() {
            "disabled" => return Err(AppError::conflict("disabled", "enable the account first")),
            "invited" => "invite",
            _ => "password_reset",
        };
        if self.drop_mfa {
            clear_totp(&mut *ctx.db, self.id).await?;
            close_sessions(&mut *ctx.db, self.id, None).await?;
        }
        let token = issue_link(ctx, kind, Some(self.id)).await?;
        ctx.audit(Self::NAME, Some(("staff", self.id.to_string())), Some(json!({ "drop_mfa": self.drop_mfa }))).await?;
        Ok(token)
    }
}

// ---------- Roles ----------

#[derive(Serialize, utoipa::ToSchema)]
pub struct RoleView {
    pub id: Uuid,
    pub name: String,
    pub permissions: Vec<String>,
    /// How many people have it.
    pub members: i64,
}
pub struct ListRoles;
impl Query for ListRoles {
    type Output = Vec<RoleView>;
    const PERMISSION: Permission = Permission::StaffRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<RoleView>> {
        Ok(sqlx::query_as!(
            RoleView,
            "select id, name, permissions, (select count(distinct user_id) from staff_grant g where g.role_id = r.id) as \"members!\"
             from staff_role r order by name"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

/// Creates a role, or changes it if `id` is given.
pub struct SaveRole {
    pub id: Option<Uuid>,
    pub name: String,
    pub permissions: Vec<String>,
}
impl Command for SaveRole {
    type Output = Uuid;
    const NAME: &'static str = "role.save";
    const PERMISSION: Permission = Permission::StaffWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<Uuid> {
        let name = check_name(&self.name)?;
        let mut wanted = self.permissions.clone();
        wanted.sort();
        wanted.dedup();
        for p in &wanted {
            // Rights of modules look like `module:acme.nova-post:labels.read`.
            let known = p == EVERYTHING || Permission::ALL.iter().any(|k| k.key() == p) || (p.starts_with("module:") && p.len() <= 200);
            if !known {
                return Err(AppError::invalid("unknown_permission", "permissions", format!("no permission {p}")));
            }
        }
        lock_grants(&mut *ctx.db).await?;
        let old = match self.id {
            Some(id) => sqlx::query_scalar!("select permissions from staff_role where id = $1 for update", id)
                .fetch_optional(&mut *ctx.db)
                .await?
                .ok_or(AppError::NotFound("role"))?,
            None => Vec::new(),
        };
        // Both sides matter: changing a role changes the rights of everybody who has it.
        if !ctx.who.actor.may_delegate(&wanted, None, None) || !ctx.who.actor.may_delegate(&old, None, None) {
            return Err(AppError::invalid("cannot_delegate", "permissions", "the role allows more than you may do yourself"));
        }
        let id = self.id.unwrap_or_else(Uuid::now_v7);
        sqlx::query!(
            "insert into staff_role (id, name, permissions) values ($1, $2, $3)
             on conflict (id) do update set name = excluded.name, permissions = excluded.permissions",
            id,
            name,
            &wanted
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| match violated(&e) {
            Some("staff_role_name_key") => AppError::invalid("name_taken", "name", "a role with this name exists"),
            _ => e.into(),
        })?;
        must_leave_an_owner(&mut *ctx.db).await?;
        ctx.audit(Self::NAME, Some(("role", id.to_string())), Some(json!({ "name": name, "from": old, "to": wanted }))).await?;
        Ok(id)
    }
}

pub struct DeleteRole {
    pub id: Uuid,
}
impl Command for DeleteRole {
    type Output = ();
    const NAME: &'static str = "role.delete";
    const PERMISSION: Permission = Permission::StaffWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let name = sqlx::query_scalar!("delete from staff_role where id = $1 returning name", self.id)
            .fetch_optional(&mut *ctx.db)
            .await
            .map_err(|e| {
                if violated(&e).is_some() { AppError::conflict("role_in_use", "take the role away from people first") } else { e.into() }
            })?
            .ok_or(AppError::NotFound("role"))?;
        ctx.audit(Self::NAME, Some(("role", self.id.to_string())), Some(json!({ "name": name }))).await
    }
}
