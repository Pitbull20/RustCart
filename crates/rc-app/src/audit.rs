use crate::access::{Permission, Scope};
use crate::error::Result;
use crate::exec::{Query, ReadCtx};
use rc_db::Time;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Serialize, utoipa::ToSchema)]
pub struct AuditRecord {
    pub id: Uuid,
    pub at: Time,
    pub actor_kind: String,
    pub actor_id: Option<String>,
    /// The person's name, if a person did it.
    pub actor_name: Option<String>,
    pub action: String,
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    #[schema(value_type = Option<Object>)]
    pub diff: Option<Value>,
    pub ip: Option<String>,
}

/// Newest first.
pub struct ListAudit {
    pub before: Option<Uuid>,
    pub target: Option<(String, String)>,
    pub limit: i64,
}
impl Query for ListAudit {
    type Output = Vec<AuditRecord>;
    const PERMISSION: Permission = Permission::AuditRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<AuditRecord>> {
        let (kind, id) = self.target.clone().unzip();
        Ok(sqlx::query_as!(
            AuditRecord,
            "select a.id, a.at, a.actor_kind, a.actor_id, u.name as \"actor_name?\", a.action, a.target_kind, a.target_id, a.diff, host(a.ip) as ip
             from audit_log a left join staff_user u on a.actor_kind = 'staff' and u.id::text = a.actor_id
             where ($1::uuid is null or a.id < $1) and ($2::text is null or (a.target_kind = $2 and a.target_id = $3))
             order by a.id desc limit $4",
            self.before,
            kind,
            id,
            self.limit.clamp(1, 200)
        )
        .fetch_all(ctx.db)
        .await?)
    }
}
