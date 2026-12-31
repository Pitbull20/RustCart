//! Schemas of modules in backups.
//!
//! Restoring a schema runs what its author has written: checks, defaults, index expressions. So every schema is
//! restored by its own user, never by the core, and separately, so that a broken one costs only itself.

use crate::guest_db::{self, role_name};
use crate::manager::store_password;
use crate::manifest::Manifest;
use rc_app::{App, AppError, Result};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

pub struct ModuleSchema {
    pub module: String,
    pub schema: String,
}
/// Schemas that exist in this database.
pub async fn schemas(db: &mut PgConnection) -> Result<Vec<ModuleSchema>> {
    let ids: Vec<String> = sqlx::query_scalar("select id from module order by id").fetch_all(&mut *db).await?;
    let there: Vec<String> =
        sqlx::query_scalar("select nspname::text from pg_namespace where starts_with(nspname, 'mod_')").fetch_all(db).await?;
    let all = ids.into_iter().map(|id| ModuleSchema { schema: Manifest::schema_name(&id), module: id });
    Ok(all.filter(|m| there.contains(&m.schema)).collect())
}

/// The user of a module's schema with enough rights to fill it.
pub struct SchemaUser {
    pub name: String,
    pub password: String,
}
/// Creates an empty schema and its user.
pub async fn begin_restore(db: &PgPool, module: &str) -> Result<SchemaUser> {
    let password = guest_db::provision(db, module).await?;
    guest_db::allow_big_sorts(db, module).await?;
    let database: String = sqlx::query_scalar("select current_database()::text").fetch_one(db).await?;
    let name = role_name(&database, module);
    // pg_restore begins with this function. The next `provision` takes it back.
    let grant = format!("grant execute on function pg_catalog.set_config(text, text, boolean) to \"{name}\"");
    sqlx::raw_sql(AssertSqlSafe(grant)).execute(db).await?;
    Ok(SchemaUser { name, password })
}
/// Ordinary limits and a new password, so that the module can work with what has been restored.
pub async fn finish_restore(app: &App, module: &str) -> Result<()> {
    let password = guest_db::provision(&app.db, module).await?;
    store_password(app, module, &password).await?;
    let state: String = sqlx::query_scalar("select state from module where id = $1").bind(module).fetch_one(&app.db).await?;
    if state == "uninstalled" { guest_db::lock(&app.db, module).await } else { Ok(()) }
}
/// The schema could not be restored: the module stays off with an empty one, the shop works.
pub async fn give_up_restore(app: &App, module: &str, why: &str) -> Result<()> {
    sqlx::query("update module set state = 'disabled', last_error = left($2, 2000), updated_at = clock_timestamp() where id = $1 and state <> 'uninstalled'")
        .bind(module)
        .bind(format!("its tables could not be restored from the backup: {}", why.replace('\0', "")))
        .execute(&app.db)
        .await?;
    finish_restore(app, module).await
}

/// Users belong to the whole server, so those of a temporary database outlive it.
pub async fn forget_users(db: &PgPool, database: &str) -> Result<()> {
    let roles: Vec<String> =
        sqlx::query_scalar("select rolname::text from pg_roles where starts_with(shobj_description(oid, 'pg_authid'), $1 || ' ')")
            .bind(database)
            .fetch_all(db)
            .await?;
    for r in roles {
        sqlx::raw_sql(AssertSqlSafe(format!("drop role \"{r}\""))).execute(db).await.map_err(AppError::from)?;
    }
    Ok(())
}
