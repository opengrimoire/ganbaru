//! Seeds who wrote the access level of a shared channel or project.

use super::AccessSyncGroup;
use sqlx::SqlitePool;

const PERSONAL_SPACE: [u8; 16] = [8; 16];
const SHARED_SPACE: [u8; 16] = [9; 16];

/// A device whose writer can hold a version of an access level.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccessAuthor {
    /// Another device of this person.
    SecondDevice,
    /// A device this person removed from their personal space.
    RemovedDevice,
    /// A device of another member of the shared space.
    OtherPerson,
}

impl AccessAuthor {
    const ALL: [Self; 3] = [Self::SecondDevice, Self::RemovedDevice, Self::OtherPerson];

    fn seed(self) -> u8 {
        match self {
            Self::SecondDevice => 1,
            Self::RemovedDevice => 2,
            Self::OtherPerson => 3,
        }
    }

    fn device_id(self) -> String {
        format!("device:access-{}", self.seed())
    }
}

async fn seed_device(
    pool: &SqlitePool,
    space: [u8; 16],
    author: AccessAuthor,
    removed_revision: Option<i64>,
) {
    let key = [author.seed(); 32];
    sqlx::query(
        "INSERT INTO sync_devices
            (space_id, device_id, device_key, tls_fingerprint, kind, role, enrolled_revision,
             removed_revision)
         VALUES (?, ?, ?, ?, 'desktop', 'member', 0, ?)",
    )
    .bind(space.as_slice())
    .bind(author.device_id())
    .bind(key.as_slice())
    .bind(key.as_slice())
    .bind(removed_revision)
    .execute(pool)
    .await
    .unwrap();
}

/// Seeds the personal space and one shared space, with every author's device and writer.
pub(crate) async fn seed_access_authors(pool: &SqlitePool) {
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, membership,
                                  created_at_ms)
         VALUES (?1, 'vault-access', 'personal', NULL, 'explicit', 0),
                (?2, 'vault-access', 'shared', ?1, 'explicit', 0)",
    )
    .bind(PERSONAL_SPACE.as_slice())
    .bind(SHARED_SPACE.as_slice())
    .execute(pool)
    .await
    .unwrap();
    seed_device(pool, PERSONAL_SPACE, AccessAuthor::SecondDevice, None).await;
    seed_device(pool, PERSONAL_SPACE, AccessAuthor::RemovedDevice, Some(1)).await;
    for author in AccessAuthor::ALL {
        seed_device(pool, SHARED_SPACE, author, None).await;
        sqlx::query(
            "INSERT INTO sync_writers
                (space_id, writer_id, public_key, device_id, certificate, state, stored_seq,
                 applied_seq, head_hash, head_clock, created_at_ms)
             VALUES (?, ?, ?, ?, x'00', 'active', 1, 1, ?, 0, 0)",
        )
        .bind(SHARED_SPACE.as_slice())
        .bind([author.seed(); 16].as_slice())
        .bind([author.seed(); 32].as_slice())
        .bind(author.device_id())
        .bind([author.seed(); 32].as_slice())
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn record_versions(
    pool: &SqlitePool,
    space: [u8; 16],
    group: AccessSyncGroup,
    row_key: &str,
    authors: &[AccessAuthor],
) {
    let table = i64::from(group.table_id);
    for clear in [
        "DELETE FROM sync_capture WHERE table_id = ? AND row_key = ?",
        "DELETE FROM sync_rows WHERE table_id = ? AND row_key = ?",
    ] {
        sqlx::query(clear)
            .bind(table)
            .bind(row_key)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO sync_rows (table_id, row_key, space_id, state) VALUES (?, ?, ?, 'live')",
    )
    .bind(table)
    .bind(row_key)
    .bind(space.as_slice())
    .execute(pool)
    .await
    .unwrap();
    for author in authors {
        sqlx::query(
            "INSERT INTO sync_register_versions
                (table_id, row_key, group_id, writer_id, seq, clock, value_hash)
             VALUES (?, ?, ?, ?, 1, 0, ?)",
        )
        .bind(table)
        .bind(row_key)
        .bind(i64::from(group.group_id))
        .bind([author.seed(); 16].as_slice())
        .bind([author.seed(); 32].as_slice())
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Homes `row_key` in the shared space, where `authors` hold the kept versions of its level and
/// no local edit waits.
pub(crate) async fn record_shared_access(
    pool: &SqlitePool,
    group: AccessSyncGroup,
    row_key: &str,
    authors: &[AccessAuthor],
) {
    record_versions(pool, SHARED_SPACE, group, row_key, authors).await;
}

/// Homes `row_key` in the personal space, where `authors` hold the kept versions of its level.
pub(crate) async fn record_personal_access(
    pool: &SqlitePool,
    group: AccessSyncGroup,
    row_key: &str,
    authors: &[AccessAuthor],
) {
    record_versions(pool, PERSONAL_SPACE, group, row_key, authors).await;
}
