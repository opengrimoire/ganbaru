//! Mailbox storage: creation under a setup token and the global cap, deposits bounded per
//! mailbox and per source with digest deduplication, owner checks, paging, acknowledgement,
//! removal, and retention.

use super::{DAY_MS, TempDir, code_of, open_store};
use crate::limits::SourceKey;
use crate::store::{MailboxPolicy, RelayStore, RetentionPolicy};
use ganbaru_sync_contracts::MailboxOwnerPublicKey;
use ganbaru_sync_contracts::mailbox::{
    MAILBOX_CLOCK_TOLERANCE_MS, MAX_MAILBOX_MESSAGE_BYTES, MAX_MAILBOX_MESSAGE_LIFETIME_MS,
    MailboxId,
};
use ganbaru_sync_network::protocol::relay::{
    MAX_RELAY_MAILBOX_PAGE_MESSAGES, RelayDepositOutcome, RelayRefusalCode, RelaySetupToken,
};

const NOW_MS: i64 = 1_800_000_000_000;

fn mailbox(byte: u8) -> MailboxId {
    MailboxId::from_bytes([byte; 16])
}

fn owner(byte: u8) -> MailboxOwnerPublicKey {
    ganbaru_sync_contracts::MailboxOwnerKeyPair::from_seed(&[byte; 32])
        .unwrap()
        .public_key()
}

fn source(last: u8) -> SourceKey {
    SourceKey::V4([203, 0, 113, last])
}

async fn token(store: &RelayStore) -> RelaySetupToken {
    let token = RelaySetupToken::generate().unwrap();
    store
        .add_setup_token(&token, NOW_MS + DAY_MS)
        .await
        .unwrap();
    token
}

async fn store_with(dir: &TempDir, policy: MailboxPolicy) -> RelayStore {
    open_store(dir, RetentionPolicy::default())
        .await
        .with_mailbox_policy(policy)
}

async fn created(store: &RelayStore, id: MailboxId, key: &MailboxOwnerPublicKey) {
    let token = token(store).await;
    store
        .create_mailbox(&id, key, &token, NOW_MS)
        .await
        .unwrap();
}

#[tokio::test]
async fn creation_needs_a_live_token_once_and_respects_the_global_cap() {
    let dir = TempDir::new();
    let store = store_with(
        &dir,
        MailboxPolicy {
            max_mailboxes: 1,
            ..MailboxPolicy::default()
        },
    )
    .await;
    let unknown = RelaySetupToken::generate().unwrap();
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(1), &owner(1), &unknown, NOW_MS)
                .await
        ),
        RelayRefusalCode::Token
    );
    let expired = RelaySetupToken::generate().unwrap();
    store.add_setup_token(&expired, NOW_MS).await.unwrap();
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(1), &owner(1), &expired, NOW_MS)
                .await
        ),
        RelayRefusalCode::Token
    );
    let first = token(&store).await;
    store
        .create_mailbox(&mailbox(1), &owner(1), &first, NOW_MS)
        .await
        .unwrap();
    // The token is spent.
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(2), &owner(2), &first, NOW_MS)
                .await
        ),
        RelayRefusalCode::Token
    );
    // An existing mailbox and the cap refuse without spending the token.
    let second = token(&store).await;
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(1), &owner(2), &second, NOW_MS)
                .await
        ),
        RelayRefusalCode::MailboxExists
    );
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(2), &owner(2), &second, NOW_MS)
                .await
        ),
        RelayRefusalCode::MailboxFull
    );
    assert_eq!(store.mailbox_count().await.unwrap(), 1);
    assert_eq!(store.mailbox_owner(&mailbox(1)).await.unwrap(), owner(1));
    assert_eq!(
        code_of(store.mailbox_owner(&mailbox(2)).await),
        RelayRefusalCode::UnknownMailbox
    );
}

#[tokio::test]
async fn a_zero_cap_refuses_every_creation() {
    let dir = TempDir::new();
    let store = store_with(
        &dir,
        MailboxPolicy {
            max_mailboxes: 0,
            ..MailboxPolicy::default()
        },
    )
    .await;
    let token = token(&store).await;
    assert_eq!(
        code_of(
            store
                .create_mailbox(&mailbox(1), &owner(1), &token, NOW_MS)
                .await
        ),
        RelayRefusalCode::MailboxFull
    );
}

#[tokio::test]
async fn deposits_are_bounded_per_mailbox_and_per_source_and_deduplicated() {
    let dir = TempDir::new();
    let store = store_with(
        &dir,
        MailboxPolicy {
            max_mailboxes: 4,
            max_messages: 3,
            max_messages_per_source: 2,
        },
    )
    .await;
    let id = mailbox(1);
    assert_eq!(
        code_of(store.deposit(&id, b"sealed", source(1), NOW_MS).await),
        RelayRefusalCode::UnknownMailbox
    );
    created(&store, id, &owner(1)).await;
    assert_eq!(
        code_of(store.deposit(&id, b"", source(1), NOW_MS).await),
        RelayRefusalCode::BadRequest
    );
    assert_eq!(
        code_of(
            store
                .deposit(
                    &id,
                    &vec![1; MAX_MAILBOX_MESSAGE_BYTES + 1],
                    source(1),
                    NOW_MS
                )
                .await
        ),
        RelayRefusalCode::BadRequest
    );
    assert_eq!(
        store.deposit(&id, b"one", source(1), NOW_MS).await.unwrap(),
        RelayDepositOutcome::Stored
    );
    // The same bytes again take no quota.
    assert_eq!(
        store.deposit(&id, b"one", source(2), NOW_MS).await.unwrap(),
        RelayDepositOutcome::Duplicate
    );
    assert_eq!(
        store.deposit(&id, b"two", source(1), NOW_MS).await.unwrap(),
        RelayDepositOutcome::Stored
    );
    assert_eq!(
        code_of(store.deposit(&id, b"three", source(1), NOW_MS).await),
        RelayRefusalCode::MailboxFull
    );
    assert_eq!(
        store
            .deposit(&id, b"three", source(2), NOW_MS)
            .await
            .unwrap(),
        RelayDepositOutcome::Stored
    );
    assert_eq!(
        code_of(store.deposit(&id, b"four", source(3), NOW_MS).await),
        RelayRefusalCode::MailboxFull
    );
    let page = store.poll_mailbox(&id, &owner(1), 0).await.unwrap();
    let bodies: Vec<&[u8]> = page
        .messages
        .iter()
        .map(|stored| stored.message.as_slice())
        .collect();
    assert_eq!(bodies, [&b"one"[..], b"two", b"three"]);
    // Each message carries the time the relay stored it, which judges a code's expiry.
    assert!(
        page.messages
            .iter()
            .all(|stored| u64::try_from(NOW_MS).ok() == Some(stored.stored_at_ms))
    );
    assert!(!page.more);
}

#[tokio::test]
async fn only_the_owner_polls_acknowledges_and_removes() {
    let dir = TempDir::new();
    let store = store_with(&dir, MailboxPolicy::default()).await;
    let id = mailbox(1);
    created(&store, id, &owner(1)).await;
    store.deposit(&id, b"one", source(1), NOW_MS).await.unwrap();
    assert_eq!(
        code_of(store.poll_mailbox(&id, &owner(2), 0).await),
        RelayRefusalCode::UnknownMailbox
    );
    assert_eq!(
        code_of(store.acknowledge_mailbox(&id, &owner(2), 10).await),
        RelayRefusalCode::UnknownMailbox
    );
    assert_eq!(
        code_of(store.remove_mailbox(&id, &owner(2)).await),
        RelayRefusalCode::UnknownMailbox
    );
    store.remove_mailbox(&id, &owner(1)).await.unwrap();
    assert_eq!(store.mailbox_count().await.unwrap(), 0);
    // A mailbox created again under another key is out of the first owner's reach, and holds
    // nothing of the removed one.
    created(&store, id, &owner(2)).await;
    assert_eq!(
        code_of(store.poll_mailbox(&id, &owner(1), 0).await),
        RelayRefusalCode::UnknownMailbox
    );
    let page = store.poll_mailbox(&id, &owner(2), 0).await.unwrap();
    assert!(page.messages.is_empty());
    assert_eq!(
        store.deposit(&id, b"one", source(1), NOW_MS).await.unwrap(),
        RelayDepositOutcome::Stored
    );
}

#[tokio::test]
async fn polls_page_and_acknowledged_digests_still_refuse_a_replay() {
    let dir = TempDir::new();
    let store = store_with(
        &dir,
        MailboxPolicy {
            max_mailboxes: 1,
            max_messages: 256,
            max_messages_per_source: 256,
        },
    )
    .await;
    let id = mailbox(1);
    created(&store, id, &owner(1)).await;
    let count = MAX_RELAY_MAILBOX_PAGE_MESSAGES + 3;
    for index in 0..count {
        let bytes = format!("message {index}");
        store
            .deposit(&id, bytes.as_bytes(), source(1), NOW_MS)
            .await
            .unwrap();
    }
    let first = store.poll_mailbox(&id, &owner(1), 0).await.unwrap();
    assert_eq!(first.messages.len(), MAX_RELAY_MAILBOX_PAGE_MESSAGES);
    assert!(first.more);
    let last = first.messages.last().unwrap().seq;
    let second = store.poll_mailbox(&id, &owner(1), last).await.unwrap();
    assert_eq!(second.messages.len(), 3);
    assert!(!second.more);
    assert!(second.messages.iter().all(|stored| stored.seq > last));

    store
        .acknowledge_mailbox(&id, &owner(1), last)
        .await
        .unwrap();
    let rest = store.poll_mailbox(&id, &owner(1), 0).await.unwrap();
    assert_eq!(rest.messages, second.messages);
    // An acknowledged message deposited again is not stored again.
    assert_eq!(
        store
            .deposit(&id, b"message 0", source(2), NOW_MS)
            .await
            .unwrap(),
        RelayDepositOutcome::Duplicate
    );
}

#[tokio::test]
async fn acknowledged_digests_are_capped_per_mailbox_and_the_oldest_go_first() {
    let dir = TempDir::new();
    let store = store_with(
        &dir,
        MailboxPolicy {
            max_mailboxes: 1,
            max_messages: 2,
            max_messages_per_source: 2,
        },
    )
    .await;
    let id = mailbox(1);
    created(&store, id, &owner(1)).await;
    // Eight digests are kept per message the mailbox may hold, so 16 here; 18 are acknowledged.
    let rounds = 9;
    for round in 0..rounds {
        let now = NOW_MS + i64::from(round);
        for slot in 0..2 {
            let bytes = format!("message {}", round * 2 + slot);
            assert_eq!(
                store
                    .deposit(&id, bytes.as_bytes(), source(1), now)
                    .await
                    .unwrap(),
                RelayDepositOutcome::Stored
            );
        }
        let page = store.poll_mailbox(&id, &owner(1), 0).await.unwrap();
        let last = page.messages.last().unwrap().seq;
        store
            .acknowledge_mailbox(&id, &owner(1), last)
            .await
            .unwrap();
    }
    let later = NOW_MS + i64::from(rounds);
    for evicted in ["message 0", "message 1"] {
        assert_eq!(
            store
                .deposit(&id, evicted.as_bytes(), source(2), later)
                .await
                .unwrap(),
            RelayDepositOutcome::Stored,
            "{evicted}"
        );
    }
    store
        .acknowledge_mailbox(&id, &owner(1), u64::from(u32::MAX))
        .await
        .unwrap();
    // The two replays are now the newest digests and push out messages 2 and 3.
    for kept in ["message 0", "message 4", "message 17"] {
        assert_eq!(
            store
                .deposit(&id, kept.as_bytes(), source(3), later)
                .await
                .unwrap(),
            RelayDepositOutcome::Duplicate,
            "{kept}"
        );
    }
}

#[tokio::test]
async fn the_sweep_drops_messages_and_digests_past_the_longest_lifetime() {
    let dir = TempDir::new();
    let store = store_with(&dir, MailboxPolicy::default()).await;
    let id = mailbox(1);
    created(&store, id, &owner(1)).await;
    store.deposit(&id, b"old", source(1), NOW_MS).await.unwrap();
    store
        .deposit(&id, b"acked", source(1), NOW_MS)
        .await
        .unwrap();
    let acked = store
        .poll_mailbox(&id, &owner(1), 0)
        .await
        .unwrap()
        .messages[1]
        .seq;
    store
        .deposit(&id, b"later", source(1), NOW_MS + DAY_MS)
        .await
        .unwrap();
    store
        .acknowledge_mailbox(&id, &owner(1), acked)
        .await
        .unwrap();
    let retention = MAX_MAILBOX_MESSAGE_LIFETIME_MS + MAILBOX_CLOCK_TOLERANCE_MS;

    store.sweep(NOW_MS + retention - 1).await.unwrap();
    assert_eq!(
        store
            .deposit(&id, b"acked", source(1), NOW_MS + retention - 1)
            .await
            .unwrap(),
        RelayDepositOutcome::Duplicate
    );

    store.sweep(NOW_MS + retention).await.unwrap();
    let page = store.poll_mailbox(&id, &owner(1), 0).await.unwrap();
    let bodies: Vec<&[u8]> = page
        .messages
        .iter()
        .map(|stored| stored.message.as_slice())
        .collect();
    assert_eq!(bodies, [&b"later"[..]]);
    // The mailbox itself stays; the global cap bounds idle mailboxes.
    assert_eq!(store.mailbox_count().await.unwrap(), 1);
}
