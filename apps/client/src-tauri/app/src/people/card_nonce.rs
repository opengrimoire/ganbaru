//! The nonce of the shared contact card: rotation and repair of one that does not decode.

use super::ContactsError;
use super::identity::LocalIdentity;
use ganbaru_contacts::{CARD_NONCE_BYTES, decode_nonce, encode_nonce, random_bytes};
use ganbaru_sync::domains::contacts::MAX_CONTACT_CARD_REVISION;
use sqlx::SqlitePool;

/// Rotates the card nonce so every card issued so far stops being accepted. The revision advances
/// up to `MAX_CONTACT_CARD_REVISION` and stays there, so a replicated revision at the bound never
/// stops a nonce from rotating. The stored revision is lowered before it is incremented, which
/// keeps the arithmetic in integers for any value the column holds.
pub(crate) async fn rotate_card(
    pool: &SqlitePool,
    mut identity: LocalIdentity,
) -> Result<LocalIdentity, ContactsError> {
    let (card_nonce, card_revision) = replace_nonce(pool, None).await?.ok_or_else(|| {
        ContactsError::Failed("rotate contact card: the card row is missing".to_string())
    })?;
    identity.card_nonce = Some(card_nonce);
    identity.card_revision = card_revision;
    Ok(identity)
}

/// Rotates the card when its stored nonce does not decode, so the fresh value replicates at a
/// higher revision. A readable identity passes through unchanged. The rotation applies only while
/// the row still holds `stored_nonce`, the text the identity was read from, so a nonce another
/// device stored since is kept; the identity then carries that stored card instead.
pub(crate) async fn heal_unreadable_nonce(
    pool: &SqlitePool,
    mut identity: LocalIdentity,
    stored_nonce: &str,
) -> Result<LocalIdentity, ContactsError> {
    if identity.card_nonce.is_some() {
        return Ok(identity);
    }
    if let Some((card_nonce, card_revision)) = replace_nonce(pool, Some(stored_nonce)).await? {
        identity.card_nonce = Some(card_nonce);
        identity.card_revision = card_revision;
        return Ok(identity);
    }
    let (card_nonce, card_revision): (String, i64) =
        sqlx::query_as("SELECT card_nonce, card_revision FROM contact_card WHERE key = 'card'")
            .fetch_one(pool)
            .await
            .map_err(|error| format!("read contact card: {error}"))?;
    identity.card_nonce = decode_nonce(&card_nonce);
    identity.card_revision = card_revision;
    Ok(identity)
}

/// Stores a fresh card nonce and returns it with the stored revision. With `expected`, the row is
/// replaced only while it still holds that text, and `None` means it did not.
async fn replace_nonce(
    pool: &SqlitePool,
    expected: Option<&str>,
) -> Result<Option<([u8; CARD_NONCE_BYTES], i64)>, ContactsError> {
    let mut card_nonce = [0u8; CARD_NONCE_BYTES];
    random_bytes(&mut card_nonce)
        .map_err(|error| ContactsError::Failed(format!("generate card nonce: {error}")))?;
    let now = super::store::format_time(super::store::now());
    let revision: Option<i64> = sqlx::query_scalar(
        "UPDATE contact_card
         SET card_nonce = ?, card_revision = MIN(card_revision, ? - 1) + 1, updated_at = ?
         WHERE key = 'card' AND (? IS NULL OR card_nonce = ?)
         RETURNING card_revision",
    )
    .bind(encode_nonce(&card_nonce))
    .bind(MAX_CONTACT_CARD_REVISION)
    .bind(now)
    .bind(expected)
    .bind(expected)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("rotate contact card: {error}"))?;
    Ok(revision.map(|revision| (card_nonce, revision)))
}

#[cfg(test)]
mod tests {
    use super::super::identity::{
        ExistingIdentity, IdentityRow, existing_identity, identity_from_row, load_identity_row,
    };
    use super::*;
    use ganbaru_contacts::PersonKeyPair;
    use ganbaru_db::test_support::migrated_memory_pool;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const AT: &str = "2026-10-22T10:51:41.000Z";
    const UNREADABLE_NONCE: &str = "!!!!!!!!!!!!!!!!!!!!!!";

    /// A vault whose shared card row holds `revision`, and an identity reading it. The value
    /// trigger is dropped so a test can hold a row no current write admits.
    async fn card_at_revision(revision: i64) -> (SqlitePool, LocalIdentity) {
        let pool = migrated_memory_pool().await;
        sqlx::raw_sql("DROP TRIGGER sync_values_contact_card_insert")
            .execute(&pool)
            .await
            .unwrap();
        let mut card_nonce = [0u8; CARD_NONCE_BYTES];
        random_bytes(&mut card_nonce).unwrap();
        sqlx::query(
            "INSERT INTO contact_card (key, card_nonce, card_revision, updated_at)
             VALUES ('card', ?, ?, ?)",
        )
        .bind(encode_nonce(&card_nonce))
        .bind(revision)
        .bind(AT)
        .execute(&pool)
        .await
        .unwrap();
        let (_, key) = PersonKeyPair::generate().unwrap();
        let identity = LocalIdentity {
            public_key: key.public_key(),
            card_nonce: Some(card_nonce),
            card_revision: revision,
            key: None,
        };
        (pool, identity)
    }

    async fn stored_card(pool: &SqlitePool) -> (String, i64) {
        sqlx::query_as("SELECT card_nonce, card_revision FROM contact_card WHERE key = 'card'")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A vault whose stored card holds a nonce no reader can decode at `revision`, with its
    /// identity row.
    async fn unreadable_card_row(revision: i64) -> (SqlitePool, IdentityRow) {
        let (pool, identity) = card_at_revision(revision).await;
        sqlx::query("UPDATE contact_card SET card_nonce = ?")
            .bind(UNREADABLE_NONCE)
            .execute(&pool)
            .await
            .unwrap();
        insert_identity_row(&pool, &identity).await;
        let row = load_identity_row(&pool).await.unwrap().unwrap();
        (pool, row)
    }

    async fn insert_identity_row(pool: &SqlitePool, identity: &LocalIdentity) {
        sqlx::query(
            "INSERT INTO contacts_local_identity (singleton, public_key, created_at)
             VALUES (1, ?, ?)",
        )
        .bind(identity.public_key.to_text())
        .bind(AT)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn no_key_copy() -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }

    fn ready(existing: ExistingIdentity) -> LocalIdentity {
        match existing {
            ExistingIdentity::Ready(identity) => *identity,
            ExistingIdentity::Missing(_) => panic!("the identity was reported missing"),
        }
    }

    #[tokio::test]
    async fn existing_identity_heals_an_unreadable_card() {
        let (pool, _) = unreadable_card_row(5).await;

        let identity = ready(existing_identity(&pool, no_key_copy).await.unwrap());

        let (nonce, revision) = stored_card(&pool).await;
        assert!(decode_nonce(&nonce).is_some(), "{nonce}");
        assert_eq!(revision, 6);
        assert_eq!(identity.card_nonce, decode_nonce(&nonce));
        assert_eq!(identity.card_revision, 6);
    }

    #[tokio::test]
    async fn existing_identity_takes_a_readable_card_without_a_second_read() {
        let (pool, identity) = card_at_revision(5).await;
        insert_identity_row(&pool, &identity).await;
        let stored = stored_card(&pool).await;
        let key_reads = AtomicUsize::new(0);
        let reads = &key_reads;

        let loaded = ready(
            existing_identity(&pool, move || async move {
                reads.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            })
            .await
            .unwrap(),
        );

        assert_eq!(stored_card(&pool).await, stored);
        assert_eq!(loaded.card_nonce, identity.card_nonce);
        assert_eq!(key_reads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn existing_identity_reports_a_vault_without_one() {
        let (pool, _) = card_at_revision(1).await;

        let existing = existing_identity(&pool, no_key_copy).await.unwrap();

        assert!(matches!(existing, ExistingIdentity::Missing(_)));
    }

    #[tokio::test]
    async fn heal_keeps_a_peer_nonce_merged_after_the_reload() {
        let (pool, _) = unreadable_card_row(5).await;
        let mut peer_nonce = [0u8; CARD_NONCE_BYTES];
        random_bytes(&mut peer_nonce).unwrap();
        let peer_text = encode_nonce(&peer_nonce);
        let key_reads = AtomicUsize::new(0);
        let (reads, peer, writer) = (&key_reads, peer_text.as_str(), &pool);

        // The key copy is read after the card row on each pass, so the second read stands in for
        // a peer's heal that merges between the locked reload and the repair.
        let identity = ready(
            existing_identity(&pool, move || async move {
                if reads.fetch_add(1, Ordering::SeqCst) == 1 {
                    sqlx::query(
                        "UPDATE contact_card SET card_nonce = ?, card_revision = 6
                         WHERE key = 'card'",
                    )
                    .bind(peer)
                    .execute(writer)
                    .await
                    .unwrap();
                }
                Ok(None)
            })
            .await
            .unwrap(),
        );

        assert_eq!(stored_card(&pool).await, (peer_text, 6));
        assert_eq!(identity.card_nonce, Some(peer_nonce));
        assert_eq!(identity.card_revision, 6);
    }

    #[tokio::test]
    async fn heal_stores_a_decodable_nonce_at_a_higher_revision() {
        let (pool, row) = unreadable_card_row(5).await;

        let identity = identity_from_row(row, None);
        assert!(
            identity.is_ok(),
            "an unreadable nonce failed the identity: {:?}",
            identity.as_ref().err()
        );
        let identity = identity.unwrap();
        assert_eq!(identity.card_nonce, None);
        assert!(matches!(
            identity.readable_nonce(),
            Err(ContactsError::Failed(_))
        ));
        let healed = heal_unreadable_nonce(&pool, identity, UNREADABLE_NONCE)
            .await
            .unwrap();

        let (nonce, revision) = stored_card(&pool).await;
        assert!(decode_nonce(&nonce).is_some(), "{nonce}");
        assert_eq!(revision, 6);
        assert_eq!(healed.card_revision, revision);
        assert_eq!(healed.card_nonce, decode_nonce(&nonce));
    }

    #[tokio::test]
    async fn heal_leaves_a_readable_card_alone() {
        let (pool, identity) = card_at_revision(5).await;
        let stored = stored_card(&pool).await;

        let healed = heal_unreadable_nonce(&pool, identity, &stored.0)
            .await
            .unwrap();

        assert_eq!(stored_card(&pool).await, stored);
        assert_eq!(healed.card_revision, 5);
    }

    #[tokio::test]
    async fn rotate_card_saturates_at_revision_bound() {
        let (pool, identity) = card_at_revision(MAX_CONTACT_CARD_REVISION).await;
        let issued = identity.card_nonce;

        let rotated = rotate_card(&pool, identity).await.unwrap();

        assert_ne!(rotated.card_nonce, issued);
        assert_eq!(rotated.card_revision, MAX_CONTACT_CARD_REVISION);
        assert_eq!(
            stored_card(&pool).await,
            (
                encode_nonce(&rotated.card_nonce.unwrap()),
                MAX_CONTACT_CARD_REVISION
            )
        );
    }

    #[tokio::test]
    async fn rotate_card_replaces_a_nonce_held_at_the_largest_integer() {
        let (pool, identity) = card_at_revision(i64::MAX).await;
        let issued = identity.card_nonce;

        let rotated = rotate_card(&pool, identity).await;

        assert!(
            rotated.is_ok(),
            "rotation failed: {:?}",
            rotated.as_ref().err()
        );
        let rotated = rotated.unwrap();
        assert_ne!(rotated.card_nonce, issued);
        assert_eq!(rotated.card_revision, MAX_CONTACT_CARD_REVISION);
    }

    #[tokio::test]
    async fn rotate_card_advances_the_revision_below_the_bound() {
        let (pool, identity) = card_at_revision(MAX_CONTACT_CARD_REVISION - 1).await;

        let rotated = rotate_card(&pool, identity).await.unwrap();

        assert_eq!(rotated.card_revision, MAX_CONTACT_CARD_REVISION);
    }
}
