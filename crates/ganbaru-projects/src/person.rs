//! People as Projects sees them: person ids, the agents a task can name beside them, and the
//! person using this vault.

use ganbaru_contacts::{PersonPublicKey, is_contact_id};
use ganbaru_sync_contracts::chat_agents::is_agent_participant_key;
use serde::{Deserialize, Serialize};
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

/// What a task person or a person custom field entry names: a person, or a Chat agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParticipantKind {
    /// A person, by contact id.
    Person,
    /// A Chat agent, by participant id: an agent someone named, a built-in line or catalog
    /// agent, or an agent published into a shared space.
    Agent,
}

impl ParticipantKind {
    /// The kind whose ids have the shape of `id`, or `None` for an id of neither kind. The id's
    /// form alone tells the kinds apart, so rows store the id and no kind.
    pub fn of(id: &str) -> Option<Self> {
        if is_contact_id(id) {
            Some(Self::Person)
        } else if is_agent_participant_key(id) {
            Some(Self::Agent)
        } else {
            None
        }
    }
}

/// Checks that `participant_id` has the shape of a person id or an agent's participant id and
/// returns the id trimmed.
pub(crate) fn validate_participant_id<'a>(
    participant_id: &'a str,
    name: &str,
) -> Result<&'a str, String> {
    let trimmed = participant_id.trim();
    match ParticipantKind::of(trimmed) {
        Some(_) => Ok(trimmed),
        None => Err(format!("{name} must be a person id or an agent id")),
    }
}

/// Checks that `agent_id` has the shape of an agent's participant id and returns it trimmed.
pub(crate) fn validate_agent_id<'a>(agent_id: &'a str, name: &str) -> Result<&'a str, String> {
    let trimmed = agent_id.trim();
    if is_agent_participant_key(trimmed) {
        Ok(trimmed)
    } else {
        Err(format!("{name} must be an agent id"))
    }
}
