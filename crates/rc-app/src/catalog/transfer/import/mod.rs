//! Products out of a file. First the file is read and checked as a whole, and the person sees what is going
//! to happen. Then it is applied in the background by portions. A portion, its counters and the place to
//! continue from are one transaction, so a restart neither loses nor repeats anything.

mod apply;
mod read;

pub use apply::ImportPortion;

use crate::access::{Permission, Scope, Who};
use crate::catalog::languages;
use crate::catalog::transfer::columns::{Column, HeaderCell};
use crate::error::{AppError, Result, violated};
use crate::exec::{App, Command, Ctx, Query, ReadCtx};
use crate::queue::NewJob;
use bytes::Bytes;
use jiff::SignedDuration;
use rc_db::Time;
use read::Sheet;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use tokio::sync::Semaphore;
use uuid::Uuid;

pub const MAX_FILE: usize = 64 << 20;
pub const IMPORT: &str = "catalog.import";

#[derive(Serialize, utoipa::ToSchema)]
pub struct ImportView {
    pub id: Uuid,
    pub file_name: String,
    /// `ready` (checked, waits for a decision), `running`, `stuck` (an error of the shop has stopped it, it can be
    /// started again), `done` or `cancelled`.
    pub state: String,
    #[schema(value_type = Vec<HeaderCell>)]
    pub columns: Value,
    /// Lines in the file.
    pub total: i32,
    /// Lines that have been gone through.
    pub processed: i32,
    /// Lines that point to variants which already exist.
    pub existing: i64,
    /// Products.
    pub created: i32,
    pub updated: i32,
    pub unchanged: i32,
    /// Lines with errors, including those found while checking.
    pub failed: i32,
    pub created_at: Time,
    pub finished_at: Option<Time>,
}
async fn view(db: &mut PgConnection, id: Option<Uuid>) -> Result<Vec<ImportView>> {
    Ok(sqlx::query_as!(
        ImportView,
        "select r.id, r.file_name, r.columns, r.total, r.processed, r.created, r.updated, r.unchanged, r.failed, r.created_at, r.finished_at,
            case when r.state = 'running' and exists (select from job j where j.kind = 'catalog.import' and j.status = 'dead' and j.payload->>'run' = r.id::text)
                 then 'stuck' else r.state end as \"state!\",
            case when r.state = 'ready' and $1::uuid is not null then
                (select count(*) from import_row x join variant v on lower(v.sku) = lower(x.data->>'sku') where x.run_id = r.id) else 0 end as \"existing!\"
         from import_run r where $1::uuid is null or r.id = $1 order by r.id desc limit 50",
        id
    )
    .fetch_all(db)
    .await?)
}
/// The last fifty.
pub struct ListImports;
impl Query for ListImports {
    type Output = Vec<ImportView>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ImportView>> {
        view(&mut *ctx.db.acquire().await?, None).await
    }
}
pub struct GetImport {
    pub id: Uuid,
}
impl Query for GetImport {
    type Output = ImportView;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<ImportView> {
        view(&mut *ctx.db.acquire().await?, Some(self.id)).await?.pop().ok_or(AppError::NotFound("import"))
    }
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct ImportRowView {
    /// As a spreadsheet numbers them: the header is line 1.
    pub line: i32,
    /// Cells by column.
    #[schema(value_type = std::collections::BTreeMap<String, String>)]
    pub data: Value,
    #[schema(value_type = Option<ImportRowError>)]
    pub error: Option<Value>,
}
/// How errors of lines look in the API.
#[derive(utoipa::ToSchema)]
#[allow(dead_code)]
pub struct ImportRowError {
    code: String,
    /// Empty if it is about the whole line.
    column: String,
    detail: String,
}
pub struct ListImportRows {
    pub id: Uuid,
    pub only_errors: bool,
    pub after: i32,
}
impl Query for ListImportRows {
    type Output = Vec<ImportRowView>;
    const PERMISSION: Permission = Permission::CatalogRead;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ImportRowView>> {
        Ok(sqlx::query_as!(
            ImportRowView,
            "select line, data, error from import_row where run_id = $1 and line > $2 and (not $3 or error is not null) order by line limit 100",
            self.id,
            self.after,
            self.only_errors
        )
        .fetch_all(ctx.db)
        .await?)
    }
}

/// `variants.3.sku` says nothing to a person who looks at a table, so only the last part is left.
fn explain(e: &AppError) -> Value {
    let column = match e {
        AppError::Invalid { field: Some(f), .. } if f.starts_with("variants.") => f.split('.').skip(2).collect::<Vec<_>>().join(":"),
        AppError::Invalid { field: Some(f), .. } if f.starts_with("translations.") => {
            let mut parts = f.split('.').skip(1);
            let (locale, name) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            format!("{}:{locale}", name.trim_end_matches("_html"))
        }
        AppError::Invalid { field: Some(f), .. } => f.replace("addresses.", "address:"),
        _ => String::new(),
    };
    json!({ "code": e.code(), "column": column, "detail": e.to_string() })
}

/// Reads and checks the file. Nothing in the catalogue changes yet.
pub async fn upload(app: &App, who: &Who, name: &str, data: Bytes) -> Result<Uuid> {
    app.authorize(who, Permission::CatalogWrite, Scope::All, false).await?;
    if data.len() > MAX_FILE {
        return Err(AppError::invalid("too_large", "file", format!("up to {} MB", MAX_FILE >> 20)));
    }
    let mut db = app.db.acquire().await?;
    let l = languages(&mut db).await?;
    let currency =
        sqlx::query_scalar!("select default_currency as \"c!: String\" from store order by id limit 1").fetch_one(&mut *db).await?;
    drop(db);
    // Reading takes several times more memory than the file itself.
    static ONE: Semaphore = Semaphore::const_new(1);
    let _turn = ONE.acquire().await.map_err(AppError::internal)?;
    let sheet = tokio::task::spawn_blocking(move || read::read(&data, &l, &currency)).await.map_err(AppError::internal)??;
    let id = Uuid::now_v7();
    app.execute(who, &Keep { id, name: name.chars().filter(|c| !c.is_control()).take(200).collect(), sheet }).await?;
    Ok(id)
}
struct Keep {
    id: Uuid,
    name: String,
    sheet: Sheet,
}
impl Command for Keep {
    type Output = ();
    const NAME: &'static str = "import.upload";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        // Files that nobody has started are of no use to anybody, and there may be a lot of lines in them.
        sqlx::query!(
            "delete from import_run where state = 'ready' and (created_by = $1 or created_at < $2)",
            ctx.who.actor.staff_id(),
            ctx.now - SignedDuration::from_hours(24)
        )
        .execute(&mut *ctx.db)
        .await?;
        sqlx::query!(
            "insert into import_run (id, file_name, columns, total, failed, created_by, created_at) values ($1, $2, $3, $4, $5, $6, $7)",
            self.id,
            self.name,
            serde_json::to_value(&self.sheet.columns)?,
            self.sheet.lines.len() as i32,
            self.sheet.lines.iter().filter(|l| l.error.is_some()).count() as i32,
            ctx.who.actor.staff_id(),
            ctx.now
        )
        .execute(&mut *ctx.db)
        .await?;
        for part in self.sheet.lines.chunks(5000) {
            let lines: Vec<i32> = part.iter().map(|l| l.line).collect();
            let items: Vec<&str> = part.iter().map(|l| l.item.as_str()).collect();
            let data = part.iter().map(|l| serde_json::to_value(self.sheet.data(l))).collect::<Result<Vec<Value>, _>>()?;
            let errors: Vec<Option<Value>> = part.iter().map(|l| l.error.clone()).collect();
            sqlx::query(
                "insert into import_row (run_id, line, item, data, error)
                 select $1, * from unnest($2::int[], $3::text[], $4::jsonb[], $5::jsonb[])",
            )
            .bind(self.id)
            .bind(lines)
            .bind(items)
            .bind(data)
            .bind(errors)
            .execute(&mut *ctx.db)
            .await?;
        }
        let what = json!({ "file": self.name, "lines": self.sheet.lines.len() });
        ctx.audit(Self::NAME, Some(("import", self.id.to_string())), Some(what)).await
    }
}

pub struct StartImport {
    pub id: Uuid,
}
impl Command for StartImport {
    type Output = ();
    const NAME: &'static str = "import.start";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let columns = sqlx::query_scalar!("select columns from import_run where id = $1 for update", self.id)
            .fetch_optional(&mut *ctx.db)
            .await?
            .ok_or(AppError::NotFound("import"))?;
        // The work goes on in the name of the shop, so the rights of the person are checked here.
        let columns: Vec<HeaderCell> = serde_json::from_value(columns)?;
        let prices = columns.iter().any(|c| matches!(c.column, Some(Column::Price(_) | Column::OldPrice(_))));
        if prices && !ctx.who.actor.may(Permission::PriceWrite, Scope::All) {
            return Err(AppError::Denied(Permission::PriceWrite));
        }
        if columns.iter().any(|c| c.column == Some(Column::Stock)) && !ctx.who.actor.may(Permission::StockWrite, Scope::All) {
            return Err(AppError::Denied(Permission::StockWrite));
        }
        // An import that an error has stopped may be started again: it goes on from the same place.
        let stuck = sqlx::query!(
            "update job set status = 'done' where kind = 'catalog.import' and status = 'dead' and payload->>'run' = $1::uuid::text",
            self.id
        )
        .execute(&mut *ctx.db)
        .await?;
        let n = sqlx::query!(
            "update import_run set state = 'running' where id = $1 and (state = 'ready' or (state = 'running' and $2))",
            self.id,
            stuck.rows_affected() > 0
        )
        .execute(&mut *ctx.db)
        .await
        .map_err(|e| match violated(&e) {
            Some("import_run_running") => AppError::conflict("import_is_running", "wait until the present import ends, or stop it"),
            _ => e.into(),
        })?;
        if n.rows_affected() == 0 {
            return Err(AppError::conflict("already_started", "this file has already been imported"));
        }
        next(ctx, self.id).await?;
        ctx.audit(Self::NAME, Some(("import", self.id.to_string())), None).await
    }
}
async fn next(ctx: &mut Ctx<'_>, id: Uuid) -> Result<()> {
    ctx.enqueue(NewJob::new(IMPORT, json!({ "run": id })).unique(format!("import:{id}"))).await.map(|_| ())
}
/// What has been done stays done.
pub struct CancelImport {
    pub id: Uuid,
}
impl Command for CancelImport {
    type Output = ();
    const NAME: &'static str = "import.cancel";
    const PERMISSION: Permission = Permission::CatalogWrite;
    fn scope(&self) -> Scope {
        Scope::All
    }
    async fn run(&self, ctx: &mut Ctx<'_>) -> Result<()> {
        let n = sqlx::query!(
            "update import_run set state = 'cancelled', finished_at = $2 where id = $1 and state in ('ready', 'running')",
            self.id,
            ctx.now
        )
        .execute(&mut *ctx.db)
        .await?;
        if n.rows_affected() == 0 {
            return Err(AppError::conflict("already_finished", "there is nothing to stop"));
        }
        ctx.audit(Self::NAME, Some(("import", self.id.to_string())), None).await
    }
}
