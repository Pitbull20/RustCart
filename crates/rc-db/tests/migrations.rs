#![allow(clippy::unwrap_used)]
use rc_db::testing::TestDb;

#[tokio::test]
async fn migrates_and_checks_version() {
    let db = TestDb::new().await;
    assert_eq!(rc_db::pending(&db.pool).await.unwrap(), 0);
    rc_db::check(&db.pool, [0, 1, 0]).await.unwrap();
    // Several concurrent runs do not get in each other's way.
    futures_join(&db).await;
    // A new migration that removed something old locks out an outdated binary.
    sqlx::query("update schema_compat set min_version = '{0,3,0}'").execute(&db.pool).await.unwrap();
    assert!(rc_db::check(&db.pool, [0, 2, 9]).await.unwrap_err().to_string().contains("0.3.0"));
    rc_db::check(&db.pool, [0, 3, 0]).await.unwrap();
}
async fn futures_join(db: &TestDb) {
    let all: Vec<_> = (0..4)
        .map(|_| {
            let o = db.options.clone();
            tokio::spawn(async move { rc_db::migrate(&o).await })
        })
        .collect();
    for t in all {
        t.await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn our_postgres_image_allows_modules() {
    let db = TestDb::new().await;
    assert_eq!(rc_db::modules_allowed(&db.pool).await.unwrap(), Ok(()));
}

/// A restore that was killed leaves its connection in the temporary database.
#[tokio::test]
async fn a_database_is_removed_with_connections_in_it() {
    let db = TestDb::new().await;
    let name = format!("{}_x", db.name);
    let mut admin = db.pool.acquire().await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("create database {name}"))).execute(&mut *admin).await.unwrap();
    let left = rc_db::connect(db.options.clone().database(&name), 1).await.unwrap();
    sqlx::query("select 1").execute(&left).await.unwrap();
    rc_db::drop_database(&mut admin, &name).await.unwrap();
    assert!(sqlx::query("select 1").execute(&left).await.is_err());
    rc_db::drop_database(&mut admin, &name).await.expect("there is nothing to remove, and that is fine");
}
