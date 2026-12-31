//! The people this device means to admit to a private conversation it founded, kept in the
//! device-local `collaboration_private_admissions` table until each admission lands.
//!
//! The rows say who a private conversation is about to list. The anchor reads them to tell a
//! person it will admit from one the conversation leaves out, and never states them to anyone.

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::SpaceId;
use sqlx::SqliteConnection;

/// Whether this device still means to admit `person` to the chat channel or direct conversation
/// that `child` shares. Such a person is not listed yet, which says nothing about access.
///
/// # Errors
///
/// Fails when the database refuses the read.
pub async fn admission_waits(
    conn: &mut SqliteConnection,
    child: &SpaceId,
    person: &PersonPublicKey,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM sync_scopes scope
             LEFT JOIN chat_channels channel
                 ON scope.scope_kind = 'chat_channel' AND channel.id = scope.root_key
             JOIN collaboration_private_admissions waiting
                 ON waiting.conversation_id = CASE scope.scope_kind
                     WHEN 'chat_channel' THEN channel.conversation_id
                     WHEN 'chat_conversation' THEN scope.root_key
                 END
             WHERE scope.space_id = ? AND waiting.person_key = ?)",
    )
    .bind(child.as_bytes().as_slice())
    .bind(person.to_text())
    .fetch_one(conn)
    .await
}
