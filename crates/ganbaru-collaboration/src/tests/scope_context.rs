//! The scope context writer and reader.

use crate::scope_context::{
    ScopeContextAncestor, ScopeContextError, ScopeContextKind, scope_context_key,
    scope_context_of_space, write_scope_context,
};
use ganbaru_sync_contracts::bounds::{
    MAX_SCOPE_CONTEXT_ANCESTORS, MAX_SCOPE_CONTEXT_ICON_CHARS, MAX_SCOPE_CONTEXT_TITLE_CHARS,
};
use ganbaru_sync_contracts::{SCOPE_CONTEXT_KEY_PREFIX, SpaceId, derived_key};
use sqlx::SqlitePool;

async fn pool() -> SqlitePool {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .unwrap();
    pool
}

fn space(tag: u8) -> SpaceId {
    SpaceId::from_slice(&[tag; 16]).unwrap()
}

fn ancestor(kind: ScopeContextKind, title: &str) -> ScopeContextAncestor {
    ScopeContextAncestor {
        kind,
        title: title.to_owned(),
        icon: Some("folder".to_owned()),
        color: Some(4),
    }
}

/// Captured changes of the scope context table, as row key and mask.
async fn captured(pool: &SqlitePool) -> Vec<(String, i64, i64)> {
    sqlx::query_as(
        "SELECT row_key, mask, deleted FROM sync_capture WHERE table_id = 451 ORDER BY row_key",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn clear_capture(pool: &SqlitePool) {
    sqlx::query("DELETE FROM sync_capture")
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_written_context_reads_back_nearest_first_per_space() {
    let pool = pool().await;
    let written = vec![
        ancestor(ScopeContextKind::NotesFolder, "Research"),
        ScopeContextAncestor {
            kind: ScopeContextKind::Project,
            title: "Launch".to_owned(),
            icon: None,
            color: None,
        },
    ];
    write_scope_context(&pool, &space(1), &written)
        .await
        .unwrap();
    write_scope_context(
        &pool,
        &space(2),
        &[ancestor(ScopeContextKind::Project, "Other")],
    )
    .await
    .unwrap();
    assert_eq!(
        scope_context_of_space(&pool, &space(1)).await.unwrap(),
        written
    );
    assert_eq!(
        scope_context_of_space(&pool, &space(3)).await.unwrap(),
        vec![]
    );

    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT sync_key FROM collaboration_scope_context WHERE space_id = ? ORDER BY position",
    )
    .bind(space(1).to_hex())
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected: Vec<String> = (0..2)
        .map(|position| {
            derived_key(
                SCOPE_CONTEXT_KEY_PREFIX,
                &[&space(1).to_hex(), &position.to_string()],
            )
            .unwrap()
            .as_str()
            .to_owned()
        })
        .collect();
    assert_eq!(keys, expected, "the key is the one the sync engine derives");
    assert_eq!(scope_context_key(&space(1), 0).unwrap(), expected[0]);
}

#[tokio::test]
async fn a_rewrite_captures_only_changed_positions_and_drops_the_rest() {
    let pool = pool().await;
    let first = vec![
        ancestor(ScopeContextKind::NotesFolder, "Research"),
        ancestor(ScopeContextKind::Project, "Launch"),
        ancestor(ScopeContextKind::Project, "Program"),
    ];
    write_scope_context(&pool, &space(1), &first).await.unwrap();
    clear_capture(&pool).await;

    let second = vec![
        first[0].clone(),
        ancestor(ScopeContextKind::Project, "Launch 2"),
    ];
    write_scope_context(&pool, &space(1), &second)
        .await
        .unwrap();
    assert_eq!(
        scope_context_of_space(&pool, &space(1)).await.unwrap(),
        second
    );
    let key = |position| scope_context_key(&space(1), position).unwrap();
    let mut expected = vec![(key(1), 2, 0), (key(2), 0, 1)];
    expected.sort();
    assert_eq!(captured(&pool).await, expected, "position 0 is unchanged");

    clear_capture(&pool).await;
    write_scope_context(&pool, &space(1), &[]).await.unwrap();
    assert_eq!(
        scope_context_of_space(&pool, &space(1)).await.unwrap(),
        vec![]
    );
    assert_eq!(
        captured(&pool).await.len(),
        2,
        "clearing deletes every position"
    );
}

#[tokio::test]
async fn an_out_of_bounds_context_is_refused_before_anything_is_written() {
    let pool = pool().await;
    let refused = async |ancestors: Vec<ScopeContextAncestor>| {
        let error = write_scope_context(&pool, &space(1), &ancestors)
            .await
            .unwrap_err();
        assert!(
            scope_context_of_space(&pool, &space(1))
                .await
                .unwrap()
                .is_empty()
        );
        error
    };
    let good = ancestor(ScopeContextKind::Project, "Launch");
    let too_many = vec![good.clone(); MAX_SCOPE_CONTEXT_ANCESTORS + 1];
    assert!(matches!(
        refused(too_many).await,
        ScopeContextError::TooManyAncestors
    ));

    let with = |change: fn(&mut ScopeContextAncestor)| {
        let mut bad = good.clone();
        change(&mut bad);
        vec![good.clone(), bad]
    };
    for bad in [
        with(|a| a.title = "   ".to_owned()),
        with(|a| a.title = "a\u{202E}b".to_owned()),
        with(|a| a.title = "x".repeat(MAX_SCOPE_CONTEXT_TITLE_CHARS + 1)),
    ] {
        assert!(matches!(refused(bad).await, ScopeContextError::Title));
    }
    let long_icon = with(|a| a.icon = Some("i".repeat(MAX_SCOPE_CONTEXT_ICON_CHARS + 1)));
    assert!(matches!(refused(long_icon).await, ScopeContextError::Icon));
    assert!(matches!(
        refused(with(|a| a.color = Some(32))).await,
        ScopeContextError::Color
    ));

    let longest = ScopeContextAncestor {
        kind: ScopeContextKind::NotesFolder,
        title: "\u{1F600}".repeat(MAX_SCOPE_CONTEXT_TITLE_CHARS),
        icon: Some("i".repeat(MAX_SCOPE_CONTEXT_ICON_CHARS)),
        color: Some(31),
    };
    let full = vec![longest; MAX_SCOPE_CONTEXT_ANCESTORS];
    write_scope_context(&pool, &space(1), &full).await.unwrap();
    assert_eq!(
        scope_context_of_space(&pool, &space(1)).await.unwrap(),
        full
    );
}
