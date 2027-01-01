//! Secrets, encrypted with the master key.

use crate::error::{AppError, Result};
use crate::settings::Place;
use rc_infra::keyring::{Keyring, Sealed};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Ties the ciphertext to its row: copied elsewhere, it will not open.
fn seal_place(namespace: &str, key: &str, p: Place) -> String {
    let id = |u: Option<Uuid>| u.map(|u| u.to_string()).unwrap_or_default();
    format!("secret|{namespace}|{key}|{}|{}", id(p.store), id(p.vendor))
}

/// `None` removes the secret.
pub async fn put_secret(
    db: &mut PgConnection,
    keys: &Keyring,
    namespace: &str,
    place: Place,
    key: &str,
    value: Option<&str>,
) -> Result<()> {
    let Some(value) = value else {
        sqlx::query!(
            "delete from secret where namespace = $1 and key = $2 and store_id is not distinct from $3 and vendor_id is not distinct from $4",
            namespace,
            key,
            place.store,
            place.vendor
        )
        .execute(db)
        .await?;
        return Ok(());
    };
    let s = keys.seal(&seal_place(namespace, key, place), value.as_bytes());
    sqlx::query!(
        "insert into secret (namespace, key, store_id, vendor_id, key_id, nonce, ciphertext) values ($1, $2, $3, $4, $5, $6, $7)
         on conflict (store_id, vendor_id, namespace, key) do update
         set key_id = excluded.key_id, nonce = excluded.nonce, ciphertext = excluded.ciphertext, updated_at = now()",
        namespace,
        key,
        place.store,
        place.vendor,
        s.key_id,
        s.nonce,
        s.ciphertext
    )
    .execute(db)
    .await?;
    Ok(())
}

/// The most specific secret: the vendor's, the store's, the common one.
pub async fn read_secret(db: impl PgExecutor<'_>, keys: &Keyring, namespace: &str, place: Place, key: &str) -> Result<Option<String>> {
    let row = sqlx::query!(
        "select store_id, vendor_id, key_id, nonce, ciphertext from secret
         where namespace = $1 and key = $2 and (store_id is null or store_id = $3) and (vendor_id is null or vendor_id = $4)
         order by vendor_id nulls last, store_id nulls last limit 1",
        namespace,
        key,
        place.store,
        place.vendor
    )
    .fetch_optional(db)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let at = seal_place(namespace, key, Place { store: r.store_id, vendor: r.vendor_id });
    let plain = keys.open(&at, &Sealed { key_id: r.key_id, nonce: r.nonce, ciphertext: r.ciphertext })?;
    String::from_utf8(plain).map(Some).map_err(AppError::internal)
}

/// Only the one of exactly this place, whatever is written for others.
pub async fn read_own_secret(db: impl PgExecutor<'_>, keys: &Keyring, namespace: &str, place: Place, key: &str) -> Result<Option<String>> {
    let row = sqlx::query!(
        "select key_id, nonce, ciphertext from secret
         where namespace = $1 and key = $2 and store_id is not distinct from $3 and vendor_id is not distinct from $4",
        namespace,
        key,
        place.store,
        place.vendor
    )
    .fetch_optional(db)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let sealed = Sealed { key_id: r.key_id, nonce: r.nonce, ciphertext: r.ciphertext };
    String::from_utf8(keys.open(&seal_place(namespace, key, place), &sealed)?).map(Some).map_err(AppError::internal)
}

/// Re-encrypts everything that is still under an old master key. Returns how many were changed.
pub async fn reseal(db: &mut PgConnection, keys: &Keyring) -> Result<u64> {
    let rows = sqlx::query!(
        "select namespace, key, store_id, vendor_id, key_id, nonce, ciphertext from secret where key_id <> $1 for update",
        keys.current_id()
    )
    .fetch_all(&mut *db)
    .await?;
    let mut n = 0;
    for r in rows {
        let place = Place { store: r.store_id, vendor: r.vendor_id };
        let plain =
            keys.open(&seal_place(&r.namespace, &r.key, place), &Sealed { key_id: r.key_id, nonce: r.nonce, ciphertext: r.ciphertext })?;
        let plain = String::from_utf8(plain).map_err(AppError::internal)?;
        put_secret(&mut *db, keys, &r.namespace, place, &r.key, Some(&plain)).await?;
        n += 1;
    }
    for u in sqlx::query!("select id, totp_secret from staff_user where totp_secret is not null for update").fetch_all(&mut *db).await? {
        let at = crate::auth::totp_place(u.id);
        let plain = keys.open_blob(&at, &u.totp_secret.unwrap_or_default())?;
        sqlx::query!("update staff_user set totp_secret = $2 where id = $1", u.id, keys.seal_blob(&at, &plain)).execute(&mut *db).await?;
        n += 1;
    }
    Ok(n)
}
