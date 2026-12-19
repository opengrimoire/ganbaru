//! Operations sealed under an older manifest version that lacks a group a later version adds.

use std::sync::LazyLock;

use ganbaru_sync_contracts::{Change, ChangeAction, Field, GroupValue, RowKey, Value};

use super::conformance::{
    addition_problems, assert_additions_match_sql_defaults, retirement_problems, snapshot_problems,
};
use super::engine::{replicas, seed_note};
use super::fixture::{TEST_DOMAINS, test_engine_of, test_scopes};
use super::holds::sealed_create;
use super::replica::{Replica, forge_changes};
use super::{block_on, migrated_pool};
use crate::manifest::vault::VAULT_MANIFEST_VERSION;
use crate::manifest::vault::quick_notes::{self, NOTES_TABLE, TAGS_TABLE, note_group, tag_group};
use crate::manifest::{DefaultField, DomainManifest, GroupAddition, Manifest, TableSpec};
use crate::{COMPACTION_BATCH_OPS, StoreOutcome, SyncError};

/// The version before the one that adds recordings to Quick notes.
const OLD_VERSION: u16 = VAULT_MANIFEST_VERSION;

/// Recordings, added to Quick notes one version after [`OLD_VERSION`]. The group only owns a
/// table, so it declares no column defaults.
const RECORDINGS_ADDITION: &[GroupAddition] = &[GroupAddition {
    table: NOTES_TABLE,
    group: note_group::RECORDINGS,
    since: OLD_VERSION + 1,
    defaults: &[],
}];

/// Tag colors, added to Quick note tags one version after [`OLD_VERSION`], defaulting to the
/// column's SQL default.
const TAG_COLOR_ADDITION: &[GroupAddition] = &[GroupAddition {
    table: TAGS_TABLE,
    group: tag_group::COLOR,
    since: OLD_VERSION + 1,
    defaults: &[DefaultField::Integer(30)],
}];

/// The test manifest at [`OLD_VERSION`], whose Quick note tags carry no color.
static OLD_MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    let tables: Vec<TableSpec> = quick_notes::DOMAIN
        .tables
        .iter()
        .map(|table| {
            if table.id != TAGS_TABLE {
                return *table;
            }
            let groups: Vec<_> = table
                .groups
                .iter()
                .filter(|group| group.id != tag_group::COLOR)
                .copied()
                .collect();
            TableSpec {
                groups: Box::leak(groups.into_boxed_slice()),
                ..*table
            }
        })
        .collect();
    let notes: &'static DomainManifest = Box::leak(Box::new(DomainManifest {
        tables: Box::leak(tables.into_boxed_slice()),
        ..quick_notes::DOMAIN
    }));
    let domains: Vec<&'static DomainManifest> = TEST_DOMAINS
        .iter()
        .map(|domain| {
            if domain.name == quick_notes::DOMAIN.name {
                notes
            } else {
                *domain
            }
        })
        .collect();
    Manifest::from_domains(OLD_VERSION, Box::leak(domains.into_boxed_slice()))
        .with_scopes(&test_scopes())
        .with_history(OLD_VERSION, &[])
});

/// The test manifest one version later, which adds tag colors.
static NEW_MANIFEST: LazyLock<Manifest> = LazyLock::new(|| later_manifest(TAG_COLOR_ADDITION));

/// The test manifest one version later, which adds recordings to Quick notes.
static RECORDINGS_MANIFEST: LazyLock<Manifest> =
    LazyLock::new(|| later_manifest(RECORDINGS_ADDITION));

/// The test manifest one version after [`OLD_VERSION`] with `additions` as its history.
fn later_manifest(additions: &'static [GroupAddition]) -> Manifest {
    Manifest::from_domains(OLD_VERSION + 1, TEST_DOMAINS)
        .with_scopes(&test_scopes())
        .with_history(OLD_VERSION, additions)
}

/// A Quick note change writing only its title.
fn title_change(action: ChangeAction) -> Change {
    Change {
        table: NOTES_TABLE,
        row: RowKey::new("note-1").unwrap(),
        action,
        groups: vec![GroupValue::new(
            NOTES_TABLE,
            note_group::TITLE,
            Value::new(vec![Field::Text("Title".to_string())]).unwrap(),
        )],
        replaced_by: None,
        cause: None,
    }
}

#[test]
fn an_older_create_gains_the_default_of_every_later_group() {
    let engine = test_engine_of(&RECORDINGS_MANIFEST);
    let mut changes = vec![title_change(ChangeAction::Create)];
    engine.upgrade(OLD_VERSION, &mut changes).unwrap();
    let groups: Vec<_> = changes[0].groups.iter().map(|value| value.group).collect();
    assert_eq!(groups, vec![note_group::TITLE, note_group::RECORDINGS]);
    let filled = &changes[0].groups[1];
    assert_eq!(
        Some(&filled.value),
        engine.defaults.get(&(NOTES_TABLE, note_group::RECORDINGS))
    );
    assert_eq!(
        filled.hash,
        filled.value.hash(NOTES_TABLE, note_group::RECORDINGS),
        "the filled value carries its own hash"
    );
}

#[test]
fn a_current_create_and_an_older_write_stay_as_written() {
    let engine = test_engine_of(&RECORDINGS_MANIFEST);
    let mut current = vec![title_change(ChangeAction::Create)];
    engine.upgrade(OLD_VERSION + 1, &mut current).unwrap();
    assert_eq!(current, vec![title_change(ChangeAction::Create)]);
    let mut write = vec![title_change(ChangeAction::Write)];
    engine.upgrade(OLD_VERSION, &mut write).unwrap();
    assert_eq!(write, vec![title_change(ChangeAction::Write)]);
}

#[test]
fn an_older_change_naming_a_later_group_is_refused() {
    let engine = test_engine_of(&RECORDINGS_MANIFEST);
    let mut create = title_change(ChangeAction::Create);
    let recordings = engine.defaults[&(NOTES_TABLE, note_group::RECORDINGS)].clone();
    create.groups.push(GroupValue::new(
        NOTES_TABLE,
        note_group::RECORDINGS,
        recordings,
    ));
    assert_eq!(
        engine.upgrade(OLD_VERSION, &mut vec![create]),
        Err("group newer than the operation")
    );
}

#[test]
fn the_history_must_name_mutable_groups_after_the_minimum_with_every_default() {
    let invalid = |minimum: u16, additions: &'static [GroupAddition]| {
        let manifest: &'static Manifest = Box::leak(Box::new(
            Manifest::from_domains(OLD_VERSION + 1, TEST_DOMAINS)
                .with_scopes(&test_scopes())
                .with_history(minimum, additions),
        ));
        match crate::Engine::with(
            manifest,
            super::fixture::test_adapters(),
            crate::domains::vault_hooks(),
        ) {
            Err(SyncError::InvalidManifest(detail)) => detail,
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("the history was accepted"),
        }
    };
    let at = |group, since, defaults| -> &'static [GroupAddition] {
        Box::leak(Box::new([GroupAddition {
            table: NOTES_TABLE,
            group,
            since,
            defaults,
        }]))
    };
    assert!(invalid(OLD_VERSION + 2, &[]).contains("minimum"));
    assert!(
        invalid(OLD_VERSION, at(note_group::RECORDINGS, OLD_VERSION, &[]))
            .contains(&format!("version {OLD_VERSION} is out of range"))
    );
    assert!(
        invalid(
            OLD_VERSION,
            at(note_group::CREATED, OLD_VERSION + 1, &[DefaultField::Null])
        )
        .contains("cannot be added")
    );
    assert!(
        invalid(OLD_VERSION, at(note_group::TITLE, OLD_VERSION + 1, &[]))
            .contains("one default per column")
    );
}

#[test]
fn a_create_from_an_older_build_converges_with_a_newer_one() {
    block_on(async {
        let mut replicas = replicas(2).await;
        let (old, new) = replicas.split_at_mut(1);
        let (old, new) = (&mut old[0], &mut new[0]);
        old.engine = test_engine_of(&OLD_MANIFEST);
        new.engine = test_engine_of(&NEW_MANIFEST);

        seed_note(old).await;
        old.seal().await.unwrap();
        new.pull(old).await;
        let status = new.engine.status(&mut new.conn, &new.ctx).await.unwrap();
        assert_eq!(status.held.total(), 0, "the older create is accepted");
        assert_eq!(
            new.count("SELECT count(*) FROM quick_notes WHERE id = 'note-1'")
                .await,
            1
        );
        assert_eq!(
            new.count("SELECT color FROM quick_note_tags WHERE id = 'tag-1'")
                .await,
            30,
            "the older create holds the default color"
        );

        // Concurrent edits on both builds; the older build holds the newer operations until it
        // updates.
        old.exec("UPDATE quick_notes SET title = 'Old' WHERE id = 'note-1'")
            .await;
        old.seal().await.unwrap();
        new.exec("UPDATE quick_notes SET title = 'New' WHERE id = 'note-1'")
            .await;
        new.exec("UPDATE quick_note_tags SET color = 7 WHERE id = 'tag-1'")
            .await;
        new.seal().await.unwrap();
        old.pull(new).await;
        let status = old.engine.status(&mut old.conn, &old.ctx).await.unwrap();
        assert!(status.held.newer_manifest > 0, "the newer operations wait");

        old.engine = test_engine_of(&NEW_MANIFEST);
        assert!(
            old.engine
                .reevaluate_held(&mut old.conn, &old.ctx)
                .await
                .unwrap()
                > 0
        );
        old.apply_all().await.unwrap();
        new.pull(old).await;
        for replica in [&mut *old, &mut *new] {
            let status = replica
                .engine
                .status(&mut replica.conn, &replica.ctx)
                .await
                .unwrap();
            assert_eq!(status.held.total(), 0);
        }
        assert_eq!(
            old.count("SELECT color FROM quick_note_tags WHERE id = 'tag-1'")
                .await,
            7
        );
        assert_eq!(old.domain_dump().await, new.domain_dump().await);
        old.check_invariants().await;
        new.check_invariants().await;
    });
}

/// Compacts every applied operation of `replica`, then checks that every held operation has
/// been released.
async fn compact_settled(replica: &mut Replica) {
    let limit = replica.applied_vector().await;
    replica.compact(&limit, COMPACTION_BATCH_OPS).await.unwrap();
    let status = replica
        .engine
        .status(&mut replica.conn, &replica.ctx)
        .await
        .unwrap();
    assert_eq!(status.held.total(), 0, "replica {}", replica.index);
    replica.check_invariants().await;
}

#[test]
fn an_older_create_without_an_owned_group_materializes_it_empty() {
    block_on(async {
        let mut replicas = replicas(3).await;
        let (sealer, rest) = replicas.split_at_mut(1);
        let (forger, receiver) = rest.split_at_mut(1);
        let (sealer, forger, receiver) = (&mut sealer[0], &mut forger[0], &mut receiver[0]);
        seed_note(sealer).await;
        sealer.seal().await.unwrap();
        let tag = sealed_create(sealer, TAGS_TABLE, "tag-1").await;
        let mut note = sealed_create(sealer, NOTES_TABLE, "note-1").await;
        note.groups
            .retain(|value| value.group != note_group::RECORDINGS);
        // The forger's chain stands at its genesis, sealed under the older version.
        forger.seal().await.unwrap();
        let older = forge_changes(forger, vec![tag, note]).await;

        receiver.engine = test_engine_of(&RECORDINGS_MANIFEST);
        receiver.pull(forger).await;
        assert_eq!(
            receiver.receive(&[older]).await,
            vec![StoreOutcome::Stored { held: None }]
        );
        receiver.apply_all().await.unwrap();
        assert_eq!(
            receiver
                .count("SELECT count(*) FROM quick_notes WHERE id = 'note-1'")
                .await,
            1
        );
        assert_eq!(
            receiver
                .count("SELECT count(*) FROM quick_note_recordings")
                .await,
            0
        );
        compact_settled(receiver).await;
    });
}

#[test]
fn an_upgraded_origin_converges_without_and_with_later_writes_to_the_added_group() {
    block_on(async {
        let mut replicas = replicas(2).await;
        let (old, new) = replicas.split_at_mut(1);
        let (old, new) = (&mut old[0], &mut new[0]);
        old.engine = test_engine_of(&OLD_MANIFEST);
        new.engine = test_engine_of(&NEW_MANIFEST);
        seed_note(old).await;
        old.seal().await.unwrap();
        new.pull(old).await;

        // The origin updates while nobody has written the color: it holds no version of it, and
        // the other replica holds the default the create was read with.
        old.engine = test_engine_of(&NEW_MANIFEST);
        old.check_invariants().await;
        new.check_invariants().await;
        compact_settled(old).await;
        compact_settled(new).await;
        assert_eq!(old.domain_dump().await, new.domain_dump().await);

        // Both write the color concurrently.
        old.exec("UPDATE quick_note_tags SET color = 3 WHERE id = 'tag-1'")
            .await;
        old.seal().await.unwrap();
        new.exec("UPDATE quick_note_tags SET color = 9 WHERE id = 'tag-1'")
            .await;
        new.seal().await.unwrap();
        old.pull(new).await;
        new.pull(old).await;
        assert_eq!(old.domain_dump().await, new.domain_dump().await);
        compact_settled(old).await;
        compact_settled(new).await;
        assert_eq!(old.domain_dump().await, new.domain_dump().await);
    });
}

#[test]
fn the_tag_color_default_matches_its_sql_default() {
    block_on(async {
        assert_additions_match_sql_defaults(&migrated_pool().await, &NEW_MANIFEST).await;
    });
}

#[test]
fn the_recorded_snapshots_must_declare_each_addition() {
    let old = OLD_MANIFEST.summary();
    let new = NEW_MANIFEST.summary();
    let recorded = [(OLD_VERSION, old.as_str()), (OLD_VERSION + 1, new.as_str())];
    for problems in [
        snapshot_problems(&NEW_MANIFEST, &recorded),
        addition_problems(&NEW_MANIFEST, &recorded),
        retirement_problems(&NEW_MANIFEST, &recorded),
    ] {
        assert!(problems.is_empty(), "{problems:#?}");
    }

    let undeclared = NEW_MANIFEST.with_history(OLD_VERSION, &[]);
    let current = undeclared.summary();
    let recorded = [
        (OLD_VERSION, old.as_str()),
        (OLD_VERSION + 1, current.as_str()),
    ];
    let problems = addition_problems(&undeclared, &recorded);
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("declare it as an addition")),
        "{problems:#?}"
    );
    assert!(
        !snapshot_problems(&NEW_MANIFEST, &[(OLD_VERSION + 1, new.as_str())]).is_empty(),
        "every version from the minimum is recorded"
    );
    assert!(
        !snapshot_problems(
            &NEW_MANIFEST,
            &[(OLD_VERSION, old.as_str()), (OLD_VERSION + 1, old.as_str())]
        )
        .is_empty(),
        "a changed manifest bumps its version"
    );
}
