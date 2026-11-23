//! The participant that is the local person.
//!
//! The vault seeds one `local_user` participant under a placeholder id, because the person
//! identity does not exist yet when the schema is built. Chat moves that row to the id derived
//! from the person key ([`ganbaru_sync_contracts::chat_agents::is_person_participant_key`]) the
//! first time Chat opens, so every linked device names the same person under the same id. The row
//! is found through its `is_local` marker, never through a fixed id.

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_sync_contracts::chat_agents::{PARTICIPANTS_SYNC_TABLE_ID, is_person_participant_key};
use sqlx::{SqliteConnection, SqlitePool};

/// SQL scalar subquery that yields the id of the local person's participant. App queries embed it
/// instead of naming an id.
pub const LOCAL_PARTICIPANT_SQL: &str = "(SELECT id FROM chat_participants WHERE is_local = 1)";

/// Capture mask of every column group of a participant row, as the sync manifest declares it.
const PARTICIPANT_CAPTURE_MASK: i64 = 15;

/// Returns the id of the local person's participant on a pool, connection, or transaction.
pub async fn local_participant_id<'e, E>(executor: E) -> ChatResult<String>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let id: Option<String> =
        sqlx::query_scalar("SELECT id FROM chat_participants WHERE is_local = 1")
            .fetch_optional(executor)
            .await
            .map_err(persistence_error)?;
    id.ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::NotFound,
            "The local participant was not found",
            true,
        )
    })
}

/// Moves the local participant to `person_id`, the id derived from the person key.
///
/// Foreign keys to `chat_participants(id)` cascade on update, so every reference follows. When a
/// participant with `person_id` already exists (it replicated from another device), the
/// placeholder row is dropped and that row becomes the local one. Running it again changes
/// nothing. The change bypasses sync capture and replaces the placeholder's capture with one for
/// the adopted row, so the placeholder id is never sealed.
pub async fn adopt_person_participant_id(pool: &SqlitePool, person_id: &str) -> ChatResult<()> {
    if !is_person_participant_key(person_id) {
        return Err(ChatError::validation(
            "participantId",
            "The person participant id is invalid",
        ));
    }
    let mut transaction = pool.begin().await.map_err(persistence_error)?;
    let current: Option<String> =
        sqlx::query_scalar("SELECT id FROM chat_participants WHERE is_local = 1")
            .fetch_optional(&mut *transaction)
            .await
            .map_err(persistence_error)?;
    if current.as_deref() == Some(person_id) {
        return Ok(());
    }
    let target_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM chat_participants WHERE id = ?)")
            .bind(person_id)
            .fetch_one(&mut *transaction)
            .await
            .map_err(persistence_error)?;
    sqlx::query("UPDATE sync_apply_state SET applying = 1")
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    match (current.as_deref(), target_exists) {
        (Some(placeholder), true) => {
            sqlx::query("DELETE FROM chat_participants WHERE id = ?")
                .bind(placeholder)
                .execute(&mut *transaction)
                .await
                .map_err(persistence_error)?;
            mark_local(&mut transaction, person_id).await?;
        }
        (Some(placeholder), false) => {
            rename_participant(&mut transaction, placeholder, person_id).await?;
        }
        (None, true) => mark_local(&mut transaction, person_id).await?,
        (None, false) => {
            sqlx::query(
                "INSERT INTO chat_participants
                    (id, participant_kind, display_name, is_local, created_at, updated_at)
                 VALUES (?, 'local_user', 'You', 1,
                         strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                         strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
            )
            .bind(person_id)
            .execute(&mut *transaction)
            .await
            .map_err(persistence_error)?;
        }
    }
    sqlx::query("UPDATE sync_apply_state SET applying = 0")
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    if let Some(placeholder) = current.as_deref() {
        sqlx::query("DELETE FROM sync_capture WHERE table_id = ? AND row_key = ?")
            .bind(i64::from(PARTICIPANTS_SYNC_TABLE_ID))
            .bind(placeholder)
            .execute(&mut *transaction)
            .await
            .map_err(persistence_error)?;
    }
    if !target_exists {
        sqlx::query(
            "INSERT INTO sync_capture
                (table_id, row_key, mask, created, deleted, captured_at_ms)
             VALUES (?, ?, ?, 1, 0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
             ON CONFLICT (table_id, row_key) DO UPDATE SET
                mask = mask | excluded.mask, created = 1, deleted = 0, held_until_ms = NULL",
        )
        .bind(i64::from(PARTICIPANTS_SYNC_TABLE_ID))
        .bind(person_id)
        .bind(PARTICIPANT_CAPTURE_MASK)
        .execute(&mut *transaction)
        .await
        .map_err(persistence_error)?;
    }
    transaction.commit().await.map_err(persistence_error)
}

/// Name of the sync trigger that keeps a participant's id from changing.
const IMMUTABLE_KEY_TRIGGER: &str = "sync_immutable_chat_participants";

/// Changes a participant id inside the caller's transaction. The sync key guard refuses any id
/// change, so the guard is dropped and recreated from its installed definition around the one
/// statement; the schema change rolls back with the transaction.
async fn rename_participant(
    connection: &mut SqliteConnection,
    from: &str,
    to: &str,
) -> ChatResult<()> {
    let definition: String =
        sqlx::query_scalar("SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = ?")
            .bind(IMMUTABLE_KEY_TRIGGER)
            .fetch_one(&mut *connection)
            .await
            .map_err(persistence_error)?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {IMMUTABLE_KEY_TRIGGER}"
    )))
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    sqlx::query("UPDATE chat_participants SET id = ? WHERE id = ?")
        .bind(to)
        .bind(from)
        .execute(&mut *connection)
        .await
        .map_err(persistence_error)?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(definition))
        .execute(&mut *connection)
        .await
        .map_err(persistence_error)?;
    Ok(())
}

async fn mark_local(connection: &mut SqliteConnection, id: &str) -> ChatResult<()> {
    sqlx::query("UPDATE chat_participants SET is_local = 1 WHERE id = ?")
        .bind(id)
        .execute(&mut *connection)
        .await
        .map_err(persistence_error)?;
    Ok(())
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "The local participant could not be saved",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync_contracts::chat_agents::UNADOPTED_LOCAL_PARTICIPANT_ID;

    const PERSON: &str = "person:AbC-_9AbC-_9AbC-_9AbC-_9AbC-_9Ab";

    async fn migrated_pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON")
            .execute(&pool)
            .await
            .unwrap();
        ganbaru_db::test_support::apply_migrated_template(&pool)
            .await
            .unwrap();
        pool
    }

    /// Production code before the first `#[cfg(test)]` of every non-test Rust source file.
    fn production_sources(directory: &std::path::Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" && name != "target" && name != "gen" {
                    production_sources(&path, found);
                }
            } else if name.ends_with(".rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&path).unwrap();
                let production = text.split("#[cfg(test)]").next().unwrap().to_string();
                found.push((path.display().to_string(), production));
            }
        }
    }

    #[test]
    fn production_code_never_names_the_unadopted_participant_id() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut sources = Vec::new();
        production_sources(&root.join("crates"), &mut sources);
        production_sources(&root.join("apps/client/src-tauri/app/src"), &mut sources);
        let offenders: Vec<&str> = sources
            .iter()
            .filter(|(path, text)| {
                !path.ends_with("ganbaru-sync-contracts/src/chat_agents.rs")
                    && text.contains(UNADOPTED_LOCAL_PARTICIPANT_ID)
            })
            .map(|(path, _)| path.as_str())
            .collect();
        assert!(offenders.is_empty(), "{offenders:?}");
    }

    async fn local_id(pool: &SqlitePool) -> String {
        local_participant_id(pool).await.unwrap()
    }

    #[tokio::test]
    async fn a_fresh_vault_seeds_the_unadopted_local_participant() {
        let pool = migrated_pool().await;
        assert_eq!(local_id(&pool).await, UNADOPTED_LOCAL_PARTICIPANT_ID);
    }

    #[tokio::test]
    async fn adoption_renames_the_row_and_carries_its_references() {
        let pool = migrated_pool().await;
        sqlx::raw_sql(
            "INSERT INTO project_groups (id, name, order_key) VALUES ('g', 'G', 'a0');
             INSERT INTO projects (id, group_id, name, order_key) VALUES ('p', 'g', 'P', 'a0');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut connection = pool.acquire().await.unwrap();
        let now = crate::models::UtcTimestamp::new("2026-10-23T08:00:00.000Z".to_string()).unwrap();
        crate::project_defaults::ensure_project_chat_defaults(&mut connection, "p", &now)
            .await
            .unwrap();
        drop(connection);

        adopt_person_participant_id(&pool, PERSON).await.unwrap();

        assert_eq!(local_id(&pool).await, PERSON);
        let owners: Vec<String> = sqlx::query_scalar(
            "SELECT participant_id FROM chat_conversation_memberships
             WHERE membership_role = 'owner'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(owners, vec![PERSON.to_string()]);
    }

    #[tokio::test]
    async fn adoption_is_idempotent() {
        let pool = migrated_pool().await;
        adopt_person_participant_id(&pool, PERSON).await.unwrap();
        adopt_person_participant_id(&pool, PERSON).await.unwrap();
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM chat_participants WHERE is_local = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((local_id(&pool).await, count), (PERSON.to_string(), 1));
    }

    #[tokio::test]
    async fn adoption_takes_over_a_participant_that_already_replicated() {
        let pool = migrated_pool().await;
        sqlx::query(
            "INSERT INTO chat_participants
                (id, participant_kind, display_name, created_at, updated_at)
             VALUES (?, 'local_user', 'Replicated', '2026-10-23T08:00:00.000Z',
                     '2026-10-23T08:00:00.000Z')",
        )
        .bind(PERSON)
        .execute(&pool)
        .await
        .unwrap();
        adopt_person_participant_id(&pool, PERSON).await.unwrap();
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM chat_participants WHERE participant_kind = 'local_user'",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(ids, vec![PERSON.to_string()]);
        assert_eq!(local_id(&pool).await, PERSON);
    }

    #[tokio::test]
    async fn adoption_replaces_the_placeholder_capture_and_never_seals_it() {
        let pool = migrated_pool().await;
        sqlx::query(
            "INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
             VALUES (?, ?, 15, 1, 0, 1)",
        )
        .bind(i64::from(PARTICIPANTS_SYNC_TABLE_ID))
        .bind(UNADOPTED_LOCAL_PARTICIPANT_ID)
        .execute(&pool)
        .await
        .unwrap();
        adopt_person_participant_id(&pool, PERSON).await.unwrap();
        let keys: Vec<String> = sqlx::query_scalar(
            "SELECT row_key FROM sync_capture WHERE table_id = ? ORDER BY row_key",
        )
        .bind(i64::from(PARTICIPANTS_SYNC_TABLE_ID))
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(keys, vec![PERSON.to_string()]);
    }

    #[tokio::test]
    async fn adoption_rejects_an_id_that_is_not_derived_from_a_person_key() {
        let pool = migrated_pool().await;
        for id in [UNADOPTED_LOCAL_PARTICIPANT_ID, "person:short", "agent:x"] {
            assert!(
                adopt_person_participant_id(&pool, id).await.is_err(),
                "{id}"
            );
        }
        assert_eq!(local_id(&pool).await, UNADOPTED_LOCAL_PARTICIPANT_ID);
    }
}
