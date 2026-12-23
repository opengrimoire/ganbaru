//! People who share through the relay beside a full copy of the sharer's vault: the whole life of
//! a share reaches both people through it alone, at the cost it has through a relay of its own,
//! and it holds what the other person sends until a device of the sharer comes for it.

use super::super::chat::post;
use super::private_channel::{
    Held, PrivateRows, create_held, found_private, link_tower, writes_in,
};
use super::relay::{bob_asks, joined_over_relay, through_mailboxes};
use super::*;
use std::sync::atomic::AtomicUsize;

mod server_process;

/// Passes each desktop runs while nothing changes.
const IDLE_PASSES: usize = 5;

/// A door in front of a relay that counts who comes through it.
struct Door {
    address: std::net::SocketAddr,
    connections: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl Door {
    /// Puts a door in front of `relay`, which everyone told of it afterward comes through.
    async fn before(relay: &mut TestRelay) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind a door");
        let address = listener.local_addr().expect("door address");
        let behind = relay.target.endpoints[0].clone();
        let connections = Arc::new(AtomicUsize::new(0));
        let counted = connections.clone();
        let task = tokio::spawn(async move {
            while let Ok((mut outside, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::Relaxed);
                let behind = behind.clone();
                tokio::spawn(async move {
                    if let Ok(mut inside) = tokio::net::TcpStream::connect(&behind).await {
                        // A side that hangs up ends the visit.
                        let _ = tokio::io::copy_bidirectional(&mut outside, &mut inside).await;
                    }
                });
            }
        });
        let endpoints = vec![address.to_string()];
        relay.target.endpoints.clone_from(&endpoints);
        if let Some(companion) = relay
            .full_copy
            .as_mut()
            .and_then(|server| server.companion.as_mut())
        {
            companion.endpoints = endpoints;
            companion.port = address.port();
        }
        Self {
            address,
            connections,
            task,
        }
    }

    fn connections(&self) -> usize {
        self.connections.load(Ordering::Relaxed)
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What the desktops of two people reach for while nothing changes.
#[derive(Debug, PartialEq, Eq)]
struct Idle {
    alice_dials: usize,
    bob_dials: usize,
    relay_connections: usize,
}

/// Bob joins the project through `relay`, and the share lives as [`the_project_lives`] says.
async fn a_share_lives(mut relay: TestRelay) -> Idle {
    let door = Door::before(&mut relay).await;
    let network = Network::default();
    let (mut inviter, mut bob, issued) = joined_over_relay(&network, &relay).await;
    assert_eq!(relay.target.endpoints, [door.address.to_string()]);
    the_project_lives(&network, &door, &mut inviter, &mut bob, &issued).await
}

/// Alice and Bob, who joined the project and share the relay behind `door`, exchange pages, he
/// joins a private channel, both write in it, and Alice removes him, with neither desktop in
/// reach of the other. Returns what the two reach for once everything arrived.
async fn the_project_lives(
    network: &Network,
    door: &Door,
    inviter: &mut Inviter,
    bob: &mut Person,
    issued: &Issued,
) -> Idle {
    network.set_offline(bob.id(), true);
    let apart = network.dials().len();

    add_page(&inviter.alice, "page-alice").await;
    add_page(bob, "page-bob").await;
    let alice = &inviter.alice;
    settle_until(alice, bob, "the pages crossing", || async {
        bob.device.count("notes_pages", "page-alice").await == 1
            && alice.device.count("notes_pages", "page-bob").await == 1
    })
    .await;

    let rows = PrivateRows::of(alice, Held::Channel);
    create_held(alice, &rows).await;
    let private = found_private(inviter, &rows).await;
    let writing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
    admit_bob(alice, bob, private, writing).await;
    let asked = bob_asks(alice, bob, private.0).await;
    let granted = through_mailboxes(&mut inviter.alice, bob, &asked.request).await;
    assert!(granted.is_some(), "a listed person gets into the channel");
    let alice = &inviter.alice;
    settle_until(alice, bob, "the channel reaching Bob", || async {
        bob.device.count("chat_channels", &rows.channel).await == 1
            && bob
                .device
                .count("chat_conversation_items", &rows.item)
                .await
                == 1
            && !joining(bob, private.0).await
    })
    .await;
    let from_alice = post(alice, &rows.conversation, "alice-writes").await;
    let from_bob = post(bob, &rows.conversation, "bob-writes").await;
    settle_until(alice, bob, "the messages crossing", || async {
        bob.device
            .count("chat_conversation_items", &from_alice)
            .await
            == 1
            && alice
                .device
                .count("chat_conversation_items", &from_bob)
                .await
                == 1
    })
    .await;

    for _ in 0..IDLE_PASSES {
        bob.device.pass().await;
        alice.device.pass().await;
    }
    let (dials, connections) = (network.dials().len(), door.connections());
    for _ in 0..IDLE_PASSES {
        bob.device.pass().await;
        alice.device.pass().await;
    }
    let idle = Idle {
        alice_dials: network.dials_by(&alice.device, dials).len(),
        bob_dials: network.dials_by(&bob.device, dials).len(),
        relay_connections: door.connections() - connections,
    };

    let charter = issued.invitation.invitation.charter_digest();
    let epoch = alice.view(inviter.space()).await.key_epoch;
    remove_bob(alice, bob, (inviter.space(), charter)).await;
    for _ in 0..SETTLE_ROUNDS {
        alice.device.pass().await;
        if alice.view(inviter.space()).await.key_epoch > epoch {
            break;
        }
    }
    assert!(alice.view(inviter.space()).await.key_epoch > epoch);
    add_page(alice, "page-after").await;
    for _ in 0..SETTLE_ROUNDS {
        alice.device.pass().await;
        bob.device.pass().await;
        assert_eq!(bob.device.count("notes_pages", "page-after").await, 0);
    }
    assert!(
        network
            .dials()
            .iter()
            .skip(apart)
            .all(|dial| dial.answer.is_none()),
        "nothing but the relay carried any of it"
    );
    idle
}

/// The relay beside a full copy carries a share from the invitation to the removal. It is asked
/// for the shared spaces alone: the sharer's personal space, which goes through a relay of its
/// own once a pass, stays with the full copy.
#[test]
fn a_share_costs_no_more_beside_a_full_copy_than_through_a_relay_of_its_own() {
    block_on(|| async {
        let own = a_share_lives(start_relay().await).await;
        let beside = a_share_lives(start_companion().await).await;
        let expected = Idle {
            relay_connections: own.relay_connections - IDLE_PASSES,
            ..own
        };
        assert_eq!(beside, expected);
    });
}

/// What Bob writes while Alice's desktop is off waits beside her full copy. Her other computer
/// brings it in, and the rest of her devices get it from that computer, never from the relay.
#[test]
fn what_a_person_sends_waits_until_a_device_of_the_sharer_brings_it_in() {
    block_on(|| async {
        let network = Network::default();
        let mut relay = start_companion().await;
        let (inviter, bob, _) = joined_over_relay(&network, &relay).await;
        let alice = &inviter.alice;
        let tower = link_tower(&network, alice, false).await;
        let mut ready = false;
        for _ in 0..4 * SETTLE_ROUNDS {
            alice.device.pass().await;
            tower.pass().await;
            bob.device.pass().await;
            if writes_in(&tower, inviter.space()).await
                && tower.count("notes_folders", FOLDER).await == 1
            {
                ready = true;
                break;
            }
        }
        assert!(ready, "the tower joins the project");
        network.set_offline(bob.id(), true);

        add_page(&bob, "page-late").await;
        for _ in 0..2 {
            bob.device.pass().await;
        }
        network.set_offline(tower.id(), true);
        let mut arrived = false;
        for _ in 0..SETTLE_ROUNDS {
            tower.pass().await;
            if tower.count("notes_pages", "page-late").await == 1 {
                arrived = true;
                break;
            }
        }
        assert!(
            arrived,
            "the tower brings the page in: {:?}",
            tower.runtime.space_statuses()
        );

        relay.stop().await;
        for _ in 0..SETTLE_ROUNDS {
            tower.pass().await;
            if alice.device.count("notes_pages", "page-late").await == 1 {
                return;
            }
        }
        panic!("the page never reached the rest of Alice's devices");
    });
}

/// A vault whose full copy also delivers, and that shares with nobody, asks for nothing more than
/// one whose full copy does not.
#[test]
fn a_vault_that_shares_with_nobody_never_comes_to_the_companion() {
    block_on(|| async {
        let mut costs = Vec::new();
        for delivers in [false, true] {
            let mut relay = start_companion().await;
            let door = Door::before(&mut relay).await;
            let pair = Pair::enrolled().await;
            let mut server = relay.full_copy.clone().expect("full copy");
            if !delivers {
                server.companion = None;
            }
            set_server(&pair.coordinator, Some(server)).await;
            pair.settle().await;
            pair.dialed.lock().expect("dial log").clear();
            for _ in 0..IDLE_PASSES {
                pair.coordinator.pass().await;
                pair.member.pass().await;
            }
            assert_eq!(door.connections(), 0);
            costs.push(pair.dialed());
        }
        assert_eq!(costs[0], costs[1]);
    });
}
