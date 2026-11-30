//! Naming the sharer's relay on shared spaces: at founding and for spaces founded before the
//! personal space named one, and what a claim that fails leaves behind.

use super::super::name_relay::{RelayNaming, cut};
use super::*;
use crate::relay::RelayProblem;
use crate::service::RelayNamingProblem;
use ganbaru_server::store::ClaimPolicy;
use std::time::Instant;

/// Founds a shared space rooted at `project` on `device`, with the one pass that founds it.
async fn found(device: &Device, project: &str) -> SpaceId {
    let answer = device
        .runtime
        .request_shared_space(project_root(project))
        .expect("request shared space");
    device.pass().await;
    answer
        .await
        .expect("founding answered")
        .expect("found shared space")
        .charter
        .space
}

/// The anchor desktop of a vault with the project `one`, linked to a laptop that never syncs.
async fn sharer() -> Device {
    let device = Device::new(COORDINATOR, Arc::new(NoDialer)).await;
    let laptop = Device::new(MEMBER, Arc::new(NoDialer)).await;
    link_to(&device, &laptop, "Laptop").await;
    device.pass().await;
    device.add_project("one", 0).await;
    device.pass().await;
    device
}

/// The claims `relay` takes from one claimant from now on.
async fn allow_claims(relay: &mut TestRelay, max_claims_per_claimant: u64) {
    relay.store = relay.store.clone().with_claim_policy(ClaimPolicy {
        max_claims_per_claimant,
    });
    relay.stop().await;
    relay.restart().await;
}

/// Ends the wait of the last failed attempt on `space`.
async fn end_wait(device: &Device, space: SpaceId) {
    let mut state = device.state.lock().await;
    let naming = &mut state
        .spaces
        .states
        .get_mut(&space)
        .expect("space state")
        .naming;
    let RelayNaming::Waiting { until, .. } = naming else {
        panic!("the space waits for no attempt");
    };
    *until = Instant::now();
}

async fn assert_direct(device: &Device, space: SpaceId, problem: RelayNamingProblem) {
    assert_eq!(view_of(device, space).await.server, None);
    let status = space_status(device, space);
    assert_eq!(status.relay_naming, Some(problem));
    assert_eq!(status.problem, None, "a failed claim fails no pass");
    assert_eq!(status.relay, None);
}

async fn assert_named(device: &Device, space: SpaceId, relay: &TestRelay) {
    assert_eq!(
        view_of(device, space).await.server,
        Some(relay_server(relay))
    );
    let status = space_status(device, space);
    assert_eq!(status.relay_naming, None);
    let delivery = status.relay.expect("the relay step ran");
    assert_eq!(delivery.problem, None);
}

#[test]
fn the_pass_that_founds_a_space_names_the_relay_on_it() {
    block_on(|| async {
        let device = sharer().await;
        let relay = start_relay().await;
        name_relay_on(&device, &relay).await;
        let space = found(&device, "one").await;
        assert_named(&device, space, &relay).await;
        // The personal space holds the claim, and later passes add no entry.
        let named = view_of(&device, space).await.revision;
        device.pass().await;
        assert_eq!(view_of(&device, space).await.revision, named);
    });
}

#[test]
fn a_space_founded_before_the_relay_names_it_on_a_later_pass_and_members_do_nothing() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        let spaces = [one.charter.space, two.charter.space];
        for space in spaces {
            let status = space_status(&pair.coordinator, space);
            assert_eq!(view_of(&pair.coordinator, space).await.server, None);
            assert_eq!(status.relay_naming, None, "no relay to name");
        }
        let relay = start_relay().await;
        name_relay_on(&pair.coordinator, &relay).await;
        for space in spaces {
            assert_named(&pair.coordinator, space, &relay).await;
        }
        let revision = view_of(&pair.coordinator, spaces[0]).await.revision;
        pair.settle().await;
        for space in spaces {
            assert_named(&pair.member, space, &relay).await;
        }
        assert_eq!(
            view_of(&pair.member, spaces[0]).await.revision,
            revision,
            "only the anchor names the relay"
        );
    });
}

#[test]
fn a_relay_outage_at_founding_leaves_the_space_direct_until_a_later_pass() {
    block_on(|| async {
        let device = sharer().await;
        let mut relay = start_relay().await;
        name_relay_on(&device, &relay).await;
        relay.stop().await;
        let one = found(&device, "one").await;
        let unreachable = RelayNamingProblem::Fault(RelayProblem::Unreachable);
        assert_direct(&device, one, unreachable).await;
        relay.restart().await;
        // The relay is not asked again before the wait ends.
        device.pass().await;
        assert_direct(&device, one, unreachable).await;
        end_wait(&device, one).await;
        device.pass().await;
        assert_named(&device, one, &relay).await;
    });
}

#[test]
fn one_unreachable_attempt_holds_the_other_spaces_of_the_pass_back() {
    block_on(|| async {
        let device = sharer().await;
        device.add_project("two", 1).await;
        let spaces = [found(&device, "one").await, found(&device, "two").await];
        let mut relay = start_relay().await;
        allow_claims(&mut relay, 0).await;
        name_relay_on(&device, &relay).await;
        for space in spaces {
            assert_direct(&device, space, RelayNamingProblem::ClaimLimit).await;
            end_wait(&device, space).await;
        }
        relay.stop().await;
        device.pass().await;
        let problems = spaces.map(|space| space_status(&device, space).relay_naming);
        let unreachable = RelayNamingProblem::Fault(RelayProblem::Unreachable);
        assert_eq!(
            problems
                .iter()
                .filter(|problem| **problem == Some(unreachable))
                .count(),
            1,
            "{problems:?}"
        );
        assert!(problems.contains(&Some(RelayNamingProblem::ClaimLimit)));
    });
}

#[test]
fn a_full_claim_limit_leaves_further_spaces_direct_and_is_tried_again() {
    block_on(|| async {
        let device = sharer().await;
        device.add_project("two", 1).await;
        let mut relay = start_relay().await;
        allow_claims(&mut relay, 1).await;
        name_relay_on(&device, &relay).await;
        let one = found(&device, "one").await;
        let two = found(&device, "two").await;
        assert_named(&device, one, &relay).await;
        assert_direct(&device, two, RelayNamingProblem::ClaimLimit).await;
        allow_claims(&mut relay, 2).await;
        device.pass().await;
        assert_direct(&device, two, RelayNamingProblem::ClaimLimit).await;
        end_wait(&device, two).await;
        device.pass().await;
        assert_named(&device, two, &relay).await;
    });
}

#[test]
fn a_claim_without_its_configuration_is_finished_on_a_later_pass() {
    block_on(|| async {
        let device = sharer().await;
        let space = found(&device, "one").await;
        cut::AFTER_CLAIM.lock().expect("cut lock").insert(space);
        let relay = start_relay().await;
        name_relay_on(&device, &relay).await;
        assert_direct(
            &device,
            space,
            RelayNamingProblem::Fault(RelayProblem::Failed),
        )
        .await;
        cut::AFTER_CLAIM.lock().expect("cut lock").remove(&space);
        end_wait(&device, space).await;
        device.pass().await;
        assert_named(&device, space, &relay).await;
    });
}

#[test]
fn a_space_the_relay_holds_for_someone_else_stays_direct() {
    block_on(|| async {
        let device = sharer().await;
        device.add_project("two", 1).await;
        let one = found(&device, "one").await;
        let two = found(&device, "two").await;
        let relay = start_relay().await;
        let personal = SpaceId::personal(VAULT_ID);
        let store = device.host.key_store().expect("key store");
        let admin = |space| {
            read_admin_key(store.as_ref(), VAULT_ID, &space)
                .expect("read admin key")
                .expect("admin key")
        };
        // Another access key under this device's admin key, then this space's access key under
        // another admin key: neither is this device's claim.
        let foreign_key = relay_keys_of(&device, personal).await;
        claim_with_token(
            &relay,
            one,
            foreign_key.key(1).expect("epoch 1 key"),
            &admin(one),
        )
        .await;
        let own_key = relay_keys_of(&device, two).await;
        claim_with_token(
            &relay,
            two,
            own_key.key(1).expect("epoch 1 key"),
            &admin(personal),
        )
        .await;
        name_relay_on(&device, &relay).await;
        assert_direct(&device, one, RelayNamingProblem::TakenByOther).await;
        assert_direct(&device, two, RelayNamingProblem::TakenByOther).await;
    });
}

#[test]
fn a_relay_that_does_not_know_the_personal_space_takes_no_claim() {
    block_on(|| async {
        let device = sharer().await;
        let space = found(&device, "one").await;
        let relay = start_relay().await;
        // The personal log names a relay the personal space was never claimed on.
        let answer = device
            .runtime
            .request_authority(crate::service::AuthorityAction::SetServer(Some(
                relay_server(&relay),
            )))
            .expect("request the server configuration");
        device.pass().await;
        answer
            .await
            .expect("configuration answered")
            .expect("name the relay");
        device.pass().await;
        assert_direct(&device, space, RelayNamingProblem::NotClaimant).await;
    });
}
