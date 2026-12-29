//! What the embedded engine (turso 0.8.3) does with `RENAME COLUMN` and `DROP COLUMN` on a STRICT table that has a CHECK, NOT NULL and an
//! index (the shape of a kind table), measured before the column-history steps of the table kind are built on it (card 90, H2).
//! Each probe prints what the engine did; the asserts say what was found when this was written.

use turso::{Builder, Connection, Value};

async fn scratch() -> Connection {
    let db = Builder::new_local(":memory:").build().await.expect("open");
    let c = db.connect().expect("connect");
    c.execute(
        "CREATE TABLE t (id TEXT NOT NULL, a INTEGER NOT NULL CHECK (a >= 0), b TEXT, PRIMARY KEY (id)) STRICT",
        (),
    )
    .await
    .expect("create");
    c.execute("CREATE INDEX t_b ON t (b)", ())
        .await
        .expect("index");
    c.execute("INSERT INTO t VALUES ('x', 1, 'one')", ())
        .await
        .expect("insert");
    c
}

async fn first(c: &Connection, sql: &str) -> Option<Value> {
    let mut r = c.query(sql, ()).await.ok()?;
    let row = r.next().await.ok()??;
    row.get_value(0).ok()
}

#[tokio::test]
async fn rename_column_on_a_strict_table_keeps_the_rows() {
    let c = scratch().await;
    let done = c.execute("ALTER TABLE t RENAME COLUMN b TO c", ()).await;
    eprintln!("rename: {done:?}");
    assert!(done.is_ok(), "RENAME COLUMN refused: {done:?}");
    assert_eq!(
        first(&c, "SELECT c FROM t").await,
        Some(Value::Text("one".into()))
    );
}

#[tokio::test]
async fn drop_column_on_a_strict_table_keeps_the_other_columns() {
    let c = scratch().await;
    // the column `b` has an index: the engine may refuse until the index is gone
    let with_index = c.execute("ALTER TABLE t DROP COLUMN b", ()).await;
    eprintln!("drop indexed column: {with_index:?}");
    let plain = scratch().await;
    plain
        .execute("DROP INDEX t_b", ())
        .await
        .expect("drop index");
    let done = plain.execute("ALTER TABLE t DROP COLUMN b", ()).await;
    eprintln!("drop plain column: {done:?}");
    assert!(done.is_ok(), "DROP COLUMN refused: {done:?}");
    assert_eq!(
        first(&plain, "SELECT a FROM t").await,
        Some(Value::Integer(1))
    );
}
