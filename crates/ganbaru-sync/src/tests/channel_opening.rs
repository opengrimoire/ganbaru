//! Opening a private Chat channel to its project and closing it again: only an admin of the
//! channel changes who belongs to it, and only in a channel bound with a member list of its own
//! under a shared space. While it is open the project's people inherit it without authority over
//! it, and closing it ends what they inherited and rotates its key. A device that left the
//! channel with its person enrolls again once the person holds access, with its old writers cut
//! where they were; any other removal is final.

use ganbaru_contacts::{PersonKeyPair, PersonPublicKey};
use ganbaru_sync_contracts::{
    Capabilities, ChildSpace, DeviceKey, DeviceKeyPair, EncryptionKeyPair, Entry,
    PersonDeviceRemove, ProposalRejection, RecoveryKey, RowKey, ScopeKind, ScopeRoot, SpaceId,
    SpaceMembership,
};

use super::block_on;
use super::exclusion::late_changes;
use super::people::{
    access, admit, bound_child, device_named, guest, mirror, person_device, person_row, propose,
    propose_in_child as sequence_in_child, remove_person,
};
use super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, anchor_device_key, committed, device_id, device_key,
    owner_id, person,
};
use super::seal_firewall::Shared;
use super::space_keys::TestKeys;
use crate::SpaceKeyHolder;

const OPEN: Entry = Entry::SpaceMembership(SpaceMembership::Inherit);
const CLOSE: Entry = Entry::SpaceMembership(SpaceMembership::Explicit);

/// Sequences `entry` in `space`, signed by `signer`. The anchor answers a proposal it already
/// sequenced with the earlier revision, so each one here is made at a time of its own.
async fn propose_in_child(
    anchor: &mut Replica,
    space: &mut Shared,
    signer: &DeviceKeyPair,
    entry: Entry,
) -> Result<u64, ProposalRejection> {
    anchor.now_ms += 1;
    sequence_in_child(anchor, space, signer, entry).await
}

/// A person with the index and label of their desktop.
struct Someone {
    holder: PersonKeyPair,
    index: usize,
    label: &'static str,
}

impl Someone {
    fn new(seed: u8, index: usize, label: &'static str) -> Self {
        Self {
            holder: guest(seed),
            index,
            label,
        }
    }

    fn key(&self) -> PersonPublicKey {
        self.holder.public_key()
    }

    /// Sequences `entry` in `space`, signed by this person's desktop.
    async fn proposes(
        &self,
        anchor: &mut Replica,
        space: &mut Shared,
        entry: Entry,
    ) -> Result<u64, ProposalRejection> {
        propose_in_child(anchor, space, &device_key(&self.holder, self.index), entry).await
    }

    /// Enrolls this person's desktop in `space`.
    async fn enrolls(
        &self,
        anchor: &mut Replica,
        space: &mut Shared,
    ) -> Result<u64, ProposalRejection> {
        let entry = person_device(&self.holder, self.label, self.index);
        self.proposes(anchor, space, entry).await
    }
}

fn member() -> Capabilities {
    Capabilities::COMMENT
}

fn admin() -> Capabilities {
    member().union(Capabilities::CHANNEL_ADMIN)
}

/// Admits `someone` to `space` with `capabilities`, signed by its owner.
async fn admits(
    anchor: &mut Replica,
    space: &mut Shared,
    someone: &Someone,
    capabilities: Capabilities,
) {
    let owner = anchor_device_key(&person());
    propose_in_child(
        anchor,
        space,
        &owner,
        admit(&someone.key(), capabilities, None),
    )
    .await
    .unwrap();
}

/// A shared project and a channel bound under it with `membership`, rooted at a row of `kind`.
/// Both are anchored on `anchor`, which holds no row of the channel yet, so the key of its root
/// commits to the owner.
async fn project_with(
    anchor: &mut Replica,
    salt: u8,
    membership: SpaceMembership,
    kind: ScopeKind,
) -> (Shared, Shared) {
    let mut project =
        bound_child(anchor, salt, SpaceMembership::Explicit, ScopeKind::Project).await;
    let root = ScopeRoot {
        kind,
        key: RowKey::new(committed("channel-private", &owner_id())).unwrap(),
    };
    let mut channel = Shared::found_under(
        anchor,
        project.ctx.space,
        root.clone(),
        salt.wrapping_add(8),
    )
    .await;
    project
        .sequence_as_admin(
            anchor,
            Entry::ChildSpace(ChildSpace {
                charter_digest: channel.charter,
                space: channel.ctx.space,
                root,
                membership,
            }),
        )
        .await;
    channel.anchor.keys = Some(TestKeys::new(anchor_device_key(&person())));
    (project, channel)
}

async fn private_channel(anchor: &mut Replica, salt: u8) -> (Shared, Shared) {
    project_with(
        anchor,
        salt,
        SpaceMembership::Explicit,
        ScopeKind::ChatChannel,
    )
    .await
}

/// Starts the key epochs of `space`.
async fn starts_epochs(anchor: &mut Replica, space: &mut Shared) {
    let owner = anchor_device_key(&person());
    let keys = TestKeys::new(anchor_device_key(&person()));
    space.anchor.keys = Some(keys.clone());
    let published = Entry::DeviceKey(DeviceKey {
        device_id: ANCHOR_DEVICE_ID.to_owned(),
        encryption_key: keys.encryption_key(),
        admin_key: None,
    });
    propose_in_child(anchor, space, &owner, published)
        .await
        .unwrap();
    let recovery = EncryptionKeyPair::generate().unwrap();
    space
        .sequence_as_admin(
            anchor,
            Entry::RecoveryKey(RecoveryKey {
                encryption_key: recovery.public_key(),
            }),
        )
        .await;
}

/// The recorded membership of `space` with the revision of the entry that set it.
async fn recorded(replica: &mut Replica, space: SpaceId) -> (Option<String>, Option<i64>) {
    sqlx::query_as("SELECT membership, membership_revision FROM sync_spaces WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

/// The key epoch `space` is at.
async fn epoch(replica: &mut Replica, space: &Shared) -> u32 {
    replica
        .engine
        .authorization(&mut replica.conn, &space.ctx)
        .await
        .unwrap()
        .unwrap()
        .key_epoch
}

fn bits(capabilities: Capabilities) -> Option<i64> {
    Some(i64::from(capabilities.bits()))
}

#[test]
fn a_channel_admin_opens_a_private_channel_and_the_project_never_takes_it_over() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 700).await;
        let owner = anchor_device_key(&person());
        let (mut project, mut channel) = private_channel(&mut anchor, 110).await;
        starts_epochs(&mut anchor, &mut channel).await;
        let space = channel.ctx.space;
        let carol = Someone::new(0xa1, 21, "carol.desktop");
        let dave = Someone::new(0xa2, 22, "dave.desktop");
        let erin = Someone::new(0xa3, 23, "erin.desktop");
        let frank = Someone::new(0xa4, 24, "frank.desktop");
        let everything = member()
            .union(Capabilities::EDIT_TASKS)
            .union(Capabilities::CHANNEL_ADMIN);
        for (someone, capabilities) in [
            (&carol, member()),
            (&dave, member()),
            (&erin, member()),
            (&frank, everything),
        ] {
            admits(&mut anchor, &mut project, someone, capabilities).await;
        }
        admits(&mut anchor, &mut channel, &carol, admin()).await;
        admits(&mut anchor, &mut channel, &dave, member()).await;
        for someone in [&carol, &dave] {
            someone.enrolls(&mut anchor, &mut channel).await.unwrap();
        }
        assert_eq!(
            recorded(&mut anchor, space).await.1,
            None,
            "the bind alone says who belongs"
        );

        // Neither a member nor someone the channel does not list opens it, a project's manager
        // included, and the entry names a change.
        assert_eq!(
            dave.proposes(&mut anchor, &mut channel, OPEN).await,
            Err(ProposalRejection::NotPermitted)
        );
        for outsider in [&erin, &frank] {
            assert!(
                outsider
                    .proposes(&mut anchor, &mut channel, OPEN)
                    .await
                    .is_err()
            );
        }
        assert_eq!(
            carol.proposes(&mut anchor, &mut channel, CLOSE).await,
            Err(ProposalRejection::Malformed)
        );
        assert_eq!(mirror(&mut anchor, &mut channel).await, Ok(Vec::new()));

        let opened = carol
            .proposes(&mut anchor, &mut channel, OPEN)
            .await
            .unwrap();
        assert_eq!(
            recorded(&mut anchor, space).await,
            (Some("inherit".to_owned()), Some(opened as i64))
        );
        assert_eq!(
            carol.proposes(&mut anchor, &mut channel, OPEN).await,
            Err(ProposalRejection::Malformed)
        );

        // The project's people join, and keep out of who belongs to the channel.
        assert_eq!(mirror(&mut anchor, &mut channel).await.unwrap().len(), 4);
        assert_eq!(
            person_row(&mut anchor, space, &erin.key()).await,
            (None, bits(member()), None)
        );
        assert_eq!(
            person_row(&mut anchor, space, &frank.key()).await,
            (
                None,
                bits(
                    member()
                        .union(Capabilities::EDIT_TASKS)
                        .union(Capabilities::MANAGE_CHANNELS)
                ),
                None
            )
        );
        assert_eq!(
            person_row(&mut anchor, space, &carol.key()).await,
            (bits(admin()), bits(member()), None)
        );
        for someone in [&erin, &frank] {
            someone.enrolls(&mut anchor, &mut channel).await.unwrap();
            for entry in [
                CLOSE,
                access(&someone.key(), admin()),
                access(&dave.key(), admin()),
                remove_person(&carol.key()),
                admit(&guest(0xaf).public_key(), member(), None),
            ] {
                assert!(
                    someone
                        .proposes(&mut anchor, &mut channel, entry.clone())
                        .await
                        .is_err(),
                    "{} proposes {entry:?}",
                    someone.label
                );
            }
        }
        let admins = anchor
            .engine
            .channel_admins(&mut anchor.conn, &channel.ctx)
            .await
            .unwrap()
            .unwrap();
        let mut expected = vec![person().public_key(), carol.key()];
        expected.sort();
        assert_eq!(admins.admins, expected);

        // Closing it keeps the people it lists itself, ends what the others inherited, and
        // rotates the key.
        let before = epoch(&mut anchor, &channel).await;
        let closed = propose_in_child(&mut anchor, &mut channel, &owner, CLOSE)
            .await
            .unwrap();
        assert_eq!(
            recorded(&mut anchor, space).await,
            (Some("explicit".to_owned()), Some(closed as i64))
        );
        while !mirror(&mut anchor, &mut channel).await.unwrap().is_empty() {}
        for (someone, listed) in [
            (&carol, true),
            (&dave, true),
            (&erin, false),
            (&frank, false),
        ] {
            let (direct, inherited, removed) = person_row(&mut anchor, space, &someone.key()).await;
            assert_eq!(
                (direct.is_some(), inherited, removed.is_none()),
                (listed, None, listed),
                "{}",
                someone.label
            );
        }
        assert!(epoch(&mut anchor, &channel).await > before);
        assert!(
            erin.enrolls(&mut anchor, &mut channel).await.is_err(),
            "nobody lists the person any more"
        );

        // Opened once more, everyone comes back, with the same devices.
        carol
            .proposes(&mut anchor, &mut channel, OPEN)
            .await
            .unwrap();
        mirror(&mut anchor, &mut channel).await.unwrap();
        erin.enrolls(&mut anchor, &mut channel).await.unwrap();
        assert_eq!(
            person_row(&mut anchor, space, &erin.key()).await,
            (None, bits(member()), None)
        );
    });
}

#[test]
fn only_a_private_channel_of_a_shared_project_opens() {
    block_on(async {
        let owner = anchor_device_key(&person());
        // A channel that already follows its project may hold guests, and a direct conversation
        // never belongs to a project's people.
        for (salt, membership, kind) in [
            (111, SpaceMembership::Inherit, ScopeKind::ChatChannel),
            (112, SpaceMembership::Explicit, ScopeKind::ChatConversation),
            (113, SpaceMembership::Explicit, ScopeKind::NotesPage),
        ] {
            let mut anchor = Replica::anchor(0, 701).await;
            let (_, mut space) = project_with(&mut anchor, salt, membership, kind).await;
            for entry in [OPEN, CLOSE] {
                assert!(
                    propose_in_child(&mut anchor, &mut space, &owner, entry.clone())
                        .await
                        .is_err(),
                    "{kind:?} takes {entry:?}"
                );
            }
        }
        // Nor does a channel shared from an unshared project, whose parent is the owner alone,
        // nor the personal space itself.
        let mut anchor = Replica::anchor(0, 702).await;
        let mut lone = bound_child(
            &mut anchor,
            114,
            SpaceMembership::Explicit,
            ScopeKind::ChatChannel,
        )
        .await;
        assert_eq!(
            propose_in_child(&mut anchor, &mut lone, &owner, OPEN).await,
            Err(ProposalRejection::NotPermitted)
        );
        assert_eq!(
            propose(&mut anchor, &owner, OPEN).await,
            Err(ProposalRejection::NotPermitted)
        );
    });
}

/// An admin whom the project let go opens nothing, though the channel still lists them until its
/// anchor ends their grant.
#[test]
fn an_admin_who_left_the_project_never_opens_the_channel() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 703).await;
        let owner = anchor_device_key(&person());
        let (mut project, mut channel) = private_channel(&mut anchor, 115).await;
        let carol = Someone::new(0xa5, 25, "carol.desktop");
        admits(&mut anchor, &mut project, &carol, member()).await;
        admits(&mut anchor, &mut channel, &carol, admin()).await;
        carol.enrolls(&mut anchor, &mut channel).await.unwrap();
        propose_in_child(
            &mut anchor,
            &mut project,
            &owner,
            remove_person(&carol.key()),
        )
        .await
        .unwrap();
        assert_eq!(
            carol.proposes(&mut anchor, &mut channel, OPEN).await,
            Err(ProposalRejection::NotParentMember)
        );
    });
}

/// A chain without the entry gives the channel back the membership of its bind.
#[test]
fn a_selection_without_the_entry_restores_the_membership_of_the_bind() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 704).await;
        let (_, mut channel) = private_channel(&mut anchor, 116).await;
        let space = channel.ctx.space;
        sqlx::query(
            "UPDATE sync_spaces SET membership = 'inherit', membership_revision = 9
             WHERE space_id = ?",
        )
        .bind(space.as_bytes().as_slice())
        .execute(&mut anchor.conn)
        .await
        .unwrap();
        let dave = Someone::new(0xa6, 26, "dave.desktop");
        admits(&mut anchor, &mut channel, &dave, member()).await;
        assert_eq!(
            recorded(&mut anchor, space).await,
            (Some("explicit".to_owned()), None)
        );
    });
}

#[test]
fn only_a_device_that_left_with_its_person_comes_back() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 705).await;
        let owner = anchor_device_key(&person());
        let (mut project, mut channel) = private_channel(&mut anchor, 117).await;
        let dave = Someone::new(0xa7, 27, "dave.desktop");
        let erin = Someone::new(0xa8, 28, "erin.desktop");
        for someone in [&dave, &erin] {
            admits(&mut anchor, &mut project, someone, member()).await;
            admits(&mut anchor, &mut channel, someone, member()).await;
            someone.enrolls(&mut anchor, &mut channel).await.unwrap();
        }
        for someone in [&dave, &erin] {
            propose_in_child(
                &mut anchor,
                &mut channel,
                &owner,
                remove_person(&someone.key()),
            )
            .await
            .unwrap();
        }
        assert_eq!(
            dave.enrolls(&mut anchor, &mut channel).await,
            Err(ProposalRejection::UnknownPerson)
        );
        for someone in [&dave, &erin] {
            admits(&mut anchor, &mut channel, someone, member()).await;
        }

        // Another person, or the person with another device key, never takes the identity over.
        let thief = Someone {
            holder: guest(0xa8),
            index: erin.index,
            label: dave.label,
        };
        let rekeyed = Someone {
            holder: guest(0xa7),
            index: 29,
            label: dave.label,
        };
        for claimant in [&thief, &rekeyed] {
            assert_eq!(
                claimant.enrolls(&mut anchor, &mut channel).await,
                Err(ProposalRejection::AlreadyEnrolled)
            );
        }
        dave.enrolls(&mut anchor, &mut channel).await.unwrap();
        assert_eq!(
            dave.enrolls(&mut anchor, &mut channel).await,
            Err(ProposalRejection::AlreadyEnrolled)
        );

        // A device its person or an admin took out alone stays out, also once the person leaves
        // and returns.
        let device = device_named(dave.label);
        dave.proposes(
            &mut anchor,
            &mut channel,
            Entry::PersonDeviceRemove(PersonDeviceRemove {
                person_key: dave.key(),
                device_id: device.clone(),
            }),
        )
        .await
        .unwrap();
        for _ in 0..2 {
            assert_eq!(
                dave.enrolls(&mut anchor, &mut channel).await,
                Err(ProposalRejection::AlreadyEnrolled)
            );
            propose_in_child(
                &mut anchor,
                &mut channel,
                &owner,
                remove_person(&dave.key()),
            )
            .await
            .unwrap();
            admits(&mut anchor, &mut channel, &dave, member()).await;
        }

        // A project lets the device back in the same way. Until it is back there, it enters
        // none of the project's channels.
        erin.enrolls(&mut anchor, &mut project).await.unwrap();
        propose_in_child(
            &mut anchor,
            &mut project,
            &owner,
            remove_person(&erin.key()),
        )
        .await
        .unwrap();
        assert_eq!(
            erin.enrolls(&mut anchor, &mut project).await,
            Err(ProposalRejection::UnknownPerson)
        );
        admits(&mut anchor, &mut project, &erin, member()).await;
        assert_eq!(
            erin.enrolls(&mut anchor, &mut channel).await,
            Err(ProposalRejection::DeviceRemoved)
        );
        erin.enrolls(&mut anchor, &mut project).await.unwrap();
        assert_eq!(
            erin.enrolls(&mut anchor, &mut project).await,
            Err(ProposalRejection::AlreadyEnrolled)
        );
        erin.enrolls(&mut anchor, &mut channel).await.unwrap();
    });
}

async fn channel_name(replica: &mut Replica) -> String {
    sqlx::query_scalar("SELECT name FROM chat_channels WHERE id = 'channel-child'")
        .fetch_one(&mut replica.conn)
        .await
        .unwrap()
}

/// Stores what `from` holds of `space` on `to` and applies it there.
async fn pull_space(to: &mut Replica, from: &mut Replica, space: SpaceId) {
    let (home, from_home) = (to.ctx.space, from.ctx.space);
    to.enter(space);
    from.enter(space);
    to.pull(from).await;
    to.enter(home);
    from.enter(from_home);
}

/// What a returning device sealed while its person was out applies nowhere, before and after it
/// comes back, and its fresh writer applies everywhere.
#[test]
fn a_returning_device_keeps_its_old_writer_cut_and_continues_with_a_fresh_one() {
    block_on(async {
        const SALT: u64 = 706;
        let mut anchor = Replica::anchor(0, SALT).await;
        let owner = anchor_device_key(&person());
        let mut channel = bound_child(
            &mut anchor,
            118,
            SpaceMembership::Explicit,
            ScopeKind::ChatChannel,
        )
        .await;
        let space = channel.ctx.space;
        anchor.apply_all().await.unwrap();
        let carol = Someone::new(0xa9, 1, "carol.desktop");
        let device = device_named(carol.label);
        propose(&mut anchor, &owner, admit(&carol.key(), admin(), None))
            .await
            .unwrap();
        propose(
            &mut anchor,
            &device_key(&carol.holder, carol.index),
            person_device(&carol.holder, carol.label, carol.index),
        )
        .await
        .unwrap();
        admits(&mut anchor, &mut channel, &carol, admin()).await;
        carol.enrolls(&mut anchor, &mut channel).await.unwrap();
        anchor.hold(
            channel.ctx.clone(),
            Identity::new([0xb1; 32], &owner, ANCHOR_DEVICE_ID, None),
        );
        let home = anchor.ctx.space;
        anchor.enter(space);
        anchor.seal().await.unwrap();
        anchor.enter(home);

        let mut editor = Replica::new(carol.index, SALT).await;
        editor.act_as(&carol.holder, [0xa9; 32], &device);
        editor.pull(&mut anchor).await;
        channel
            .install_on(
                &mut editor,
                Identity::new(
                    [0xb2; 32],
                    &device_key(&carol.holder, carol.index),
                    &device,
                    None,
                ),
            )
            .await;
        let mut follower = Replica::new(2, SALT).await;
        follower.pull(&mut anchor).await;
        channel
            .install_on(
                &mut follower,
                Identity::new([0xb3; 32], &device_key(&person(), 2), &device_id(2), None),
            )
            .await;
        pull_space(&mut editor, &mut anchor, space).await;
        editor.enter(space);
        let old = editor.writer();
        let rename = |name: &str| {
            format!("UPDATE chat_channels SET name = '{name}' WHERE id = 'channel-child'")
        };
        editor.exec(&rename("edited")).await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        pull_space(&mut anchor, &mut editor, space).await;
        assert_eq!(channel_name(&mut anchor).await, "edited");

        // The person is let go, and the device seals on without learning of it.
        let removed = propose_in_child(
            &mut anchor,
            &mut channel,
            &owner,
            remove_person(&carol.key()),
        )
        .await
        .unwrap();
        editor.exec(&rename("while-out")).await;
        assert_eq!(editor.seal().await.unwrap().changes, 1);
        pull_space(&mut anchor, &mut editor, space).await;
        admits(&mut anchor, &mut channel, &carol, admin()).await;
        carol.enrolls(&mut anchor, &mut channel).await.unwrap();
        pull_space(&mut anchor, &mut editor, space).await;
        pull_space(&mut follower, &mut anchor, space).await;
        pull_space(&mut follower, &mut editor, space).await;
        let mut listed = None;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(channel_name(replica).await, "edited");
            replica.enter(space);
            let late = late_changes(replica).await;
            assert_eq!(late.len(), 1, "replica {}", replica.index);
            assert_eq!(late[0].removal_revision, removed);
            assert_eq!(listed.get_or_insert_with(|| late.clone()), &late);
            replica.enter(home);
        }

        // The device learns of its return and goes on with a fresh writer.
        pull_space(&mut editor, &mut anchor, space).await;
        editor.enter(space);
        editor.exec(&rename("back")).await;
        assert_eq!(editor.seal_rotating().await.unwrap().changes, 1);
        assert_ne!(editor.writer(), old);
        pull_space(&mut anchor, &mut editor, space).await;
        pull_space(&mut follower, &mut anchor, space).await;
        for replica in [&mut anchor, &mut follower] {
            assert_eq!(channel_name(replica).await, "back");
            replica.check_invariants().await;
        }
    });
}

/// A purge forgets a child, and its parent's log records it again.
#[test]
fn a_purged_channel_is_recorded_again_from_the_log_of_its_project() {
    block_on(async {
        let mut anchor = Replica::anchor(0, 707).await;
        let (project, channel) = private_channel(&mut anchor, 119).await;
        let space = channel.ctx.space;
        let listed = "SELECT count(*) FROM sync_spaces WHERE membership = 'explicit'
             AND kind = 'shared' AND parent_space_id IS NOT NULL";
        sqlx::query("DELETE FROM sync_spaces WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .execute(&mut anchor.conn)
            .await
            .unwrap();
        let before = anchor.count(listed).await;
        let unbound = anchor.ctx.space;
        for (child, more) in [(unbound, 0), (space, 1), (space, 1)] {
            anchor
                .engine
                .record_bound_child(&mut anchor.conn, project.ctx.space, child)
                .await
                .unwrap();
            assert_eq!(anchor.count(listed).await, before + more);
        }
        assert_eq!(
            recorded(&mut anchor, space).await,
            (Some("explicit".to_owned()), None)
        );
    });
}
