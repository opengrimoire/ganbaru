//! A change mark tells connections apart by their open, not by their handle or change totals.

use super::block_on;
use crate::ChangeMark;
use sqlx::{Connection, SqliteConnection};

#[test]
fn a_reopened_connection_with_equal_totals_never_matches_an_earlier_mark() {
    block_on(async {
        let mut marks = Vec::new();
        // Each fresh in-memory connection has the same change totals and data version, and the
        // allocator tends to hand a closed handle's address to the next open.
        for _ in 0..16 {
            let mut conn = SqliteConnection::connect("sqlite::memory:").await.unwrap();
            let first = ChangeMark::read(&mut conn).await.unwrap();
            let again = ChangeMark::read(&mut conn).await.unwrap();
            assert_eq!(first, again, "an unchanged connection keeps its mark");
            conn.close().await.unwrap();
            marks.push(first);
        }
        for (index, mark) in marks.iter().enumerate() {
            assert!(
                !marks[..index].contains(mark),
                "the open {index} matched an earlier connection's mark"
            );
        }
    });
}

#[test]
fn a_write_moves_the_mark_and_a_read_does_not() {
    block_on(async {
        let mut conn = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql("CREATE TABLE t (v INTEGER)")
            .execute(&mut conn)
            .await
            .unwrap();
        let before = ChangeMark::read(&mut conn).await.unwrap();
        sqlx::query("SELECT count(*) FROM t")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(ChangeMark::read(&mut conn).await.unwrap(), before);
        sqlx::query("INSERT INTO t (v) VALUES (1)")
            .execute(&mut conn)
            .await
            .unwrap();
        assert_ne!(ChangeMark::read(&mut conn).await.unwrap(), before);
    });
}
