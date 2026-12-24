//! A removal between people whose desktops never reach each other: what the removed person's
//! saved credential reads at the relay, and how a member who was offline catches up.

use super::relay_proposals::assert_apart;
use super::*;
use crate::relay::Connection;
use crate::relay::epoch::open_entry;
use ganbaru_sync_network::dial::LoopbackPolicy;
use ganbaru_sync_network::protocol::relay::{
    RELAY_AUTH_DOMAIN, RelayRefusalCode, RelayRequest, RelayResponse, decode_relay_bytes,
    encode_relay_asset, encode_relay_bytes,
};

const CAROL: &str = "device-carol";
const CAROL_VAULT: &str = "vault-carol";
const CAROL_SEED: [u8; 32] = [23; 32];

/// The space keys `person`'s desktop opens from its own log.
async fn relay_keys(person: &Person, space: SpaceId) -> RelayKeys {
    relay_keys_of(&person.device, space).await
}

fn space_keys(person: &Person) -> crate::keys::SpaceKeys {
    let keys = person.device.host.key_store().expect("key store");
    crate::keys::SpaceKeys::load(keys.as_ref(), person.vault_id).expect("space keys")
}

/// Whether `response` refuses a credential of an epoch that passed.
fn cut(response: &RelayResponse) -> bool {
    matches!(
        response,
        RelayResponse::Refused {
            code: RelayRefusalCode::StaleEpoch,
            ..
        }
    )
}

/// Alice shares, Bob and Carol join, and no desktop reaches another from then on. Alice removes
/// Carol and adds a task: Carol's saved credential reads nothing of it, and Bob, offline
/// throughout, catches up over the relay alone.
#[test]
fn a_removed_person_reads_nothing_new_while_an_offline_member_catches_up() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let inviter = Inviter::new(&network, &relay).await;
        let alice = &inviter.alice;
        let space = inviter.space();
        name_relay_on(&alice.device, &relay).await;
        let mut bob = Person::new(&network, &relay, BOB, BOB_SEED, BOB_VAULT).await;
        let mut carol = Person::new(&network, &relay, CAROL, CAROL_SEED, CAROL_VAULT).await;
        let editing = capabilities(&[Capabilities::EDIT_TASKS, Capabilities::COMMENT]);
        join(&inviter, &mut bob, &relay, editing).await;
        let issued = join(&inviter, &mut carol, &relay, editing).await;
        for person in [&bob, &carol] {
            settle_until(alice, person, "the newest log", || async {
                person.view(space).await.server.is_some()
                    && person.view(space).await == alice.view(space).await
                    && relay_keys(person, space).await.key(1).is_some()
            })
            .await;
        }
        for person in [alice, &bob, &carol] {
            network.set_offline(person.id(), true);
        }
        let dials = network.dials().len();

        // The credential reads content while Carol is a member.
        let saved = relay_keys(&carol, space).await;
        let access = saved
            .key(1)
            .expect("Carol's epoch 1 key")
            .relay_access_key(&space)
            .expect("access key");
        let authenticated = || async {
            let mut connection = Connection::open(&relay.target, space, LoopbackPolicy::Allow)
                .await
                .expect("connect");
            connection.hello().await.expect("hello");
            let signature = access.sign(RELAY_AUTH_DOMAIN, &connection.binding().auth_payload(1));
            let answer = connection
                .request(&RelayRequest::Auth {
                    epoch: 1,
                    signature: encode_relay_bytes(&signature),
                })
                .await
                .expect("auth");
            (connection, answer)
        };
        let (mut open, _) = authenticated().await;
        let pull = RelayRequest::Pull { have: Vec::new() };
        assert!(!cut(&open.request(&pull).await.expect("pull")));

        let device = alice.device_key();
        let remove = sign_device_proposal(
            &Proposal {
                space,
                charter: issued.invitation.invitation.charter_digest(),
                author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
                created_at_ms: now_ms(),
                entry: Entry::PersonRemove(PersonRemove {
                    person_key: carol.key().public_key(),
                }),
            },
            &device,
        )
        .expect("sign person removal");
        alice.sequence(remove).await;
        alice.device.add_task("shared", "task-after", 2).await;
        for _ in 0..SETTLE_ROUNDS {
            alice.device.pass().await;
            if alice.view(space).await.key_epoch == 2 {
                break;
            }
        }
        for _ in 0..2 {
            alice.device.pass().await;
        }
        assert_eq!(alice.view(space).await.key_epoch, 2);

        // The session Carol left open and a new one get nothing of any lane.
        let (mut fresh, answer) = authenticated().await;
        assert!(
            matches!(answer, RelayResponse::Authenticated { .. }),
            "{answer:?}"
        );
        for request in [
            pull,
            RelayRequest::State,
            RelayRequest::AuthorizationPull { after: 0 },
            RelayRequest::AssetQuery {
                assets: vec![encode_relay_asset(&[5; 32])],
            },
            RelayRequest::Push {
                records: vec![encode_relay_bytes(&[0; 40])],
            },
        ] {
            for connection in [&mut open, &mut fresh] {
                let answer = connection.request(&request).await.expect("answer");
                assert!(cut(&answer), "{request:?}: {answer:?}");
            }
        }
        let entries = match fresh.request(&RelayRequest::Epochs { after: 0 }).await {
            Ok(RelayResponse::Epochs { entries, .. }) => entries,
            other => panic!("expected the entry of epoch 2: {other:?}"),
        };
        let [entry] = entries.as_slice() else {
            panic!("expected one entry, got {}", entries.len());
        };
        assert_eq!(entry.epoch, 2);
        let entry = decode_relay_bytes("entry", &entry.entry, 1 << 20).expect("decode the entry");
        assert!(open_entry(&space_keys(&carol), &space, 2, &entry).is_none());
        assert!(open_entry(&space_keys(&bob), &space, 2, &entry).is_some());

        for _ in 0..SETTLE_ROUNDS {
            carol.device.pass().await;
            assert_eq!(carol.device.count("project_tasks", "task-after").await, 0);
        }
        assert!(relay_keys(&carol, space).await.key(2).is_none());

        settle_until(alice, &bob, "Bob catching up", || async {
            bob.device.count("project_tasks", "task-after").await == 1
                && bob.view(space).await == alice.view(space).await
        })
        .await;
        bob.device.add_task("shared", "task-bob-at-two", 3).await;
        settle_until(alice, &bob, "Bob's write", || async {
            alice.device.count("project_tasks", "task-bob-at-two").await == 1
        })
        .await;
        carol.device.pass().await;
        assert_eq!(
            carol.device.count("project_tasks", "task-bob-at-two").await,
            0
        );
        assert_apart(&network, dials);
    });
}
