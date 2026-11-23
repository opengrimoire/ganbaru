use crate::models::{NoteLocalUserDto, NoteLocalUserRow};
use ganbaru_contacts::PersonPublicKey;
use serde_json::json;
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

const DEFAULT_LOCAL_USER_DISPLAY_NAME: &str = "You";

/// Message of the error returned while the vault has no person identity.
pub const PERSON_IDENTITY_MISSING: &str = "the person identity is not ready";

/// Portable preference that names the person using this vault.
///
/// The app's preference registry owns the key; Notes reads it so local comment, suggestion, and
/// reaction authors store no copy of the name and a rename writes one preference.
pub const PROFILE_DISPLAY_NAME_PREFERENCE_KEY: &str = "profile.displayName";

/// Loads the person using this vault as a Notes user. Its id is the absolute person id of the
/// vault's person identity, the same id every other space names this person by.
pub async fn load_local_user(pool: &SqlitePool) -> Result<NoteLocalUserDto, String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|e| format!("acquire notes local user connection: {e}"))?;
    let row = local_person(&mut connection).await?;
    let display_name = local_author_name(&mut connection).await?;
    Ok(NoteLocalUserDto::new(row, display_name))
}

/// The person identity of this vault as a Notes author. It fails with
/// [`PERSON_IDENTITY_MISSING`] until the app has created the identity.
pub async fn current_local_user_tx(
    tx: &mut Transaction<'_, Sqlite>,
) -> Result<NoteLocalUserRow, String> {
    local_person(&mut **tx).await
}

/// The absolute person id of this vault's person identity.
pub async fn current_person_id(connection: &mut SqliteConnection) -> Result<String, String> {
    Ok(local_person(connection).await?.id)
}

async fn local_person(connection: &mut SqliteConnection) -> Result<NoteLocalUserRow, String> {
    let identity: Option<(String, String)> = sqlx::query_as(
        "SELECT public_key, created_at FROM contacts_local_identity WHERE singleton = 1",
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|e| format!("load person identity: {e}"))?;
    let (public_key, created_time) = identity.ok_or_else(|| PERSON_IDENTITY_MISSING.to_string())?;
    let key = PersonPublicKey::from_text(&public_key)
        .map_err(|_| "stored person public key is invalid".to_string())?;
    Ok(NoteLocalUserRow {
        id: key.contact_id(),
        created_time,
    })
}

/// Reads the local author's name from the profile preference, falling back to the default name
/// when the preference is unset, blank, or not a JSON string.
pub async fn local_author_name(connection: &mut SqliteConnection) -> Result<String, String> {
    let stored: Option<String> =
        sqlx::query_scalar("SELECT value FROM vault_preferences WHERE key = ?")
            .bind(PROFILE_DISPLAY_NAME_PREFERENCE_KEY)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|e| format!("load profile display name: {e}"))?;
    Ok(stored
        .and_then(|value| serde_json::from_str::<String>(&value).ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_LOCAL_USER_DISPLAY_NAME.to_string()))
}

/// Reads the local author's name through a pool connection.
pub async fn local_author_name_from_pool(pool: &SqlitePool) -> Result<String, String> {
    let mut connection = pool
        .acquire()
        .await
        .map_err(|e| format!("acquire profile display name connection: {e}"))?;
    local_author_name(&mut connection).await
}

pub fn comment_display_name_json(display_name: &str) -> String {
    let resolved_name = display_name.trim();
    let resolved_name = if resolved_name.is_empty() {
        DEFAULT_LOCAL_USER_DISPLAY_NAME
    } else {
        resolved_name
    };
    json!({
        "type": "user",
        "resolved_name": resolved_name,
    })
    .to_string()
}

/// Returns a stored author name, or the local author's name when the row stores none.
pub fn resolved_display_name_json(stored: Option<&str>, local_author_name: &str) -> String {
    stored.map_or_else(
        || comment_display_name_json(local_author_name),
        str::to_string,
    )
}

/// Reads the name captured by [`comment_display_name_json`], falling back to the default for malformed values.
pub fn comment_display_name_text(display_name_json: &str) -> String {
    serde_json::from_str::<serde_json::Value>(display_name_json)
        .ok()
        .and_then(|value| {
            value
                .get("resolved_name")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| DEFAULT_LOCAL_USER_DISPLAY_NAME.to_string())
}

/// Creates the vault person identity that the app creates before Notes writes.
#[cfg(test)]
pub(crate) async fn seed_person_identity(pool: &SqlitePool) {
    let (_, key) = ganbaru_contacts::PersonKeyPair::generate().unwrap();
    sqlx::query(
        "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
         VALUES (1, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
    )
    .bind(key.public_key().to_text())
    .execute(pool)
    .await
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn bare_pool() -> SqlitePool {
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

    #[test]
    fn the_local_author_is_the_person_id_of_the_vault_identity() {
        crate::test_block_on(async {
            let pool = bare_pool().await;
            seed_person_identity(&pool).await;
            let public_key: String =
                sqlx::query_scalar("SELECT public_key FROM contacts_local_identity")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            let expected = PersonPublicKey::from_text(&public_key)
                .unwrap()
                .contact_id();
            let mut connection = pool.acquire().await.unwrap();
            let id = current_person_id(&mut connection).await.unwrap();
            assert_eq!(id, expected);
            assert!(id.starts_with("person:"));
        });
    }

    #[test]
    fn writes_refuse_while_the_vault_has_no_person_identity() {
        crate::test_block_on(async {
            let pool = bare_pool().await;
            let mut connection = pool.acquire().await.unwrap();
            assert_eq!(
                current_person_id(&mut connection).await,
                Err(PERSON_IDENTITY_MISSING.to_string())
            );
        });
    }
}
