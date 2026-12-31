//! Keys for integrations. A key looks like `rck_<prefix>_<secret>`; only the hash of the secret is stored.

use crate::access::{Actor, Grant, Permission, Scope, Who};
use crate::auth::{new_token, token_hash};
use crate::error::{AppError, Result};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use jiff::SignedDuration;
use rc_db::Time;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct ApiClientView {
    pub id: Uuid,
    pub name: String,
    pub key_prefix: String,
    pub permissions: Vec<String>,
    pub store_id: Option<Uuid>,
    /// Name of the person who made the key. It keeps working after they have left, because the integration needs it.
    pub created_by: Option<String>,
    /// That person can no longer sign in, but may have a copy of the key.
    pub creator_left: bool,
    pub created_at: Time,
    pub last_used_at: Option<Time>,
    pub expires_at: Option<Time>,
    pub revoked_at: Option<Time>,
}
pub struct ListApiClients;
impl Query for ListApiClients {
    type Output = Vec<ApiClientView>;
    const PERMISSION: Permission = Permission::StaffRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ApiClientView>> {
        Ok(sqlx::query_as!(
            ApiClientView,
            "select c.id, c.name, c.key_prefix, c.permissions, c.store_id, u.name as \"created_by?\", coalesce(u.status = 'disabled', false) as \"creator_left!\",
                c.created_at, c.last_used_at, c.expires_at, c.revoked_at
             from api_client c left join staff_user u on u.id = c.created_by order by c.id desc"
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

pub struct CreateApiClient {
    pub name: String,
    pub permissions: Vec<String>,
    pub store_id: Option<Uuid>,
    pub expires_at: Option<Time>,
}
impl Command for CreateApiClient {
    /// The id and the key. The key is shown once.
    type Output = (Uuid, String);
    const NAME: &'static str = "api_client.create";
    const PERMISSION: Permission = Permission::ApiClientWrite;
    const CONFIRM: bool = true;
    fn scope(&self) -> Scope {
        self.store_id.map_or(Scope::All, Scope::Store)
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<(Uuid, String)> {
        let name = crate::staff::check_name(&self.name)?;
        if self.permissions.is_empty() || !self.permissions.iter().all(|p| Permission::ALL.iter().any(|k| k.key() == p)) {
            return Err(AppError::invalid("unknown_permission", "permissions", "list exact permissions"));
        }
        if !ctx.who.actor.may_delegate(&self.permissions, self.store_id, None) {
            return Err(AppError::invalid("cannot_delegate", "permissions", "the key allows more than you may do yourself"));
        }
        let (id, secret) = (Uuid::now_v7(), new_token());
        let prefix = hex::encode(rand::random::<[u8; 5]>());
        sqlx::query!(
            "insert into api_client (id, name, key_prefix, key_hash, permissions, store_id, created_by, expires_at) values ($1, $2, $3, $4, $5, $6, $7, $8)",
            id,
            name,
            prefix,
            &token_hash(&secret)[..],
            &self.permissions,
            self.store_id,
            ctx.who.actor.staff_id(),
            self.expires_at
        )
        .execute(&mut *ctx.db)
        .await?;
        ctx.audit(Self::NAME, Some(("api_client", id.to_string())), Some(json!({ "name": name, "permissions": self.permissions }))).await?;
        Ok((id, format!("rck_{prefix}_{secret}")))
    }
}

pub struct RevokeApiClient {
    pub id: Uuid,
}
impl Command for RevokeApiClient {
    type Output = ();
    const NAME: &'static str = "api_client.revoke";
    const PERMISSION: Permission = Permission::ApiClientWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let name = sqlx::query_scalar!(
            "update api_client set revoked_at = $2 where id = $1 and revoked_at is null returning name",
            self.id,
            ctx.now
        )
        .fetch_optional(&mut *ctx.db)
        .await?
        .ok_or(AppError::NotFound("key"))?;
        ctx.audit(Self::NAME, Some(("api_client", self.id.to_string())), Some(json!({ "name": name }))).await
    }
}

pub async fn authenticate(app: &App, who: &Who, key: &str) -> Result<Actor> {
    let (prefix, secret) = key.strip_prefix("rck_").and_then(|k| k.split_once('_')).ok_or(AppError::Unauthenticated)?;
    let now = app.now();
    let c = sqlx::query!(
        "select id, key_hash, permissions, store_id, vendor_id, last_used_at, ip_allow = '{}' or $3 <<= any(ip_allow) as \"from_allowed_ip\"
         from api_client where key_prefix = $1 and revoked_at is null and (expires_at is null or expires_at > $2)",
        prefix,
        now,
        who.ip.map(sqlx::types::ipnetwork::IpNetwork::from)
    )
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::Unauthenticated)?;
    // Hashes of a random secret are compared, so timing tells nothing useful.
    if c.key_hash != token_hash(secret) || c.from_allowed_ip != Some(true) {
        return Err(AppError::Unauthenticated);
    }
    if c.last_used_at.is_none_or(|t| now - t > SignedDuration::from_mins(1)) {
        sqlx::query!("update api_client set last_used_at = $2 where id = $1", c.id, now).execute(&app.db).await?;
    }
    Ok(Actor::Api { id: c.id, grant: Grant { permissions: c.permissions, store: c.store_id, vendor: c.vendor_id } })
}
