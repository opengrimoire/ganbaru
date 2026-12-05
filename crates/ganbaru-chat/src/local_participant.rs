//! The participant that is the local person.
//!
//! The local person's participant id derives from the person key in `contacts_local_identity`
//! (`person:` plus the key digest), so every enrolled device names the same person under the same
//! id. The id is looked up from the identity row each time and never held as a constant. The
//! participant row is created by [`ensure_local_participant`] when it is missing; a vault never
//! holds a placeholder participant, and a vault without a person identity has no local
//! participant, which [`local_participant_id`] reports as [`identity_missing_error`].

use crate::models::{ChatError, ChatErrorCode, ChatResult};
use ganbaru_sync_contracts::chat_agents::{is_person_participant_key, person_participant_key};
use sqlx::SqliteConnection;

/// Field name that marks the error of a vault without a person identity.
const IDENTITY_MISSING_FIELD: &str = "personIdentity";

/// The error of a vault that has no person identity yet, as on an enrolled device before its first
/// copy arrives.
pub fn identity_missing_error() -> ChatError {
    let mut error = ChatError::new(
        ChatErrorCode::NotFound,
        "The person identity does not exist yet",
        true,
    );
    error.field = Some(IDENTITY_MISSING_FIELD.to_string());
    error
}

/// Whether `error` is [`identity_missing_error`].
pub fn is_identity_missing(error: &ChatError) -> bool {
    error.code == ChatErrorCode::NotFound && error.field.as_deref() == Some(IDENTITY_MISSING_FIELD)
}

/// Returns the id of the local person's participant on a pool, connection, or transaction. The id
/// derives from the identity row, so it resolves wherever the identity does, including after a
/// snapshot copy; the participant row itself exists once [`ensure_local_participant`] has run.
pub async fn local_participant_id<'e, E>(executor: E) -> ChatResult<String>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let public_key: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(executor)
            .await
            .map_err(persistence_error)?;
    let public_key = public_key.ok_or_else(identity_missing_error)?;
    person_participant_key(&public_key).ok_or_else(|| {
        ChatError::new(
            ChatErrorCode::Persistence,
            "The stored person key is invalid",
            false,
        )
    })
}

/// Quotes a participant id as an SQL text literal, for query builders that embed the local id in
/// a larger statement. Only an id of the person shape is accepted, which holds no quote.
pub fn local_participant_sql(id: &str) -> ChatResult<String> {
    if is_person_participant_key(id) {
        Ok(format!("'{id}'"))
    } else {
        Err(ChatError::validation(
            "participantId",
            "The person participant id is invalid",
        ))
    }
}

/// Creates the local person's participant when it is missing and returns its id. A participant
/// that replicated from another device is kept as it is. Running it again changes nothing.
pub async fn ensure_local_participant(connection: &mut SqliteConnection) -> ChatResult<String> {
    let id = local_participant_id(&mut *connection).await?;
    sqlx::query(
        "INSERT INTO chat_participants
            (id, participant_kind, display_name, avatar_schema_version, avatar_data, revision,
             archived_at, created_at, updated_at)
         SELECT ?, 'local_user', 'You', 1, '{\"kind\":\"initials\"}', 1, NULL,
                strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE NOT EXISTS (SELECT 1 FROM chat_participants WHERE id = ?)",
    )
    .bind(&id)
    .bind(&id)
    .execute(&mut *connection)
    .await
    .map_err(persistence_error)?;
    Ok(id)
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "The local participant could not be read",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_db::test_support::{
        TEST_LOCAL_PARTICIPANT_ID, TEST_LOCAL_PERSON_PUBLIC_KEY, seed_test_local_person,
    };
    use sqlx::SqlitePool;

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

    async fn insert_identity(pool: &SqlitePool, public_key: &str) {
        sqlx::query(
            "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
             VALUES (1, ?, '2026-10-23T08:00:00.000Z')",
        )
        .bind(public_key)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Every Rust, TypeScript, Svelte, and SQL source outside migrations and build output.
    fn sources(directory: &std::path::Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if ![
                    "target",
                    "node_modules",
                    "gen",
                    "migrations",
                    ".svelte-kit",
                    "dist",
                ]
                .contains(&name.as_str())
                {
                    sources(&path, found);
                }
            } else if [".rs", ".ts", ".svelte", ".sql"]
                .iter()
                .any(|extension| name.ends_with(extension))
            {
                found.push((
                    path.display().to_string(),
                    std::fs::read_to_string(&path).unwrap(),
                ));
            }
        }
    }

    #[test]
    fn no_source_names_a_placeholder_for_the_local_participant() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = Vec::new();
        sources(&root.join("crates"), &mut found);
        sources(&root.join("apps/client/src"), &mut found);
        sources(&root.join("apps/client/src-tauri/app/src"), &mut found);
        let placeholder = ["participant", "local-owner"].join(":");
        let offenders: Vec<&str> = found
            .iter()
            .filter(|(_, text)| text.contains(&placeholder))
            .map(|(path, _)| path.as_str())
            .collect();
        assert!(offenders.is_empty(), "{offenders:?}");
    }

    #[test]
    fn the_test_constants_agree() {
        assert_eq!(
            person_participant_key(TEST_LOCAL_PERSON_PUBLIC_KEY).as_deref(),
            Some(TEST_LOCAL_PARTICIPANT_ID)
        );
    }

    #[tokio::test]
    async fn a_fresh_vault_holds_no_participant_for_the_local_person() {
        let pool = migrated_pool().await;
        let people: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM chat_participants WHERE participant_kind = 'local_user'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(people, 0);
        let error = local_participant_id(&pool).await.unwrap_err();
        assert!(is_identity_missing(&error));
    }

    #[tokio::test]
    async fn the_id_derives_from_the_identity_key() {
        let pool = migrated_pool().await;
        insert_identity(&pool, TEST_LOCAL_PERSON_PUBLIC_KEY).await;
        assert_eq!(
            local_participant_id(&pool).await.unwrap(),
            TEST_LOCAL_PARTICIPANT_ID
        );
    }

    #[tokio::test]
    async fn ensuring_creates_the_row_once_and_keeps_a_replicated_one() {
        let pool = migrated_pool().await;
        insert_identity(&pool, TEST_LOCAL_PERSON_PUBLIC_KEY).await;
        let mut connection = pool.acquire().await.unwrap();
        assert!(
            ensure_local_participant(&mut connection)
                .await
                .is_ok_and(|id| id == TEST_LOCAL_PARTICIPANT_ID)
        );
        sqlx::query("UPDATE chat_participants SET display_name = 'Kept' WHERE id = ?")
            .bind(TEST_LOCAL_PARTICIPANT_ID)
            .execute(&mut *connection)
            .await
            .unwrap();
        ensure_local_participant(&mut connection).await.unwrap();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, display_name FROM chat_participants")
                .fetch_all(&mut *connection)
                .await
                .unwrap();
        assert_eq!(
            rows,
            vec![(TEST_LOCAL_PARTICIPANT_ID.to_string(), "Kept".to_string())]
        );
    }

    #[tokio::test]
    async fn ensuring_without_an_identity_fails_instead_of_inventing_an_id() {
        let pool = migrated_pool().await;
        let mut connection = pool.acquire().await.unwrap();
        let error = ensure_local_participant(&mut connection).await.unwrap_err();
        assert!(is_identity_missing(&error));
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM chat_participants")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(rows, 0);
    }

    #[tokio::test]
    async fn the_seeded_test_person_resolves() {
        let pool = migrated_pool().await;
        seed_test_local_person(&pool).await.unwrap();
        assert_eq!(
            local_participant_id(&pool).await.unwrap(),
            TEST_LOCAL_PARTICIPANT_ID
        );
    }

    #[test]
    fn only_a_person_id_embeds_as_a_literal() {
        assert_eq!(
            local_participant_sql(TEST_LOCAL_PARTICIPANT_ID).unwrap(),
            format!("'{TEST_LOCAL_PARTICIPANT_ID}'")
        );
        assert!(local_participant_sql("person:x' OR '1'='1").is_err());
        assert!(local_participant_sql("agent:abc").is_err());
    }
}
