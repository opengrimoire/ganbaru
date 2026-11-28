//! A share adopted into a project: Alice shares a notes folder on its own, shares the project
//! holding it later, and the folder's log names the project as its parent. Bob, joined to the
//! project alone, learns of the folder by asking the project's anchor for the spaces its log
//! adopted, enrolls in it through the project as he would in a child the project founded, and
//! leaves it once the project removes him.

use super::*;
use ganbaru_sync_contracts::SpaceParent;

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

/// Alice and Bob, with [`FOLDER`] shared on its own before the project holding it, the folder's
/// log adopting it into the project with inherited membership, and Bob joined to the project.
/// Returns the folder's space and the digest of its charter beside the usual triple.
async fn joined_with_adopted_folder(
    network: &Network,
    relay: &TestRelay,
) -> (Inviter, Person, Issued, (SpaceId, Digest32)) {
    let alice = Person::new(network, relay, ALICE, ALICE_SEED, ALICE_VAULT).await;
    alice.device.add_project("shared", 0).await;
    sqlx::query(
        "INSERT INTO notes_folders (id, project_id, name, created_time, last_edited_time)
         VALUES (?1, 'shared', ?1, ?2, ?2)",
    )
    .bind(FOLDER)
    .bind(TIMESTAMP)
    .execute(&alice.device.pool)
    .await
    .expect("insert a notes folder");
    alice.device.pass().await;
    let folder = found_share(
        &alice,
        ScopeRoot {
            kind: ScopeKind::NotesFolder,
            key: ganbaru_sync_contracts::RowKey::new(FOLDER).expect("row key"),
        },
    )
    .await;
    let project = found_share(&alice, super::super::super::project_root("shared")).await;
    let adopted = alice
        .device
        .runtime
        .request_space_proposal(
            folder.charter.space,
            SpaceProposal::Sign(Entry::SpaceParent(SpaceParent {
                parent: project.charter.space,
                membership: SpaceMembership::Inherit,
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
    (inviter, bob, issued, (folder.charter.space, folder.hash()))
}

/// The anchor lists the folder to Bob's device as a space the project adopted, his device
/// enrolls in it through the project and receives its pages, and once Alice removes him from
/// the project his device leaves the folder's log and a later page never reaches him.
#[test]
fn a_member_enrolls_in_an_adopted_share_until_the_project_removes_them() {
    block_on(|| async {
        let relay = start_relay().await;
        let network = Network::default();
        let (inviter, bob, issued, (folder, _)) =
            joined_with_adopted_folder(&network, &relay).await;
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
                child_enrolls(alice, folder, BOB).await
                    && holds(&bob, folder).await
                    && !joining(&bob, folder).await
                    && bob.device.count("notes_pages", "page-adopted").await == 1
            },
        )
        .await;
        let bob_key = bob.key().public_key();
        assert!(alice.access(folder, &bob_key).await.member);

        remove_bob(alice, &bob, project).await;
        settle_until(alice, &bob, "the adopted folder removing Bob", || async {
            !alice.access(folder, &bob_key).await.member
                && child_removed(alice, folder, BOB).await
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
    });
}
