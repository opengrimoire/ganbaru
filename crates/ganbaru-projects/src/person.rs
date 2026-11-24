//! People as Projects sees them: person ids and the person using this vault.

use ganbaru_contacts::{PersonPublicKey, is_contact_id};
use sqlx::SqliteConnection;

/// The absolute person id of this vault's person identity, or `None` while the vault has no
/// identity yet. The id is derived from the stored public key, so it names the same person on
/// every linked device. Rows written before an identity exists carry no actor.
pub async fn local_person_id(connection: &mut SqliteConnection) -> Result<Option<String>, String> {
    let public_key: Option<String> =
        sqlx::query_scalar("SELECT public_key FROM contacts_local_identity WHERE singleton = 1")
            .fetch_optional(&mut *connection)
            .await
            .map_err(|e| format!("load person identity: {e}"))?;
    public_key
        .map(|public_key| {
            PersonPublicKey::from_text(&public_key)
                .map(|key| key.contact_id())
                .map_err(|_| "stored person public key is invalid".to_string())
        })
        .transpose()
}

/// Checks that `person_id` has the shape of a person id and returns it trimmed.
pub(crate) fn validate_person_id<'a>(person_id: &'a str, name: &str) -> Result<&'a str, String> {
    let trimmed = person_id.trim();
    if is_contact_id(trimmed) {
        Ok(trimmed)
    } else {
        Err(format!("{name} must be a person id"))
    }
}
