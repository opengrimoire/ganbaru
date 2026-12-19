//! A share adopted into a project: Alice shares a notes folder on its own, shares the project
//! holding it later, and the folder's log names the project as its parent. Bob, joined to the
//! project alone, learns of the folder by asking the project's anchor for the spaces its log
//! adopted, enrolls in it through the project as he would in a child the project founded, and
//! leaves it once the project removes him. The anchor lists and admits only open shares the
//! project adopted, to live members of the project, and a share with its own list admits
//! nobody it does not list.

use super::*;
use ganbaru_sync_contracts::SpaceParent;
use ganbaru_sync_network::protocol::SyncAdoptedChild;

/// A notes folder Alice shares on its own before the project and never adopts into it.
const APART: &str = "folder-apart";

/// Two shares Alice founded before the project: the one the project adopted and the one kept
/// apart, each with the digest of its charter.
struct EarlierShares {
    adopted: (SpaceId, Digest32),
    apart: (SpaceId, Digest32),
}

/// The charter of a top-level share Alice founds for `root`.
async fn found_share(alice: &Person, root: ScopeRoot) -> ganbaru_sync_contracts::SignedCharter {
    let answer = alice
        .device
        .runtime
        .request_shared_space(root)
        .expect("request a shared space");
    alice.device.pass().await;
    answer
        .await
        .expect("founding answered")
        .expect("found the shared space")
}

/// A notes folder `id` of the project on Alice's device, shared on its own.
async fn shared_folder(alice: &Person, id: &str) -> ganbaru_sync_contracts::SignedCharter {
    sqlx::query(
        "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES (?1, 'shared', ?1, ?2, ?2)",
    )
    .bind(id)
    .bind(TIMESTAMP)
    .execute(&alice.device.pool)
    .await
    .expect("insert a notes folder");
    alice.device.pass().await;
    found_share(
        alice,
        ScopeRoot {
            kind: ScopeKind::NotesFolder,
            key: ganbaru_sync_contracts::RowKey::new(id).expect("row key"),
        },
    )
    .await
}

/// Alice and Bob, with [`FOLDER`] and [`APART`] shared on their own before the project holding
/// them, the log of [`FOLDER`] adopting it into the project with `membership`, and Bob joined
/// to the project.
async fn joined_with_adopted_folder(
    network: &Network,
    relay: &TestRelay,
    membership: SpaceMembership,
) -> (Inviter, Person, Issued, EarlierShares) {
    let alice = Person::new(network, relay, ALICE, ALICE_SEED, ALICE_VAULT).await;
    alice.device.add_project("shared", 0).await;
    let folder = shared_folder(&alice, FOLDER).await;
    let apart = shared_folder(&alice, APART).await;
    let project = found_share(&alice, super::super::super::project_root("shared")).await;
    let adopted = alice
        .device
        .runtime
        .request_space_proposal(
            folder.charter.space,
            SpaceProposal::Sign(Entry::SpaceParent(SpaceParent {
                parent: project.charter.space,
                membership,
            })),
        )
        .expect("request the adoption");
    alice.device.pass().await;
    adopted
        .await
        .expect("adoption answered")
        .expect("adopt the folder");
    let inviter = Inviter {
        alice,
        charter: project,
        scopes: ShareableScopes::for_tests(&[ScopeKind::Project]),
        relay: None,
    };
    let mut bob = Person::new(network, relay, BOB, BOB_SEED, BOB_VAULT).await;
    let editing = capabilities(&[Capabilities::EDIT_NOTES, Capabilities::COMMENT]);
    let issued = join(&inviter, &mut bob, relay, editing).await;
    let shares = EarlierShares {
        adopted: (folder.charter.space, folder.hash()),
        apart: (apart.charter.space, apart.hash()),
    };
    (inviter, bob, issued, shares)
}

/// The spaces Alice's listener says the project `parent` adopted, asked from `from`. A refused
/// request is `Err` with its code.
async fn ask_list(
    network: &Network,
    from: &Device,
    alice: &Person,
    parent: SpaceId,
) -> Result<Vec<SyncAdoptedChild>, String> {
    let answer = ask(
        network,
        from,
        &alice.device,
        ControlMessage::SyncAdoptedChildren {
            protocol_version: protocol::PROTOCOL_VERSION,
            space_id: parent.to_hex(),
            device_id: from.host.0.device_id.clone(),
        },
    )
    .await;
    match answer {
        ControlMessage::SyncAdoptedChildList { children } => Ok(children),
        ControlMessage::Error { code, .. } => Err(code),
        other => panic!("unexpected answer to an adopted space list: {other:?}"),
    }
}

/// The wire form of the adopted share `(space, charter)`.
fn listed((space, charter): (SpaceId, Digest32)) -> SyncAdoptedChild {
    SyncAdoptedChild {
        space_id: space.to_hex(),
        charter_digest: ganbaru_sync_contracts::ids::hex(&charter),
    }
}

/// The anchor lists the folder to Bob's device as a space the project adopted, his device
/// enrolls in it through the project and receives its pages, and once Alice removes him from
/// the project his device leaves the folder's log and a later page never reaches him.
#[test]
fn a_member_enrolls_in_an_adopted_share_until_the_project_removes_them() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued, shares) =
            joined_with_adopted_folder(&network, &relay, SpaceMembership::Inherit).await;
        let folder = shares.adopted.0;
        let alice = &inviter.alice;
        let project = (
            inviter.space(),
            issued.invitation.invitation.charter_digest(),
        );
        assert!(
            !holds(&bob, folder).await,
            "the join carries the project alone"
        );

        add_page(alice, "page-adopted").await;
        settle_until(
            alice,
            &bob,
            "the adopted folder's page reaching Bob",
            || async {
                child_enrolls(alice, folder, bob.id()).await
                    && holds(&bob, folder).await
                    && !joining(&bob, folder).await
                    && bob.device.count("notes_pages", "page-adopted").await == 1
            },
        )
        .await;
        let filed: Option<String> =
            sqlx::query_scalar("SELECT project_id FROM notes_folders WHERE id = ?")
                .bind(FOLDER)
                .fetch_one(&bob.device.pool)
                .await
                .expect("read the folder's project");
        assert_eq!(
            filed.as_deref(),
            Some("shared"),
            "a share its own owner files under their project keeps the project"
        );
        let bob_key = bob.key().public_key();
        assert!(alice.access(folder, &bob_key).await.member);

        remove_bob(alice, &bob, project).await;
        settle_until(alice, &bob, "the adopted folder removing Bob", || async {
            !alice.access(folder, &bob_key).await.member
                && child_removed(alice, folder, bob.id()).await
                && alice.view(folder).await.pending_removal.is_none()
        })
        .await;

        add_page(alice, "page-late").await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert_eq!(
            bob.device.count("notes_pages", "page-late").await,
            0,
            "a page after the removal never reaches Bob"
        );
        assert!(
            !holds(&bob, shares.apart.0).await,
            "a share the project never adopted never reaches Bob"
        );
        assert!(
            ask_list(&network, &bob.device, alice, project.0)
                .await
                .is_err(),
            "a device the project removed gets no list"
        );
    });
}

/// The anchor lists to a project member's device only the share the project adopted, with its
/// charter digest, and nothing to a device the project does not enroll. It refuses an enrollment
/// in a share kept apart, one under another charter, and one in the adopted share once it
/// closed, and sequences none of them.
#[test]
fn the_anchor_lists_and_admits_only_open_shares_the_project_adopted() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _, shares) =
            joined_with_adopted_folder(&network, &relay, SpaceMembership::Inherit).await;
        let alice = &inviter.alice;
        let parent = inviter.space();
        assert_eq!(
            ask_list(&network, &bob.device, alice, parent).await,
            Ok(vec![listed(shares.adopted)])
        );
        assert_eq!(
            ask_list(&network, &bob.laptop, alice, parent).await,
            Err("member_unknown".to_string()),
            "a device the project does not enroll"
        );

        let person = bob.key();
        let device = bob.device_key();
        let (folder, charter) = shares.adopted;
        let refused = [
            (shares.apart, "a share the project never adopted"),
            (
                (folder, shares.apart.1),
                "an adopted share under another charter",
            ),
        ];
        for (target, case) in refused {
            let proposal = enrollment(&bob, &bob.device, &person, &device, target);
            assert_eq!(
                ask_enroll(&network, &bob.device, alice, parent, &proposal).await,
                Ok(Err(ProposalRejection::ChildNotBound)),
                "{case}"
            );
        }
        assert!(!child_enrolls(alice, shares.apart.0, bob.id()).await);

        alice
            .device
            .runtime
            .request_stop_sharing(folder)
            .expect("ask to stop sharing the folder");
        settle_until(alice, &bob, "the adopted folder closing", || async {
            ask_list(&network, &bob.device, alice, parent)
                .await
                .is_ok_and(|children| children.is_empty())
        })
        .await;
        let proposal = enrollment(&bob, &bob.device, &person, &device, (folder, charter));
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, parent, &proposal).await,
            Ok(Err(ProposalRejection::ChildNotBound)),
            "a closed adopted share"
        );
    });
}

/// An adopted share whose link keeps its own member list gives a project member it does not
/// list nothing: the anchor still lists it, Bob's pass asks to enroll and is refused, and his
/// device never holds the share.
#[test]
fn an_adopted_share_with_its_own_list_gives_an_unlisted_member_nothing() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, _, shares) =
            joined_with_adopted_folder(&network, &relay, SpaceMembership::Explicit).await;
        let alice = &inviter.alice;
        let (folder, charter) = shares.adopted;
        add_page(alice, "page-private").await;
        for _ in 0..SETTLE_ROUNDS {
            bob.device.pass().await;
            alice.device.pass().await;
        }
        assert_eq!(
            ask_list(&network, &bob.device, alice, inviter.space()).await,
            Ok(vec![listed(shares.adopted)])
        );
        assert!(!holds(&bob, folder).await);
        assert!(!stores(&bob, folder), "Bob keeps no files of the share");
        assert_eq!(bob.device.count("notes_pages", "page-private").await, 0);
        assert!(!child_enrolls(alice, folder, bob.id()).await);
        let proposal = enrollment(
            &bob,
            &bob.device,
            &bob.key(),
            &bob.device_key(),
            (folder, charter),
        );
        assert_eq!(
            ask_enroll(&network, &bob.device, alice, inviter.space(), &proposal).await,
            Ok(Err(ProposalRejection::NotListed))
        );
    });
}
