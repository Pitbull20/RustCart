//! Protection from guessing.
//!
//! An attempt is counted before the password is checked. Counting afterwards would let a thousand
//! parallel guesses through while the first of them is still being hashed.

use crate::access::Who;
use crate::error::{AppError, Result};
use crate::exec::App;
use rc_db::Time;
use sqlx::PgConnection;
use std::net::{IpAddr, Ipv6Addr};

/// How many attempts a key gets before it is blocked. Every next one doubles the pause, up to an hour.
pub struct Limit {
    key: String,
    free: i32,
    /// Success wipes the count. For limits shared by many people it only takes back its own attempt:
    /// otherwise a guesser would reset them by signing in to an account of their own.
    personal: bool,
}
impl Limit {
    pub fn personal(key: String, free: i32) -> Self {
        Limit { key, free, personal: true }
    }
    fn shared(key: String, free: i32) -> Self {
        Limit { key, free, personal: false }
    }
}

/// Whoever has one IPv6 address has the whole /64.
fn network(ip: Option<IpAddr>) -> String {
    match ip {
        Some(IpAddr::V6(v6)) => {
            let s = v6.segments();
            format!("{}/64", Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        Some(v4) => v4.to_string(),
        None => String::new(),
    }
}
fn known_key(who: &Who, email: &str) -> String {
    format!("known:{}|{email}", network(who.ip))
}

/// For codes of discounts, which are short enough to be guessed.
pub(crate) fn codes(who: &Who) -> Limit {
    Limit::shared(format!("promo-code:{}", network(who.ip)), 30)
}

/// New carts of one network in ten minutes. Each is a row that lives for months, and nobody is asked who they are. A whole
/// town may have one address, so there are many of them: only a program is ever stopped.
pub(crate) async fn carts(db: &mut PgConnection, who: &Who, now: Time) -> Result<()> {
    of_network(db, who, "carts", 300, 600, now).await
}
/// Orders hold goods that nobody has paid for, so a program could empty the shelves for everybody else.
pub(crate) async fn orders(db: &mut PgConnection, who: &Who, email: &str, now: Time) -> Result<()> {
    of_network(db, who, "orders", 30, 600, now).await?;
    window(db, format!("orders-of:{email}"), 20, 3600, now).await
}
/// Every press of «Pay» may be a question to a bank.
pub(crate) async fn payments(db: &mut PgConnection, order: uuid::Uuid, now: Time) -> Result<()> {
    window(db, format!("payments:{order}"), 20, 600, now).await
}
/// Messages of providers. A forged one costs nothing to make, and each is kept until somebody has looked at it.
pub(crate) async fn hooks(db: &mut PgConnection, who: &Who, now: Time) -> Result<()> {
    of_network(db, who, "hooks", 6_000, 600, now).await
}
async fn of_network(db: &mut PgConnection, who: &Who, what: &str, most: i32, seconds: i64, now: Time) -> Result<()> {
    if who.ip.is_none_or(neighbour) {
        return Ok(());
    }
    window(db, format!("{what}:{}", network(who.ip)), most, seconds, now).await
}
/// So many in so many seconds, and then a pause until they are over.
async fn window(db: &mut PgConnection, key: String, most: i32, seconds: i64, now: Time) -> Result<()> {
    // `updated_at` is when they have begun.
    let now_there = sqlx::query!(
        "insert into auth_throttle as t (key, failures, updated_at) values ($1, 1, $2)
         on conflict (key) do update set failures = case when t.updated_at <= $2::timestamptz - $3 * interval '1 second' then 1 else t.failures + 1 end,
             updated_at = case when t.updated_at <= $2::timestamptz - $3 * interval '1 second' then $2 else t.updated_at end
         returning failures, updated_at as \"began: Time\"",
        key,
        now as _,
        seconds as f64
    )
    .fetch_one(db)
    .await?;
    if now_there.failures > most {
        return Err(AppError::TooMany { retry_after: (seconds - (now - now_there.began).as_secs()).max(1) });
    }
    Ok(())
}
/// Customers do not live in our own network: it is a proxy that the shop has not been told about, and everybody seems to
/// have its address.
fn neighbour(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => a.is_private() || a.is_loopback() || a.is_link_local(),
        IpAddr::V6(a) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(),
    }
}

/// Limits for signing in: per network and account together, per network, and per account.
///
/// The last two are not applied where the account has been signed in to before. Otherwise anybody could keep
/// the owner out for as long as they like, just by typing wrong passwords from far away.
pub async fn sign_in_limits(app: &App, who: &Who, email: &str) -> Result<Vec<Limit>> {
    let from = network(who.ip);
    let mut limits = vec![Limit::personal(format!("sign-in:{from}|{email}"), 5)];
    let known = sqlx::query_scalar!("select exists (select from auth_throttle where key = $1) as \"k!\"", known_key(who, email))
        .fetch_one(&app.db)
        .await?;
    if !known {
        limits.push(Limit::shared(format!("sign-in-address:{from}"), 30));
        limits.push(Limit::shared(format!("sign-in-account:{email}"), 100));
    }
    Ok(limits)
}
/// The row lives for 90 days since the last sign-in, see `Cleanup`.
pub async fn remember(db: &mut PgConnection, who: &Who, email: &str, now: Time) -> Result<()> {
    sqlx::query!(
        "insert into auth_throttle (key, updated_at) values ($1, $2) on conflict (key) do update set updated_at = excluded.updated_at",
        known_key(who, email),
        now
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Takes one attempt from every limit, or refuses if any of them is exhausted.
pub async fn attempt(app: &App, limits: &[Limit]) -> Result<()> {
    let now = app.now();
    let (keys, free): (Vec<String>, Vec<i32>) = limits.iter().map(|l| (l.key.clone(), l.free)).unzip();
    let mut tx = app.db.begin().await?;
    // Always in the same order, so that parallel attempts do not deadlock.
    sqlx::query!(
        "insert into auth_throttle (key, updated_at) select k, $2 from unnest($1::text[]) k order by k on conflict (key) do nothing",
        &keys,
        now
    )
    .execute(&mut *tx)
    .await?;
    let until = sqlx::query_scalar!(
        "select max(blocked_until) from (select blocked_until from auth_throttle where key = any($1) order by key for update) t",
        &keys
    )
    .fetch_one(&mut *tx)
    .await?;
    let wait = until.map_or(0, |u| (u - now).as_secs());
    if wait > 0 {
        return Err(AppError::TooMany { retry_after: wait });
    }
    // A quiet day forgives everything.
    sqlx::query!(
        "update auth_throttle t set failures = c.n, updated_at = $3::timestamptz,
                blocked_until = case when c.n >= c.free then $3::timestamptz + least(3600, 30 * 2 ^ least(c.n - c.free, 10)) * interval '1 second' end
         from (select l.key, l.free, case when a.updated_at < $3::timestamptz - interval '1 day' then 1 else a.failures + 1 end as n
               from unnest($1::text[], $2::int[]) l(key, free) join auth_throttle a on a.key = l.key) c
         where t.key = c.key",
        &keys,
        &free,
        now
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn succeeded(db: &mut PgConnection, limits: &[Limit]) -> Result<()> {
    for l in limits {
        if l.personal {
            sqlx::query!("delete from auth_throttle where key = $1", l.key).execute(&mut *db).await?;
        } else {
            sqlx::query!(
                "update auth_throttle set failures = greatest(failures - 1, 0), blocked_until = case when failures > $2 then blocked_until end
                 where key = $1",
                l.key,
                l.free
            )
            .execute(&mut *db)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_ipv6_customer_is_one_network() {
        let n = |s: &str| network(Some(s.parse().unwrap()));
        assert_eq!(n("2001:db8:1:2::1"), n("2001:db8:1:2:ffff:ffff:ffff:ffff"));
        assert_ne!(n("2001:db8:1:2::1"), n("2001:db8:1:3::1"));
        assert_ne!(n("192.0.2.1"), n("192.0.2.2"));
    }

    #[test]
    fn a_proxy_is_not_a_customer() {
        for (ip, ours) in [
            ("172.18.0.1", true),
            ("127.0.0.1", true),
            ("::ffff:10.0.0.7", true),
            ("fd00::1", true),
            ("192.0.2.1", false),
            ("2001:db8::1", false),
        ] {
            assert_eq!(neighbour(ip.parse().unwrap()), ours, "{ip}");
        }
    }
}
