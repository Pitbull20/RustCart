//! Users of modules in the database, and what their schemas may hold.

use super::CONNECTIONS;
use crate::manifest::Manifest;
use rc_app::AppError;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgPool};

const TEMP_FILES: &str = "64MB";
/// Building an index on a large table sorts it on the disk.
const TEMP_FILES_FOR_MIGRATIONS: &str = "2GB";

/// Roles are common for the whole PostgreSQL cluster, so the name includes the database. Otherwise two
/// installations, or a copy restored for checking, would share one user.
pub(crate) fn role_name(database: &str, id: &str) -> String {
    format!("m_{}", &hex::encode(Sha256::digest(format!("{database}|{id}")))[..24])
}

async fn run(db: &PgPool, sql: String) -> Result<(), AppError> {
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(db).await?;
    Ok(())
}

async fn database(db: &PgPool) -> Result<String, AppError> {
    Ok(sqlx::query_scalar("select current_database()::text").fetch_one(db).await?)
}
async fn role_exists(db: &PgPool, role: &str) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar("select exists (select from pg_roles where rolname = $1)").bind(role).fetch_one(db).await?)
}

/// Creates or repairs the user and the schema. Returns a new password: the old one may be known to the module.
pub async fn provision(db: &PgPool, id: &str) -> Result<String, AppError> {
    let database = database(db).await?;
    let (role, schema) = (role_name(&database, id), Manifest::schema_name(id));
    let password = hex::encode(rand::random::<[u8; 24]>());
    // Names are made of [a-z0-9_] by construction, so quoting is only a second line of defence.
    let mut sql = String::new();
    if !role_exists(db, &role).await? {
        sql += &format!("create role \"{role}\";\n");
    }
    sql += &format!(
        "alter role \"{role}\" with login noinherit connection limit {CONNECTIONS} password '{password}';
         alter role \"{role}\" reset all;
         alter role \"{role}\" in database \"{database}\" reset all;
         alter role \"{role}\" set temp_file_limit = '{TEMP_FILES}';
         revoke execute on function pg_catalog.set_config(text, text, boolean) from \"{role}\";
         comment on role \"{role}\" is '{database} {id}';
         grant \"{role}\" to current_user with inherit true, set true;
         grant connect on database \"{database}\" to \"{role}\";
         create schema if not exists \"{schema}\" authorization \"{role}\";
         grant usage, create on schema \"{schema}\" to \"{role}\";"
    );
    run(db, sql).await?;
    Ok(password)
}
/// More room for temporary files until the next [`provision`].
pub async fn allow_big_sorts(db: &PgPool, id: &str) -> Result<(), AppError> {
    let role = role_name(&database(db).await?, id);
    run(db, format!("alter role \"{role}\" set temp_file_limit = '{TEMP_FILES_FOR_MIGRATIONS}'")).await
}

/// Nobody can log in, the data stays.
pub async fn lock(db: &PgPool, id: &str) -> Result<(), AppError> {
    let role = role_name(&database(db).await?, id);
    if role_exists(db, &role).await? { run(db, format!("alter role \"{role}\" with nologin password null")).await } else { Ok(()) }
}

/// Removes the schema with everything in it, and the user.
pub async fn drop_role(db: &PgPool, id: &str) -> Result<(), AppError> {
    let (role, schema) = (role_name(&database(db).await?, id), Manifest::schema_name(id));
    if role_exists(db, &role).await? {
        run(db, format!("alter role \"{role}\" with nologin")).await?;
        sqlx::query("select pg_terminate_backend(pid) from pg_stat_activity where usename = $1").bind(&role).execute(db).await?;
        run(db, format!("drop schema if exists \"{schema}\" cascade; drop owned by \"{role}\"; drop role \"{role}\"")).await?;
    } else {
        run(db, format!("drop schema if exists \"{schema}\" cascade")).await?;
    }
    Ok(())
}

/// A schema of a module may hold tables, views, indexes, sequences and simple types. Anything else would run
/// code or get in the way when the shop makes or restores a backup. Reads only the catalogue.
pub async fn check_schema(db: &PgPool, id: &str) -> Result<(), String> {
    let role = role_name(&database(db).await.map_err(|e| e.to_string())?, id);
    let extra: Option<String> = sqlx::query_scalar(
        "select what from (
            select 'row level security on ' || c.relname as what from pg_class c
            where c.relnamespace = $1::regnamespace and (c.relrowsecurity or c.relforcerowsecurity)
            union all
            select case c.relkind when 'm' then 'materialized view ' else 'relation ' end || c.relname from pg_class c
            where c.relnamespace = $1::regnamespace and c.relkind not in ('r', 'p', 'v', 'S', 'i', 'I', 'c', 't')
            union all
            select 'function or range type ' || p.proname from pg_proc p where p.pronamespace = $1::regnamespace
            union all
            select 'cast of ' || t.typname from pg_cast c join pg_type t on t.oid in (c.castsource, c.casttarget)
            where t.typnamespace = $1::regnamespace
            union all
            select pg_describe_object(s.classid, s.objid, s.objsubid) from pg_shdepend s
            where s.dbid = (select oid from pg_database where datname = current_database())
              and s.refclassid = 'pg_authid'::regclass and s.refobjid = (select oid from pg_roles where rolname = $2) and s.deptype = 'o'
              and s.classid not in ('pg_class'::regclass, 'pg_type'::regclass, 'pg_namespace'::regclass, 'pg_statistic_ext'::regclass)
         ) x limit 1",
    )
    .bind(Manifest::schema_name(id))
    .bind(role)
    .fetch_optional(db)
    .await
    .map_err(|e| e.to_string())?;
    extra.map_or(Ok(()), |b| Err(format!("migrations leave {b}, which is not allowed")))
}
