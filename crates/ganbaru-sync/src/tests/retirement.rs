//! Operations sealed under an older manifest version that carry a table or group a later version
//! retires.

use std::sync::LazyLock;

use ganbaru_sync_contracts::{
    Change, ChangeAction, Content, Envelope, Field, GroupValue, RowKey, TableId, Value,
};

use super::block_on;
use super::engine::{assert_converged, replicas, seed_note};
use super::fixture::{TEST_DOMAINS, TEST_MANIFEST, test_engine_of, test_scopes};
use super::holds::sealed_create;
use super::replica::{Replica, converge, forge_changes};
use crate::domains::{vault_adapters, vault_hooks};
use crate::manifest::scopes::TableScope;
use crate::manifest::vault::music::{INTENDED_USES_RETIREMENT, PLAYLISTS_TABLE};
use crate::manifest::vault::quick_notes::{self, ITEMS_TABLE, TAGS_TABLE, tag_group};
use crate::manifest::vault::{
    VAULT_MANIFEST, VAULT_MANIFEST_VERSION, VAULT_MINIMUM_MANIFEST_VERSION,
};
use crate::manifest::{
    DomainManifest, GroupSpec, Manifest, Retired, RetiredField, RetiredGroup, Retirement,
    TableSpec, group_id,
};
use crate::{COMPACTION_BATCH_OPS, Engine, HoldReason, StoreOutcome, SyncError};

/// The version before the one that retires.
const OLD_VERSION: u16 = VAULT_MANIFEST_VERSION;

/// The version that retires Quick note checklist items or tag colors.
const RETIRING_VERSION: u16 = OLD_VERSION + 1;

/// The retired shape of `group`, which carries only columns.
fn retired_shape(group: &GroupSpec) -> RetiredGroup {
    let fields: Vec<RetiredField> = group
        .columns()
        .iter()
        .map(|column| RetiredField::Column(column.ty))
        .collect();
    RetiredGroup {
        id: group.id,
        fields: Box::leak(fields.into_boxed_slice()),
    }
}

/// The test domains with Quick notes holding `tables`.
fn domains_with(tables: Vec<TableSpec>) -> &'static [&'static DomainManifest] {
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
    Box::leak(domains.into_boxed_slice())
}

/// The test scope rules without the scope of `table`.
fn scopes_without(table: TableId) -> Vec<&'static [TableScope]> {
    test_scopes()
        .into_iter()
        .map(|scopes| -> &'static [TableScope] {
            let kept: Vec<TableScope> = scopes
                .iter()
                .filter(|scope| scope.table != table)
                .copied()
                .collect();
            Box::leak(kept.into_boxed_slice())
        })
        .collect()
}

/// The test manifest at [`RETIRING_VERSION`] over `domains` with `retirements`.
fn retiring(
    domains: &'static [&'static DomainManifest],
    scopes: &[&'static [TableScope]],
    retirements: Vec<Retirement>,
) -> Manifest {
    Manifest::from_domains(RETIRING_VERSION, domains)
        .with_scopes(scopes)
        .with_history(OLD_VERSION, &[])
        .with_retirements(Box::leak(retirements.into_boxed_slice()))
}

/// The test manifest that retires Quick note checklist items, a leaf table.
static RETIRED_ITEMS: LazyLock<Manifest> = LazyLock::new(|| {
    let tables = quick_notes::DOMAIN
        .tables
        .iter()
        .filter(|table| table.id != ITEMS_TABLE)
        .copied()
        .collect();
    let groups: Vec<RetiredGroup> = quick_notes::ITEMS
        .groups
        .iter()
        .map(retired_shape)
        .collect();
    retiring(
        domains_with(tables),
        &scopes_without(ITEMS_TABLE),
        vec![Retirement {
            table: ITEMS_TABLE,
            retired: Retired::Table {
                key_rule: quick_notes::ITEMS.key_rule,
                groups: Box::leak(groups.into_boxed_slice()),
            },
            since: RETIRING_VERSION,
        }],
    )
});

/// The test manifest that retires the color group of Quick note tags, a table that stays.
static RETIRED_COLOR: LazyLock<Manifest> = LazyLock::new(|| {
    let color = quick_notes::TAGS
        .group(tag_group::COLOR)
        .expect("tags carry a color");
    let tables = quick_notes::DOMAIN
        .tables
        .iter()
        .map(|table| {
            if table.id != TAGS_TABLE {
                return *table;
            }
            let groups: Vec<GroupSpec> = table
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
    retiring(
        domains_with(tables),
        &test_scopes(),
        vec![Retirement {
            table: TAGS_TABLE,
            retired: Retired::Group(retired_shape(color)),
            since: RETIRING_VERSION,
        }],
    )
});

/// Receives `ops` and applies them, then checks that none is held.
async fn receive_all(replica: &mut Replica, ops: &[Vec<u8>]) {
    let outcomes = replica.receive(ops).await;
    assert!(
        outcomes
            .iter()
            .all(|outcome| *outcome == StoreOutcome::Stored { held: None }),
        "{outcomes:?}"
    );
    replica.apply_all().await.unwrap();
    let status = replica
        .engine
        .status(&mut replica.conn, &replica.ctx)
        .await
        .unwrap();
    assert_eq!(status.held.total(), 0, "replica {}", replica.index);
}

/// Compacts every applied operation of `replica`, then checks that nothing is held.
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

/// The operation `forger` seals with `changes` after a genesis stamped by `manifest`, with
/// `receiver` holding that genesis. Returns how `receiver` stores it.
async fn forged_outcome(
    forger: &mut Replica,
    receiver: &mut Replica,
    manifest: &'static Manifest,
    changes: Vec<Change>,
) -> Vec<StoreOutcome> {
    forger.engine = test_engine_of(manifest);
    forger.seal().await.unwrap();
    let forged = forge_changes(forger, changes).await;
    receiver.pull(forger).await;
    receiver.receive(&[forged]).await
}

#[test]
fn an_older_operation_applies_without_the_changes_of_a_retired_table() {
    block_on(async {
        let mut replicas = replicas(3).await;
        let [sender, first, second] = replicas.as_mut_slice() else {
            unreachable!("three replicas");
        };
        seed_note(sender).await;
        sender
            .exec(
                "INSERT INTO quick_note_checklist_items (id, note_id, text, order_key)
                     VALUES ('item-1', 'note-1', 'Milk', 'a0');",
            )
            .await;
        sender.seal().await.unwrap();
        sender
            .exec(
                "UPDATE quick_note_checklist_items SET checked = 1 WHERE id = 'item-1';
                 UPDATE quick_notes SET title = 'Two' WHERE id = 'note-1';",
            )
            .await;
        sender.seal().await.unwrap();
        sender
            .exec(
                "DELETE FROM quick_note_checklist_items WHERE id = 'item-1';
                 UPDATE quick_note_tags SET name = 'Home' WHERE id = 'tag-1';",
            )
            .await;
        sender.seal().await.unwrap();
        let ops = sender.own_ops().await;

        // Both receivers read the same operations, one by one and all at once.
        first.engine = test_engine_of(&RETIRED_ITEMS);
        second.engine = test_engine_of(&RETIRED_ITEMS);
        for op in &ops {
            receive_all(first, std::slice::from_ref(op)).await;
        }
        receive_all(second, &ops).await;
        for replica in [&mut *first, &mut *second] {
            for (sql, expected) in [
                (
                    "SELECT count(*) FROM quick_notes WHERE id = 'note-1' AND title = 'Two'",
                    1,
                ),
                (
                    "SELECT count(*) FROM quick_note_tags WHERE id = 'tag-1' AND name = 'Home'",
                    1,
                ),
                ("SELECT count(*) FROM quick_note_checklist_items", 0),
                ("SELECT count(*) FROM sync_rows WHERE table_id = 3", 0),
                ("SELECT count(*) FROM sync_tombstones WHERE table_id = 3", 0),
                (
                    "SELECT count(*) FROM sync_register_versions WHERE table_id = 3",
                    0,
                ),
            ] {
                assert_eq!(replica.count(sql).await, expected, "{sql}");
            }
            replica.check_invariants().await;
        }
        assert_eq!(first.domain_dump().await, second.domain_dump().await);
        compact_settled(first).await;
        compact_settled(second).await;
        assert_eq!(first.domain_dump().await, second.domain_dump().await);
    });
}

/// The sync bookkeeping tables a migration clears of a table it drops, since the engine treats
/// rows of a table it does not know as corrupt. `sync_rows` goes last.
const TABLE_BOOKKEEPING: [&str; 20] = [
    "sync_baseline_verdicts",
    "sync_capture",
    "sync_contested_classes",
    "sync_denied_edits",
    "sync_displaced_versions",
    "sync_key_collisions",
    "sync_late_changes",
    "sync_merge_base_frontier",
    "sync_merge_bases",
    "sync_refused_rows",
    "sync_register_versions",
    "sync_restated_groups",
    "sync_row_creations",
    "sync_stale_rows",
    "sync_tombstones",
    "sync_unique_classes",
    "sync_version_assets",
    "sync_version_refs",
    "sync_seeded_tables",
    "sync_rows",
];

/// Updates `replica` to [`RETIRED_ITEMS`] as a migration that drops checklist items would: the
/// rows go away with the sync bookkeeping of table 3, while the stored operations stay.
async fn drop_items(replica: &mut Replica) {
    replica.exec("DELETE FROM quick_note_checklist_items").await;
    let table = ITEMS_TABLE.0;
    let bookkeeping: String = TABLE_BOOKKEEPING
        .iter()
        .map(|name| format!("DELETE FROM {name} WHERE table_id = {table};\n"))
        .collect();
    replica.exec(&bookkeeping).await;
    replica.engine = test_engine_of(&RETIRED_ITEMS);
}

/// Seals a checklist item on `replica`, then an operation that writes only that item, then one
/// that writes the item and its note.
async fn seal_item_history(replica: &mut Replica) {
    seed_note(replica).await;
    replica
        .exec(
            "INSERT INTO quick_note_checklist_items (id, note_id, text, order_key)
                 VALUES ('item-1', 'note-1', 'Milk', 'a0');",
        )
        .await;
    replica.seal().await.unwrap();
    replica
        .exec("UPDATE quick_note_checklist_items SET checked = 1 WHERE id = 'item-1'")
        .await;
    replica.seal().await.unwrap();
    let only_items = replica.own_ops().await.pop().unwrap();
    match Envelope::decode(&only_items)
        .unwrap()
        .operation()
        .unwrap()
        .content
    {
        Content::Changes(changes) => assert!(
            !changes.is_empty() && changes.iter().all(|change| change.table == ITEMS_TABLE),
            "{changes:?}"
        ),
        other => panic!("not a change operation: {other:?}"),
    }
    replica
        .exec(
            "UPDATE quick_note_checklist_items SET text = 'Oat milk' WHERE id = 'item-1';
             UPDATE quick_notes SET title = 'Two' WHERE id = 'note-1';",
        )
        .await;
    replica.seal().await.unwrap();
}

#[test]
fn an_upgraded_origin_converges_with_replicas_that_dropped_its_retired_changes() {
    block_on(async {
        let mut replicas = replicas(2).await;
        let [origin, receiver] = replicas.as_mut_slice() else {
            unreachable!("two replicas");
        };
        seal_item_history(origin).await;
        receiver.engine = test_engine_of(&RETIRED_ITEMS);
        let ops = origin.own_ops().await;
        receive_all(receiver, &ops).await;

        drop_items(origin).await;
        origin.check_invariants().await;
        assert_eq!(origin.domain_dump().await, receiver.domain_dump().await);
        compact_settled(origin).await;
        compact_settled(receiver).await;

        origin
            .exec("UPDATE quick_notes SET title = 'Three' WHERE id = 'note-1'")
            .await;
        origin.seal().await.unwrap();
        receiver.pull(origin).await;
        origin.pull(receiver).await;
        assert_eq!(
            receiver
                .count("SELECT count(*) FROM quick_notes WHERE title = 'Three'")
                .await,
            1
        );
        assert_eq!(origin.domain_dump().await, receiver.domain_dump().await);
        compact_settled(origin).await;
        compact_settled(receiver).await;
        assert_eq!(origin.domain_dump().await, receiver.domain_dump().await);
    });
}

#[test]
fn a_reseal_leaves_out_retired_changes_and_keeps_an_emptied_operation() {
    block_on(async {
        let mut a = Replica::new(0, 1).await;
        let mut hub = Replica::new(1, 1).await;
        seed_note(&mut a).await;
        a.seal().await.unwrap();
        let keep_through = a.stored_vector().await.get(&a.writer());
        let mut clone = a.clone_installation(2).await;
        a.exec("UPDATE quick_notes SET title = 'Original' WHERE id = 'note-1'")
            .await;
        a.seal().await.unwrap();
        // The clone seals the item, an operation of only the item, and one of both.
        clone
            .exec(
                "INSERT INTO quick_note_checklist_items (id, note_id, text, order_key)
                     VALUES ('item-1', 'note-1', 'Milk', 'a0');
                 UPDATE quick_notes SET title = 'Clone' WHERE id = 'note-1';",
            )
            .await;
        clone.seal().await.unwrap();
        clone
            .exec("UPDATE quick_note_checklist_items SET checked = 1 WHERE id = 'item-1'")
            .await;
        clone.seal().await.unwrap();
        clone
            .exec(
                "UPDATE quick_note_checklist_items SET text = 'Oat milk' WHERE id = 'item-1';
                 UPDATE quick_notes SET title = 'Clone two' WHERE id = 'note-1';",
            )
            .await;
        clone.seal().await.unwrap();
        hub.pull(&mut a).await;
        for replica in [&mut a, &mut hub, &mut clone] {
            drop_items(replica).await;
        }

        let old = clone.writer();
        clone.rotate();
        let report = clone
            .engine
            .reseal_fork(
                &mut clone.conn,
                &clone.ctx,
                old,
                keep_through,
                &mut clone.identity.local(),
                clone.now_ms,
            )
            .await
            .unwrap();
        assert_eq!(report.replaced_ops, 3);
        let resealed: Vec<Change> = clone
            .own_ops()
            .await
            .iter()
            .filter_map(|bytes| {
                let operation = Envelope::decode(bytes).unwrap().operation().unwrap();
                match operation.content {
                    Content::Changes(changes) if operation.writer == clone.writer() => {
                        Some(changes)
                    }
                    _ => None,
                }
            })
            .flatten()
            .collect();
        assert!(!resealed.is_empty());
        assert!(
            resealed.iter().all(|change| change.table != ITEMS_TABLE),
            "{resealed:?}"
        );
        clone.pull(&mut hub).await;
        hub.pull(&mut clone).await;
        a.pull(&mut hub).await;
        let mut replicas = vec![a, hub, clone];
        converge(&mut replicas).await;
        assert_converged(&mut replicas).await;
        assert_eq!(
            replicas[0]
                .count("SELECT count(*) FROM quick_note_checklist_items")
                .await,
            0
        );
        for replica in &mut replicas {
            compact_settled(replica).await;
        }
    });
}

#[test]
fn a_retired_table_is_refused_from_the_version_that_retires_it() {
    block_on(async {
        let mut replicas = replicas(4).await;
        let [sender, older, newer, receiver] = replicas.as_mut_slice() else {
            unreachable!("four replicas");
        };
        seed_note(sender).await;
        sender
            .exec(
                "INSERT INTO quick_note_checklist_items (id, note_id, text, order_key)
                     VALUES ('item-1', 'note-1', 'Milk', 'a0');",
            )
            .await;
        sender.seal().await.unwrap();
        let changes = vec![
            sealed_create(sender, TAGS_TABLE, "tag-1").await,
            sealed_create(sender, quick_notes::NOTES_TABLE, "note-1").await,
            sealed_create(sender, ITEMS_TABLE, "item-1").await,
        ];
        receiver.engine = test_engine_of(&RETIRED_ITEMS);
        assert_eq!(
            forged_outcome(older, receiver, &TEST_MANIFEST, changes.clone()).await,
            vec![StoreOutcome::Stored { held: None }]
        );
        assert_eq!(
            forged_outcome(newer, receiver, &RETIRED_ITEMS, changes).await,
            vec![StoreOutcome::Stored {
                held: Some(HoldReason::Invalid)
            }]
        );
    });
}

#[test]
fn an_older_operation_applies_without_the_values_of_a_retired_group() {
    block_on(async {
        let mut replicas = replicas(3).await;
        let [sender, first, second] = replicas.as_mut_slice() else {
            unreachable!("three replicas");
        };
        seed_note(sender).await;
        sender.seal().await.unwrap();
        // A write of only the retired group, and one alongside a group that stays.
        sender
            .exec("UPDATE quick_note_tags SET color = 7 WHERE id = 'tag-1'")
            .await;
        sender.seal().await.unwrap();
        sender
            .exec(
                "UPDATE quick_note_tags SET color = 9, name = 'Home' WHERE id = 'tag-1';
                 UPDATE quick_notes SET title = 'Two' WHERE id = 'note-1';",
            )
            .await;
        sender.seal().await.unwrap();
        let ops = sender.own_ops().await;

        first.engine = test_engine_of(&RETIRED_COLOR);
        second.engine = test_engine_of(&RETIRED_COLOR);
        for op in &ops {
            receive_all(first, std::slice::from_ref(op)).await;
        }
        receive_all(second, &ops).await;
        for replica in [&mut *first, &mut *second] {
            for (sql, expected) in [
                (
                    "SELECT count(*) FROM quick_notes WHERE id = 'note-1' AND title = 'Two'",
                    1,
                ),
                (
                    "SELECT count(*) FROM quick_note_tags WHERE id = 'tag-1' AND name = 'Home'",
                    1,
                ),
                // The tag holds the column's SQL default, as no operation writes it.
                ("SELECT color FROM quick_note_tags WHERE id = 'tag-1'", 30),
                (
                    "SELECT count(*) FROM sync_register_versions
                     WHERE table_id = 1 AND group_id = 4",
                    0,
                ),
            ] {
                assert_eq!(replica.count(sql).await, expected, "{sql}");
            }
            replica.check_invariants().await;
        }
        assert_eq!(first.domain_dump().await, second.domain_dump().await);
        compact_settled(first).await;
        compact_settled(second).await;
        assert_eq!(first.domain_dump().await, second.domain_dump().await);
    });
}

#[test]
fn a_retired_group_is_refused_from_the_version_that_retires_it() {
    block_on(async {
        let mut replicas = replicas(3).await;
        let [sender, newer, receiver] = replicas.as_mut_slice() else {
            unreachable!("three replicas");
        };
        seed_note(sender).await;
        sender.seal().await.unwrap();
        let tag = sealed_create(sender, TAGS_TABLE, "tag-1").await;
        assert!(
            tag.groups
                .iter()
                .any(|value| value.group == tag_group::COLOR)
        );
        receiver.engine = test_engine_of(&RETIRED_COLOR);
        assert_eq!(
            forged_outcome(newer, receiver, &RETIRED_COLOR, vec![tag]).await,
            vec![StoreOutcome::Stored {
                held: Some(HoldReason::Invalid)
            }]
        );
    });
}

/// The vault engine, whose manifest retires Music playlist intended uses.
fn vault_engine() -> Engine {
    Engine::with(&VAULT_MANIFEST, vault_adapters(), vault_hooks()).unwrap()
}

/// A change of the retired `music_playlist_intended_uses` writing `groups`.
fn intended_use(action: ChangeAction, groups: Vec<(u8, Vec<Field>)>) -> Change {
    let table = INTENDED_USES_RETIREMENT.table;
    Change {
        table,
        row: RowKey::new("music-intended-use-1").unwrap(),
        action,
        groups: groups
            .into_iter()
            .map(|(group, fields)| {
                GroupValue::new(table, group_id(group), Value::new(fields).unwrap())
            })
            .collect(),
        replaced_by: None,
        cause: None,
    }
}

/// The identity and existence an intended use was created with.
fn intended_use_create() -> Change {
    intended_use(
        ChangeAction::Create,
        vec![
            (
                0,
                vec![
                    Field::Text("playlist-1".to_string()),
                    Field::Text("focus".to_string()),
                ],
            ),
            (1, vec![Field::Integer(1)]),
        ],
    )
}

/// A change of a table that stays, sealed alongside the intended uses.
fn playlist_tombstone() -> Change {
    Change {
        table: PLAYLISTS_TABLE,
        row: RowKey::new("playlist-2").unwrap(),
        action: ChangeAction::Tombstone,
        groups: Vec::new(),
        replaced_by: None,
        cause: None,
    }
}

#[test]
fn vault_operations_drop_intended_uses_before_their_retirement_and_refuse_them_after() {
    let engine = vault_engine();
    let since = INTENDED_USES_RETIREMENT.since;
    for version in VAULT_MINIMUM_MANIFEST_VERSION..since {
        let mut changes = vec![
            intended_use_create(),
            intended_use(ChangeAction::Write, vec![(1, vec![Field::Integer(0)])]),
            intended_use(ChangeAction::Tombstone, Vec::new()),
            playlist_tombstone(),
        ];
        engine.upgrade(version, &mut changes).unwrap();
        assert_eq!(changes, vec![playlist_tombstone()], "version {version}");
        let mut alone = vec![intended_use_create()];
        engine.upgrade(version, &mut alone).unwrap();
        assert!(alone.is_empty(), "an operation may be left without changes");
    }
    for version in since..=VAULT_MANIFEST_VERSION {
        for change in [
            intended_use_create(),
            intended_use(ChangeAction::Tombstone, Vec::new()),
        ] {
            assert_eq!(
                engine.upgrade(version, &mut vec![change, playlist_tombstone()]),
                Err("retired table"),
                "version {version}"
            );
        }
    }
}

#[test]
fn older_intended_uses_must_match_their_recorded_shape() {
    let engine = vault_engine();
    let version = VAULT_MINIMUM_MANIFEST_VERSION;
    let identity = || {
        (
            0,
            vec![
                Field::Text("playlist-1".to_string()),
                Field::Text("focus".to_string()),
            ],
        )
    };
    for (change, problem) in [
        (
            intended_use(
                ChangeAction::Create,
                vec![identity(), (1, vec![Field::Integer(2)])],
            ),
            "retired group value",
        ),
        (
            intended_use(ChangeAction::Create, vec![identity()]),
            "retired table create groups",
        ),
        (
            intended_use(ChangeAction::Write, vec![(2, vec![Field::Integer(1)])]),
            "retired table group",
        ),
        (
            intended_use(
                ChangeAction::Write,
                vec![(0, vec![Field::Text("playlist-1".to_string())])],
            ),
            "retired group field count",
        ),
        (
            intended_use(
                ChangeAction::Write,
                vec![(
                    0,
                    vec![
                        Field::Text("playlist-1".to_string()),
                        Field::Text("x".repeat(33)),
                    ],
                )],
            ),
            "retired group value",
        ),
    ] {
        assert_eq!(
            engine.upgrade(version, &mut vec![change, playlist_tombstone()]),
            Err(problem)
        );
    }
}

#[test]
fn a_retired_id_is_never_used_again() {
    let invalid = |manifest: Manifest| {
        let manifest: &'static Manifest = Box::leak(Box::new(manifest));
        match Engine::with(
            manifest,
            super::fixture::test_adapters(),
            crate::domains::vault_hooks(),
        ) {
            Err(SyncError::InvalidManifest(detail)) => detail,
            Err(other) => panic!("unexpected error: {other:?}"),
            Ok(_) => panic!("the retirement was accepted"),
        }
    };
    let items: Vec<RetiredGroup> = quick_notes::ITEMS
        .groups
        .iter()
        .map(retired_shape)
        .collect();
    let items: &'static [RetiredGroup] = Box::leak(items.into_boxed_slice());
    let color = retired_shape(
        quick_notes::TAGS
            .group(tag_group::COLOR)
            .expect("tags carry a color"),
    );
    let table = |since| Retirement {
        table: ITEMS_TABLE,
        retired: Retired::Table {
            key_rule: quick_notes::ITEMS.key_rule,
            groups: items,
        },
        since,
    };
    let group = |since| Retirement {
        table: TAGS_TABLE,
        retired: Retired::Group(color),
        since,
    };
    let current = || retiring(TEST_DOMAINS, &test_scopes(), Vec::new());

    assert!(
        invalid(current().with_retirements(Box::leak(Box::new([table(RETIRING_VERSION)]))))
            .contains("the id is used by a current table")
    );
    assert!(
        invalid(current().with_retirements(Box::leak(Box::new([group(RETIRING_VERSION)]))))
            .contains("the id is used by a current group")
    );
    let without_items = || {
        let tables = quick_notes::DOMAIN
            .tables
            .iter()
            .filter(|table| table.id != ITEMS_TABLE)
            .copied()
            .collect();
        retiring(
            domains_with(tables),
            &scopes_without(ITEMS_TABLE),
            Vec::new(),
        )
    };
    assert!(
        invalid(without_items().with_retirements(Box::leak(Box::new([table(OLD_VERSION)]))))
            .contains(&format!("version {OLD_VERSION} is out of range"))
    );
    assert!(
        invalid(without_items().with_retirements(Box::leak(Box::new([
            table(RETIRING_VERSION),
            table(RETIRING_VERSION)
        ]))))
        .contains("the table is retired twice")
    );
}

/// Updates `replica` to [`RETIRED_COLOR`] as a migration that drops the tag color would: what the
/// engine keeps about the group goes away, while the rows and the stored operations stay.
async fn drop_color(replica: &mut Replica) {
    let table = TAGS_TABLE.0;
    let group = tag_group::COLOR.get();
    let bit = 1_u64 << group;
    // The engine refuses stored versions and pending captures of a group the manifest does not
    // name. A late change carries every value it wrote in one sealed blob, so one that names the
    // group goes whole.
    let cleanup = format!(
        "DELETE FROM sync_register_versions WHERE table_id = {table} AND group_id = {group};
         DELETE FROM sync_displaced_versions WHERE table_id = {table} AND group_id = {group};
         DELETE FROM sync_restated_groups WHERE table_id = {table} AND group_id = {group};
         DELETE FROM sync_merge_bases WHERE table_id = {table} AND group_id = {group};
         DELETE FROM sync_merge_base_frontier WHERE table_id = {table} AND group_id = {group};
         DELETE FROM sync_late_changes WHERE table_id = {table} AND mask & {bit};
         UPDATE sync_rows SET conflict_mask = conflict_mask & ~{bit}
         WHERE table_id = {table} AND conflict_mask & {bit};
         UPDATE sync_capture SET mask = mask & ~{bit}, forced_mask = forced_mask & ~{bit}
         WHERE table_id = {table};
         DELETE FROM sync_capture
         WHERE table_id = {table} AND mask = 0 AND forced_mask = 0 AND created = 0 AND deleted = 0;"
    );
    replica.exec(&cleanup).await;
    replica.engine = test_engine_of(&RETIRED_COLOR);
}

#[test]
fn an_upgraded_replica_seals_and_converges_without_what_it_kept_of_a_retired_group() {
    block_on(async {
        let mut replicas = replicas(2).await;
        let [origin, receiver] = replicas.as_mut_slice() else {
            unreachable!("two replicas");
        };
        seed_note(origin).await;
        origin.seal().await.unwrap();
        receiver.pull(origin).await;
        // Both replicas write the color at once, so each keeps versions of it.
        origin
            .exec("UPDATE quick_note_tags SET color = 3 WHERE id = 'tag-1'")
            .await;
        receiver
            .exec("UPDATE quick_note_tags SET color = 5 WHERE id = 'tag-1'")
            .await;
        origin.seal().await.unwrap();
        receiver.seal().await.unwrap();
        receiver.pull(origin).await;
        origin.pull(receiver).await;
        let versions = format!(
            "SELECT count(*) FROM sync_register_versions WHERE table_id = {} AND group_id = {}",
            TAGS_TABLE.0,
            tag_group::COLOR.get()
        );
        assert!(origin.count(&versions).await > 0);

        // The update arrives with a color written alone, and with a new tag, both unsealed.
        origin
            .exec(
                "UPDATE quick_note_tags SET color = 7 WHERE id = 'tag-1';
                 INSERT INTO quick_note_tags (id, name, color, order_key)
                     VALUES ('tag-2', 'Later', 2, 'a5');",
            )
            .await;
        for replica in [&mut *origin, &mut *receiver] {
            drop_color(replica).await;
            assert_eq!(replica.count(&versions).await, 0);
            replica.check_invariants().await;
        }
        assert_eq!(
            origin.count("SELECT count(*) FROM sync_capture").await,
            1,
            "only the new tag is left to seal"
        );

        origin.seal().await.unwrap();
        receiver
            .exec("UPDATE quick_note_tags SET name = 'Home' WHERE id = 'tag-1'")
            .await;
        receiver.seal().await.unwrap();
        receiver.pull(origin).await;
        origin.pull(receiver).await;
        for replica in [&mut *origin, &mut *receiver] {
            for sql in [
                "SELECT count(*) FROM quick_note_tags WHERE id = 'tag-1' AND name = 'Home'",
                "SELECT count(*) FROM quick_note_tags WHERE id = 'tag-2' AND name = 'Later'",
            ] {
                assert_eq!(replica.count(sql).await, 1, "{sql}");
            }
            compact_settled(replica).await;
            // A real update drops the column, which stands here with the last value of each replica.
            replica.exec("UPDATE quick_note_tags SET color = 0").await;
        }
        assert_eq!(origin.domain_dump().await, receiver.domain_dump().await);
    });
}
