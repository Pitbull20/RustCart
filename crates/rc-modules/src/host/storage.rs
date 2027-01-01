//! Key-value storage and the module's own tables.

use super::{Env, State, trouble, uuid};
use crate::bindings::host::{db, kv};
use std::time::Duration;
use wasmtime::Result;

const KV_VALUE: usize = 256 << 10;
const KV_KEYS: i64 = 100_000;
const KV_TOTAL: i64 = 16 << 20;
const DB_LIMIT: Duration = Duration::from_secs(2);

impl kv::Host for State {
    async fn get(&mut self, store: Option<String>, key: String) -> Result<Option<Vec<u8>>> {
        let (env, _permit) = self.core_db().await?;
        if !env.manifest.permissions.kv {
            return Ok(None);
        }
        let v = sqlx::query_scalar!(
            "select value from module_kv where module_id = $1 and store_id is not distinct from $2 and key = $3 and (expires_at is null or expires_at > now())",
            env.manifest.id,
            store.as_deref().and_then(uuid),
            key
        );
        v.fetch_optional(&env.app.db).await.map_err(trouble)
    }
    async fn set(
        &mut self,
        store: Option<String>,
        key: String,
        value: Vec<u8>,
        ttl: Option<u32>,
    ) -> Result<std::result::Result<(), String>> {
        let (env, _permit) = self.core_db().await?;
        if let Err(e) = kv_fits(&env, &key, value.len()).await? {
            return Ok(Err(e));
        }
        sqlx::query!(
            "insert into module_kv (module_id, store_id, key, value, expires_at) values ($1, $2, $3, $4, now() + $5 * interval '1 second')
             on conflict (module_id, store_id, key) do update set value = excluded.value, expires_at = excluded.expires_at",
            env.manifest.id,
            store.as_deref().and_then(uuid),
            key,
            value,
            ttl.map(f64::from)
        )
        .execute(&env.app.db)
        .await
        .map_err(trouble)?;
        Ok(Ok(()))
    }
    async fn compare_and_set(
        &mut self,
        store: Option<String>,
        key: String,
        expected: Option<Vec<u8>>,
        value: Vec<u8>,
    ) -> Result<std::result::Result<bool, String>> {
        let (env, _permit) = self.core_db().await?;
        if let Err(e) = kv_fits(&env, &key, value.len()).await? {
            return Ok(Err(e));
        }
        let (id, store, db) = (&env.manifest.id, store.as_deref().and_then(uuid), &env.app.db);
        let changed = match expected {
            // An expired value counts as absent.
            None => {
                sqlx::query!(
                    "insert into module_kv as k (module_id, store_id, key, value) values ($1, $2, $3, $4)
                     on conflict (module_id, store_id, key) do update set value = excluded.value, expires_at = null where k.expires_at <= now()",
                    id,
                    store,
                    key,
                    value
                )
                .execute(db)
                .await
            }
            Some(old) => {
                sqlx::query!(
                    "update module_kv set value = $4 where module_id = $1 and store_id is not distinct from $2 and key = $3 and value = $5
                     and (expires_at is null or expires_at > now())",
                    id,
                    store,
                    key,
                    value,
                    old
                )
                .execute(db)
                .await
            }
        };
        Ok(Ok(changed.map_err(trouble)?.rows_affected() == 1))
    }
    async fn delete(&mut self, store: Option<String>, key: String) -> Result<()> {
        let (env, _permit) = self.core_db().await?;
        sqlx::query!(
            "delete from module_kv where module_id = $1 and store_id is not distinct from $2 and key = $3",
            env.manifest.id,
            store.as_deref().and_then(uuid),
            key
        )
        .execute(&env.app.db)
        .await
        .map_err(trouble)?;
        Ok(())
    }
}
async fn kv_fits(env: &Env, key: &str, size: usize) -> Result<std::result::Result<(), String>> {
    if !env.manifest.permissions.kv {
        return Ok(Err("denied: permissions.kv is not granted".into()));
    }
    if size > KV_VALUE || key.len() > 512 {
        return Ok(Err(format!("up to {} KB per value and 512 bytes per key", KV_VALUE >> 10)));
    }
    let used = sqlx::query!(
        "select count(*) as \"n!\", coalesce(sum(octet_length(value)), 0)::bigint as \"bytes!\" from module_kv where module_id = $1",
        env.manifest.id
    )
    .fetch_one(&env.app.db)
    .await
    .map_err(trouble)?;
    if used.n >= KV_KEYS || used.bytes + size as i64 > KV_TOTAL {
        return Ok(Err("the storage of the module is full".into()));
    }
    Ok(Ok(()))
}

impl db::Host for State {
    async fn query(&mut self, sql: String, params: Vec<db::SqlValue>) -> Result<std::result::Result<db::Rows, db::DbError>> {
        self.charge()?;
        match self.env.db.clone() {
            Some(d) => Ok(d.query(DB_LIMIT, sql, params).await),
            None => Ok(Err(db::DbError::Denied)),
        }
    }
    async fn execute(&mut self, statements: Vec<(String, Vec<db::SqlValue>)>) -> Result<std::result::Result<Vec<u64>, db::DbError>> {
        self.charge()?;
        match self.env.db.clone() {
            Some(d) => Ok(d.execute(DB_LIMIT, statements).await),
            None => Ok(Err(db::DbError::Denied)),
        }
    }
}
