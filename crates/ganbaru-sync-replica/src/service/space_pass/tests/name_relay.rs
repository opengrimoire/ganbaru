//! Naming the sharer's relay on shared spaces: at founding and for spaces founded before the
//! personal space named one, and what a claim that fails leaves behind.

use super::super::name_relay::{RelayNaming, claim_key, cut, wanted_relay};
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

/// The anchor desktop of a vault with the project `one`, enrolled with a laptop that never syncs.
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

/// Removes the laptop from `space`, which rotates the space key, and returns the new epoch.
async fn remove_laptop(device: &Device, space: SpaceId) -> u32 {
    let laptop = view_of(device, space)
        .await
        .devices
        .iter()
        .find(|enrolled| enrolled.device_id != device.id())
        .expect("the space enrolls the laptop")
        .device_id
        .clone();
    let store = device.host.key_store().expect("key store");
    let admin = read_admin_key(store.as_ref(), VAULT_ID, &space)
        .expect("read admin key")
        .expect("admin key");
    let ctx = SpaceContext {
        space,
        person_key: person().public_key(),
    };
    let engine = Engine::vault();
    let mut state = device.state.lock().await;
    let writer = state
        .spaces
        .states
        .get_mut(&space)
        .and_then(|space| space.writer.as_mut())
        .expect("shared writer");
    let mut conn = acquire(&device.pool).await.expect("connection");
    authority::remove(
        &engine,
        &mut conn,
        &ctx,
        &admin,
        &mut writer.local(),
        &laptop,
        crate::now_ms().expect("clock"),
    )
    .await
    .expect("remove the laptop");
    drop(conn);
    drop(state);
    view_of(device, space).await.key_epoch
}

#[test]
fn an_anchor_behind_the_key_epoch_of_the_log_claims_nothing() {
    block_on(|| async {
        let device = sharer().await;
        let space = found(&device, "one").await;
        let stale = view_of(&device, space).await.key_epoch;
        // The engine stores every later epoch without an envelope this device opens.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE TRIGGER test_hide_envelopes AFTER INSERT ON sync_space_keys
             WHEN NEW.epoch > {stale} BEGIN
                 UPDATE sync_space_keys SET own_envelope = NULL
                 WHERE space_id = NEW.space_id AND epoch = NEW.epoch;
             END"
        )))
        .execute(&device.pool)
        .await
        .expect("hide later envelopes");
        assert_eq!(remove_laptop(&device, space).await, stale + 1);
        let keys = relay_keys_of(&device, space).await;
        assert_eq!(keys.newest_epoch(), Some(stale));

        let relay = start_relay().await;
        name_relay_on(&device, &relay).await;
        assert_direct(
            &device,
            space,
            RelayNamingProblem::Fault(RelayProblem::NoKeys),
        )
        .await;
        // A token claims only a space the relay does not hold.
        let store = device.host.key_store().expect("key store");
        let admin = read_admin_key(store.as_ref(), VAULT_ID, &space)
            .expect("read admin key")
            .expect("admin key");
        claim_with_token(&relay, space, keys.key(stale).expect("stale key"), &admin).await;
    });
}

#[test]
fn a_claim_takes_the_epoch_of_the_log_only_as_the_newest_key() {
    let space = SpaceId::personal(VAULT_ID);
    let mut keys = RelayKeys::open(
        space,
        &[],
        &crate::keys::SpaceKeys::new(
            ganbaru_sync_contracts::DeviceKeyPair::from_seed(&[7; 32]).expect("device key"),
            ganbaru_sync_contracts::EncryptionKeyPair::generate().expect("encryption key"),
        ),
    );
    for epoch in [1, 2] {
        keys.insert(SpaceKey::generate(epoch).expect("space key"));
    }
    assert!(claim_key(&keys, 1).is_none(), "the log is behind the keys");
    assert_eq!(claim_key(&keys, 2).map(SpaceKey::epoch), Some(2));
    assert!(claim_key(&keys, 3).is_none(), "the keys are behind the log");
}

#[test]
fn a_space_waits_while_a_removal_is_pending_or_either_log_takes_no_entries() {
    block_on(|| async {
        let device = sharer().await;
        let space = found(&device, "one").await;
        let relay = start_relay().await;
        let mut personal = view_of(&device, SpaceId::personal(VAULT_ID)).await;
        personal.server = Some(relay_server(&relay));
        let view = view_of(&device, space).await;
        let own = device.id();
        assert_eq!(wanted_relay(&personal, &view, own), personal.server);
        let mut removing = view.clone();
        removing.pending_removal = Some("laptop".to_string());
        assert_eq!(wanted_relay(&personal, &removing, own), None);
        let mut closed = view.clone();
        closed.closed_revision = Some(1);
        assert_eq!(wanted_relay(&personal, &closed, own), None);
        let mut frozen = view.clone();
        frozen.frozen_at = Some(1);
        assert_eq!(wanted_relay(&personal, &frozen, own), None);
        let mut closed = personal.clone();
        closed.closed_revision = Some(1);
        assert_eq!(wanted_relay(&closed, &view, own), None);
        let mut frozen = personal.clone();
        frozen.frozen_at = Some(1);
        assert_eq!(wanted_relay(&frozen, &view, own), None);
    });
}

#[test]
fn a_space_that_stops_moving_operations_reports_no_naming_problem() {
    block_on(|| async {
        let device = sharer().await;
        let space = found(&device, "one").await;
        let mut relay = start_relay().await;
        allow_claims(&mut relay, 0).await;
        name_relay_on(&device, &relay).await;
        assert_direct(&device, space, RelayNamingProblem::ClaimLimit).await;
        sqlx::query(
            "INSERT INTO sync_space_joins (space_id, revision, entry_hash) VALUES (?, 1, ?)",
        )
        .bind(space.as_bytes().as_slice())
        .bind([7_u8; 32].as_slice())
        .execute(&device.pool)
        .await
        .expect("record a join");
        device.pass().await;
        let status = space_status(&device, space);
        assert!(status.joining);
        assert_eq!(status.relay_naming, None);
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

/// Whether an entry stored for `space` holds `needle`.
async fn log_holds(device: &Device, space: SpaceId, needle: &[u8]) -> bool {
    let entries: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT envelope FROM sync_auth_envelopes WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_all(&device.pool)
            .await
            .expect("stored entries");
    entries
        .iter()
        .any(|entry| entry.windows(needle.len()).any(|part| part == needle))
}

#[test]
fn a_shared_space_names_the_companion_and_nothing_of_the_full_copy() {
    block_on(|| async {
        let device = sharer().await;
        let relay = start_companion().await;
        name_relay_on(&device, &relay).await;
        let space = found(&device, "one").await;
        assert_named(&device, space, &relay).await;
        let personal = SpaceId::personal(VAULT_ID);
        let address = relay.target.endpoints[0].as_bytes();
        assert!(log_holds(&device, space, address).await);
        for full_copy in [FULL_COPY_ENDPOINT.as_bytes(), &FULL_COPY_FINGERPRINT[..]] {
            assert!(log_holds(&device, personal, full_copy).await);
            assert!(!log_holds(&device, space, full_copy).await);
        }
    });
}

#[test]
fn a_full_copy_that_does_not_deliver_leaves_spaces_direct_without_a_problem() {
    block_on(|| async {
        let device = sharer().await;
        let relay = start_companion().await;
        let mut server = relay.full_copy.clone().expect("full copy");
        server.companion = None;
        set_server(&device, Some(server)).await;
        let space = found(&device, "one").await;
        device.pass().await;
        assert_eq!(view_of(&device, space).await.server, None);
        let status = space_status(&device, space);
        assert_eq!(status.relay_naming, None);
        assert_eq!(status.problem, None);
    });
}

#[test]
fn an_own_device_reaches_the_companion_where_it_reaches_the_full_copy() {
    block_on(|| async {
        let device = sharer().await;
        let mut relay = start_companion().await;
        relay.hide_public_address();
        name_relay_on(&device, &relay).await;
        let space = found(&device, "one").await;
        assert_named(&device, space, &relay).await;
        let inner = relay.full_copy.as_ref().expect("full copy");
        let port = inner.companion.as_ref().expect("companion").port;
        let inner = format!("127.0.0.1:{port}");
        assert!(!log_holds(&device, space, inner.as_bytes()).await);
    });
}

#[test]
fn a_space_shared_before_turning_off_reports_it_and_works_again_after_turning_on() {
    block_on(|| async {
        let device = sharer().await;
        device.add_project("two", 1).await;
        let mut relay = start_companion().await;
        name_relay_on(&device, &relay).await;
        let one = found(&device, "one").await;
        assert_named(&device, one, &relay).await;

        let mut off = relay.full_copy.clone().expect("full copy");
        off.companion = None;
        relay.stop().await;
        set_server(&device, Some(off)).await;
        device.add_task("one", "late", 0).await;
        device.pass().await;
        assert_eq!(
            view_of(&device, one).await.server,
            Some(relay_server(&relay)),
            "the space keeps the companion it names"
        );
        let delivery = space_status(&device, one)
            .relay
            .expect("the relay step ran");
        assert_eq!(delivery.problem, Some(RelayProblem::Unreachable));
        let two = found(&device, "two").await;
        assert_eq!(view_of(&device, two).await.server, None);
        assert_eq!(space_status(&device, two).relay_naming, None);

        relay.restart().await;
        set_server(&device, relay.full_copy.clone()).await;
        for _ in 0..SETTLE_ROUNDS {
            device.pass().await;
        }
        assert_named(&device, one, &relay).await;
        assert_named(&device, two, &relay).await;
    });
}

#[test]
fn removing_the_server_deletes_nothing_and_new_spaces_need_another() {
    block_on(|| async {
        let device = sharer().await;
        device.add_project("two", 1).await;
        let mut relay = start_companion().await;
        name_relay_on(&device, &relay).await;
        let one = found(&device, "one").await;
        device.add_task("one", "early", 0).await;
        device.pass().await;

        relay.stop().await;
        set_server(&device, None).await;
        device.add_task("one", "late", 1).await;
        device.pass().await;
        assert_eq!(
            view_of(&device, one).await.server,
            Some(relay_server(&relay)),
            "the space keeps the companion it names"
        );
        let delivery = space_status(&device, one)
            .relay
            .expect("the relay step ran");
        assert_eq!(delivery.problem, Some(RelayProblem::Unreachable));
        for task in ["early", "late"] {
            assert_eq!(device.count("project_tasks", task).await, 1);
        }
        let two = found(&device, "two").await;
        assert_eq!(view_of(&device, two).await.server, None);
        assert_eq!(space_status(&device, two).relay_naming, None);

        relay.restart().await;
        set_server(&device, relay.full_copy.clone()).await;
        for _ in 0..SETTLE_ROUNDS {
            device.pass().await;
        }
        assert_named(&device, one, &relay).await;
        assert_named(&device, two, &relay).await;
    });
}

#[test]
fn a_new_main_device_goes_on_sharing_through_the_companion() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        pair.coordinator.add_project("two", 1).await;
        let relay = start_companion().await;
        name_relay_on(&pair.coordinator, &relay).await;
        pair.settle().await;
        let one = pair.share("one").await.charter.space;
        assert_named(&pair.coordinator, one, &relay).await;

        hand_personal_anchor_to_member(&pair).await;
        let (personal, old_admin) = personal_admin(&pair.coordinator);
        let (_, new_admin) = personal_admin(&pair.member);
        relay
            .store
            .set_vault_claimant(&personal, &[old_admin.public_key(), new_admin.public_key()])
            .await
            .expect("tell the companion of both admins");
        let mut followed = false;
        for _ in 0..2 * SETTLE_ROUNDS {
            pair.coordinator.pass().await;
            pair.member.pass().await;
            if view_of(&pair.member, one).await.anchor_device_id == pair.member.id() {
                followed = true;
                break;
            }
        }
        assert!(followed, "the space follows the main device");
        pair.member.add_task("one", "later", 0).await;
        pair.member.pass().await;
        assert_named(&pair.member, one, &relay).await;
        let two = pair.share("two").await.charter.space;
        for _ in 0..2 * SETTLE_ROUNDS {
            pair.coordinator.pass().await;
            pair.member.pass().await;
        }
        assert_named(&pair.member, two, &relay).await;
    });
}

#[test]
fn a_share_waits_for_the_main_device_and_finishes_once_it_answers() {
    block_on(|| async {
        let pair = Pair::enrolled().await;
        pair.coordinator.add_project("one", 0).await;
        pair.settle().await;
        hand_personal_anchor_to_member(&pair).await;
        pair.settle().await;

        let mut asked = Vec::new();
        for _ in 0..2 {
            let answer = pair
                .coordinator
                .runtime
                .request_shared_space(project_root("one"))
                .expect("request shared space");
            for _ in 0..3 {
                pair.coordinator.pass().await;
            }
            asked.push(
                answer
                    .await
                    .expect("founding answered")
                    .expect("the bind waits"),
            );
        }
        let space = asked[0].charter.space;
        assert_eq!(asked[0].hash(), asked[1].hash(), "asking again resumes it");
        assert_eq!(kept_foundings(&pair.coordinator), vec![space]);
        assert!(!holds_space(&pair.coordinator, space).await);
        assert_eq!(pair.coordinator.count("projects", "one").await, 1);

        for _ in 0..SETTLE_ROUNDS {
            pair.member.pass().await;
            pair.coordinator.pass().await;
        }
        assert!(kept_foundings(&pair.coordinator).is_empty());
        for device in [&pair.coordinator, &pair.member] {
            assert!(holds_space(device, space).await);
            assert_eq!(device.count("projects", "one").await, 1);
        }
        assert_eq!(
            bound_child(&pair.member, SpaceId::personal(VAULT_ID), "one").await,
            Some(space)
        );
    });
}
