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
