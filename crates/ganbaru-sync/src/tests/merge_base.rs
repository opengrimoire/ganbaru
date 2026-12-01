//! Merge base retention: a group that opts in keeps the versions its edits superseded on every
//! replica, a row and group and a space stay within their caps while the evicted frontier
//! advances, versions of writers outside the space are never kept, a bind, a purge, and a
//! rollback drop them, and compaction leaves them.

use std::sync::LazyLock;

use ganbaru_sync_contracts::{GroupId, Hlc, SpaceId, TableId};

use super::authorization::{Superseded, remove_entry, superseded};
use super::bind::{child_entry, rename, vault};
use super::block_on;
use super::fixture::{TEST_DOMAINS, test_engine_of, test_scopes};
use super::holds::sealed_create;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::Replica;
use super::seal_firewall::{Shared, row_space};
use crate::COMPACTION_BATCH_OPS;
use crate::manifest::Manifest;
use crate::manifest::vault::VAULT_MANIFEST_VERSION;
use crate::manifest::vault::projects::{PROJECTS_TABLE, TASKS_TABLE, task_group};
use crate::manifest::vault::quick_notes::{NOTES_TABLE, note_group};
use crate::merge::{Stored, table_param};
use crate::merge_base::{BYTES_PER_SPACE, VERSION_OVERHEAD_BYTES, VERSIONS_PER_GROUP, retain};

const BASES: &str = "SELECT COUNT(*) FROM sync_merge_bases";
const FRONTIER: &str = "SELECT COUNT(*) FROM sync_merge_base_frontier";

fn manifest_with(groups: &'static [(TableId, GroupId)]) -> Manifest {
    Manifest::from_domains(VAULT_MANIFEST_VERSION, TEST_DOMAINS)
        .with_scopes(&test_scopes())
        .with_merge_bases(groups)
}

pub(super) static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    manifest_with(&[
        (TASKS_TABLE, task_group::TITLE),
        (NOTES_TABLE, note_group::TITLE),
    ])
});

/// Makes `replica` run the manifest that opts titles in.
pub(super) fn opt_in(mut replica: Replica) -> Replica {
    replica.engine = test_engine_of(&MANIFEST);
    replica
}

pub(super) async fn note(replica: &mut Replica, id: &str, title: &str) {
    replica
        .exec(&format!(
            "INSERT INTO quick_notes (id, title, order_key, body_plain_text)
             VALUES ('{id}', '{title}', 'a0', '')"
        ))
        .await;
    replica.seal().await.unwrap();
}

pub(super) async fn retitle(replica: &mut Replica, id: &str, title: &str) {
    replica
        .exec(&format!(
            "UPDATE quick_notes SET title = '{title}' WHERE id = '{id}'"
        ))
        .await;
    replica.seal().await.unwrap();
}

/// The kept versions of a row as `(writer, sequence, value hash)`, oldest first.
async fn bases(replica: &mut Replica, table: TableId, key: &str) -> Vec<(Vec<u8>, i64, Vec<u8>)> {
    sqlx::query_as(
        "SELECT writer_id, seq, value_hash FROM sync_merge_bases
         WHERE table_id = ? AND row_key = ? ORDER BY retained_order",
    )
    .bind(table_param(table))
    .bind(key)
    .fetch_all(&mut replica.conn)
    .await
    .unwrap()
}

/// Whether a kept version of `key` holds `text` in its value.
async fn keeps(replica: &mut Replica, key: &str, text: &str) -> bool {
    replica
        .count(&format!(
            "{BASES} WHERE row_key = '{key}'
                AND instr(value, CAST('{text}' AS BLOB)) > 0"
        ))
        .await
        > 0
}

/// The evicted sequence of `key`, which one writer wrote.
async fn evicted(replica: &mut Replica, key: &str) -> Option<i64> {
    sqlx::query_scalar("SELECT seq FROM sync_merge_base_frontier WHERE row_key = ?")
        .bind(key)
        .fetch_optional(&mut replica.conn)
        .await
        .unwrap()
}

#[test]
fn merge_base_retention_keeps_superseded_versions_on_every_replica() {
    block_on(async {
        let mut writer = opt_in(Replica::new(0, 901).await);
        let mut reader = opt_in(Replica::new(1, 901).await);
        note(&mut writer, "note-1", "First").await;
        reader.pull(&mut writer).await;
        assert_eq!(writer.count(BASES).await, 0, "a current version is no base");
        retitle(&mut writer, "note-1", "Second").await;
        reader.pull(&mut writer).await;
        retitle(&mut reader, "note-1", "Third").await;
        writer.pull(&mut reader).await;

        let kept = bases(&mut writer, NOTES_TABLE, "note-1").await;
        assert_eq!(kept.len(), 2);
        assert_eq!(kept, bases(&mut reader, NOTES_TABLE, "note-1").await);
        for replica in [&mut writer, &mut reader] {
            assert!(keeps(replica, "note-1", "First").await);
            assert!(keeps(replica, "note-1", "Second").await);
            assert!(!keeps(replica, "note-1", "Third").await);
            assert_eq!(replica.count(FRONTIER).await, 0);
        }
    });
}

#[test]
fn merge_base_retention_skips_concurrent_versions_and_groups_that_do_not_opt_in() {
    block_on(async {
        let mut one = opt_in(Replica::new(0, 902).await);
        let mut two = opt_in(Replica::new(1, 902).await);
        let mut plain = Replica::new(2, 902).await;
        note(&mut one, "note-1", "First").await;
        two.pull(&mut one).await;
        retitle(&mut one, "note-1", "Mine").await;
        retitle(&mut two, "note-1", "Theirs").await;
        one.pull(&mut two).await;
        plain.pull(&mut one).await;

        assert_eq!(
            bases(&mut one, NOTES_TABLE, "note-1").await.len(),
            1,
            "two current versions share one base"
        );
        assert!(keeps(&mut one, "note-1", "First").await);
        assert_eq!(
            one.count(&format!(
                "{BASES} WHERE group_id <> {}",
                note_group::TITLE.get()
            ))
            .await,
            0
        );
        assert_eq!(plain.count(BASES).await, 0);
    });
}

#[test]
fn merge_base_eviction_past_the_version_cap_advances_the_frontier() {
    block_on(async {
        let mut replica = opt_in(Replica::new(0, 903).await);
        note(&mut replica, "note-1", "Title 0").await;
        for edit in 1..=VERSIONS_PER_GROUP {
            retitle(&mut replica, "note-1", &format!("Title {edit}")).await;
        }
        let full = bases(&mut replica, NOTES_TABLE, "note-1").await;
        assert_eq!(i64::try_from(full.len()).unwrap(), VERSIONS_PER_GROUP);
        assert_eq!(evicted(&mut replica, "note-1").await, None);

        for (edit, oldest) in full.iter().take(2).enumerate() {
            retitle(&mut replica, "note-1", &format!("Later {edit}")).await;
            assert_eq!(evicted(&mut replica, "note-1").await, Some(oldest.1));
        }
        let kept = bases(&mut replica, NOTES_TABLE, "note-1").await;
        assert_eq!(kept.len(), full.len());
        assert_eq!(kept[..kept.len() - 2], full[2..]);
        assert_eq!(replica.count(FRONTIER).await, 1);
    });
}

#[test]
fn merge_base_eviction_past_the_byte_cap_takes_the_oldest_version_of_the_space() {
    block_on(async {
        let mut replica = opt_in(Replica::new(0, 904).await);
        note(&mut replica, "note-1", "First").await;
        note(&mut replica, "note-2", "First").await;
        retitle(&mut replica, "note-1", "Second").await;
        let large = BYTES_PER_SPACE - VERSION_OVERHEAD_BYTES;
        replica
            .exec(&format!(
                "UPDATE sync_merge_bases SET value = zeroblob({large}), value_bytes = {large}"
            ))
            .await;
        let oldest = bases(&mut replica, NOTES_TABLE, "note-1").await;
        assert_eq!(oldest.len(), 1);

        retitle(&mut replica, "note-2", "Second").await;
        assert_eq!(bases(&mut replica, NOTES_TABLE, "note-1").await, []);
        assert_eq!(evicted(&mut replica, "note-1").await, Some(oldest[0].1));
        assert_eq!(bases(&mut replica, NOTES_TABLE, "note-2").await.len(), 1);
        assert_eq!(evicted(&mut replica, "note-2").await, None);
    });
}

#[test]
fn merge_base_bind_clears_the_row_and_never_keeps_an_outside_version() {
    block_on(async {
        let (anchor, _) = vault(905, 0).await;
        let mut anchor = opt_in(anchor);
        for edit in 0..=VERSIONS_PER_GROUP {
            rename(&mut anchor, &format!("Personal {edit}")).await;
        }
        assert_eq!(anchor.count(BASES).await, VERSIONS_PER_GROUP);
        assert_eq!(anchor.count(FRONTIER).await, 1);

        let mut shared = Shared::found(&mut anchor, PROJECT, 205).await;
        anchor
            .sequence(child_entry(&shared))
            .await
            .unwrap()
            .unwrap();
        anchor.apply_all().await.unwrap();
        assert_eq!(
            row_space(&mut anchor, TASKS_TABLE, "task-a").await,
            Some(shared.ctx.space)
        );
        assert_eq!(anchor.count(BASES).await, 0, "the bind drops the bases");
        assert_eq!(anchor.count(FRONTIER).await, 0);
        for space in [anchor.ctx.space, shared.ctx.space] {
            let unlost = "SELECT COUNT(*) FROM sync_writers w
                 WHERE w.space_id = x'{space}' AND w.stored_seq >= 1 AND NOT EXISTS (
                    SELECT 1 FROM sync_merge_base_floor f
                    WHERE f.space_id = w.space_id AND f.writer_id = w.writer_id)"
                .replace("{space}", &space.to_hex());
            assert_eq!(anchor.count(&unlost).await, 0);
        }
        assert!(
            anchor
                .count("SELECT COUNT(*) FROM sync_merge_base_floor")
                .await
                > 0
        );

        // The baseline replaces the personal version, which no space writer wrote.
        let baseline = shared.seal(&mut anchor).await;
        assert!(baseline.changes >= 1, "{baseline:?}");
        let outside = "SELECT COUNT(*) FROM sync_register_versions
             WHERE table_id = {table} AND row_key = 'task-a' AND writer_id = x'{writer}'"
            .replace("{table}", &table_param(TASKS_TABLE).to_string())
            .replace("{writer}", &anchor.writer().to_hex());
        assert_eq!(anchor.count(&outside).await, 0, "the baseline replaced it");
        assert_eq!(anchor.count(BASES).await, 0);

        anchor
            .exec("UPDATE project_tasks SET title = 'Shared' WHERE id = 'task-a'")
            .await;
        let sealed = shared.seal(&mut anchor).await;
        assert!(sealed.invalid_rows.is_empty(), "{sealed:?}");
        let kept = bases(&mut anchor, TASKS_TABLE, "task-a").await;
        assert_eq!(kept.len(), 1, "the baseline's version is the space's own");
        assert_ne!(kept[0].0, anchor.writer().as_bytes().as_slice());
        let home: Vec<u8> = sqlx::query_scalar("SELECT space_id FROM sync_merge_bases")
            .fetch_one(&mut anchor.conn)
            .await
            .unwrap();
        assert_eq!(home, shared.ctx.space.as_bytes());
    });
}

#[test]
fn merge_base_purge_drops_the_bases_of_the_space_and_keeps_the_others() {
    block_on(async {
        let mut replica = opt_in(Replica::new(0, 906).await);
        let mut shared = Shared::found(&mut replica, PROJECT, 206).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!(
                "{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        note(&mut replica, "note-1", "First").await;
        shared.seal(&mut replica).await;
        retitle(&mut replica, "note-1", "Second").await;
        for edit in 0..=VERSIONS_PER_GROUP {
            replica
                .exec(&format!(
                    "UPDATE project_tasks SET title = 'Edit {edit}' WHERE id = 'task-a'"
                ))
                .await;
            shared.seal(&mut replica).await;
        }
        assert_eq!(replica.count(BASES).await, VERSIONS_PER_GROUP + 1);
        assert_eq!(replica.count(FRONTIER).await, 1);

        let device = replica.device_id.clone();
        replica
            .engine
            .purge_space(&mut replica.conn, &shared.ctx, &device)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row_space(&mut replica, PROJECTS_TABLE, PROJECT).await, None);
        assert_eq!(replica.count(BASES).await, 1);
        assert!(keeps(&mut replica, "note-1", "First").await);
        assert_eq!(replica.count(FRONTIER).await, 0);
    });
}

#[test]
fn merge_base_rollback_drops_the_bases_of_the_removed_operations() {
    block_on(async {
        let mut anchor = opt_in(Replica::anchor(0, 907).await);
        let mut removed = Replica::new(1, 907).await;
        let mut honest = opt_in(Replica::new(2, 907).await);
        note(&mut anchor, "note-1", "First").await;
        removed.pull(&mut anchor).await;
        honest.pull(&mut anchor).await;
        // The anchor never receives these, so the removal cuts them off.
        retitle(&mut removed, "note-1", "Late").await;
        retitle(&mut removed, "note-1", "Later").await;
        honest.pull(&mut removed).await;
        assert!(keeps(&mut honest, "note-1", "First").await);
        assert!(keeps(&mut honest, "note-1", "Late").await);

        let device = removed.device_id.clone();
        anchor.remove(&device).await.unwrap();
        honest.pull(&mut anchor).await;
        assert!(!keeps(&mut honest, "note-1", "Late").await);
        assert_eq!(
            honest
                .count(&format!(
                    "{BASES} WHERE writer_id = x'{}'",
                    removed.writer().to_hex()
                ))
                .await,
            0
        );
    });
}

/// Without the removed writer's frontier past the cut, the device that rolled back would find the
/// restored first title as the base of two edits that a device yet to learn the removal merges
/// against the removed writer's last title.
#[test]
fn merge_base_rollback_keeps_the_frontier_that_marks_a_lost_better_base() {
    block_on(async {
        let mut anchor = opt_in(Replica::anchor(0, 909).await);
        let mut removed = opt_in(Replica::new(1, 909).await);
        let mut learned = opt_in(Replica::new(2, 909).await);
        let mut behind = opt_in(Replica::new(3, 909).await);
        let mut editors = [
            opt_in(Replica::new(4, 909).await),
            opt_in(Replica::new(5, 909).await),
        ];
        note(&mut anchor, "note-1", "First").await;
        removed.pull(&mut anchor).await;
        for edit in 0..VERSIONS_PER_GROUP + 2 {
            retitle(&mut removed, "note-1", &format!("Late {edit}")).await;
        }
        for replica in [&mut learned, &mut behind] {
            replica.pull(&mut removed).await;
        }
        for (index, editor) in editors.iter_mut().enumerate() {
            editor.pull(&mut removed).await;
            retitle(editor, "note-1", &format!("Seen {index}")).await;
            behind.pull(editor).await;
        }
        assert!(!keeps(&mut learned, "note-1", "First").await);
        let frontier = format!(
            "SELECT seq FROM sync_merge_base_frontier WHERE writer_id = x'{}'",
            removed.writer().to_hex()
        );
        let evicted = learned.count(&frontier).await;

        let device = removed.device_id.clone();
        anchor.remove(&device).await.unwrap();
        learned.pull(&mut anchor).await;
        for editor in &mut editors {
            learned.pull(editor).await;
        }

        let last = format!("Late {}", VERSIONS_PER_GROUP + 1);
        assert!(keeps(&mut behind, "note-1", &last).await);
        assert_eq!(bases(&mut learned, NOTES_TABLE, "note-1").await.len(), 1);
        assert!(keeps(&mut learned, "note-1", "First").await);
        assert_eq!(learned.count(&frontier).await, evicted);
    });
}

#[test]
fn merge_base_retention_keeps_a_version_applied_again_after_one_that_saw_it() {
    block_on(async {
        let Superseded {
            mut hub,
            mut contender,
            mut member,
            ..
        } = superseded(910).await;
        note(&mut member, "note-1", "First").await;
        hub.pull(&mut member).await;
        retitle(&mut member, "note-1", "Late").await;
        let mut honest = Replica::new(2, 910).await;
        honest.pull(&mut member).await;
        retitle(&mut honest, "note-1", "Seen").await;
        hub.sequence(remove_entry(&member.device_id))
            .await
            .unwrap()
            .unwrap();

        let mut lifted = opt_in(Replica::new(3, 910).await);
        lifted.pull(&mut hub).await;
        for operations in [member.own_ops().await, honest.own_ops().await] {
            lifted.receive(&operations).await;
            lifted.apply_all().await.unwrap();
        }
        assert!(keeps(&mut lifted, "note-1", "First").await);
        assert!(!keeps(&mut lifted, "note-1", "Late").await);

        // The contender's chain lifts the removal, so the late edit applies after the one that
        // saw it.
        lifted.receive(&contender.own_ops().await).await;
        lifted.apply_all().await.unwrap();
        assert_eq!(
            lifted
                .scalar_text("SELECT title FROM quick_notes WHERE id = 'note-1'")
                .await
                .as_deref(),
            Some("Seen")
        );
        assert!(keeps(&mut lifted, "note-1", "First").await);
        assert!(keeps(&mut lifted, "note-1", "Late").await);
        assert_eq!(bases(&mut lifted, NOTES_TABLE, "note-1").await.len(), 2);
    });
}

#[test]
fn merge_base_retention_refuses_a_row_of_another_space() {
    block_on(async {
        let mut replica = opt_in(Replica::new(0, 911).await);
        note(&mut replica, "note-1", "First").await;
        let create = sealed_create(&mut replica, NOTES_TABLE, "note-1").await;
        let title = create
            .groups
            .iter()
            .find(|group| group.group == note_group::TITLE)
            .unwrap();
        let stored = Stored {
            group: title.group,
            writer: replica.writer(),
            seq: 1,
            clock: Hlc::from_u64(1),
            hash: title.hash,
            value: None,
        };
        let home = replica.ctx.space;
        let other = SpaceId::from_bytes([9; 16]);
        assert_ne!(home, other);
        for (space, kept) in [(other, 0), (home, 1)] {
            retain(
                &mut replica.conn,
                space,
                NOTES_TABLE,
                "note-1",
                &stored,
                &title.value,
            )
            .await
            .unwrap();
            assert_eq!(replica.count(BASES).await, kept);
            assert_eq!(replica.count(FRONTIER).await, 0);
        }
    });
}

#[test]
fn merge_bases_survive_compaction() {
    block_on(async {
        let mut replica = opt_in(Replica::new(0, 908).await);
        note(&mut replica, "note-1", "First").await;
        retitle(&mut replica, "note-1", "Second").await;
        retitle(&mut replica, "note-1", "Third").await;
        let before = bases(&mut replica, NOTES_TABLE, "note-1").await;
        assert_eq!(before.len(), 2);
        let limit = replica.stored_vector().await;
        let report = replica.compact(&limit, COMPACTION_BATCH_OPS).await.unwrap();
        assert!(report.compacted >= 2, "{report:?}");
        assert_eq!(bases(&mut replica, NOTES_TABLE, "note-1").await, before);
        assert!(keeps(&mut replica, "note-1", "First").await);
        assert!(keeps(&mut replica, "note-1", "Second").await);
    });
}

#[test]
fn merge_base_groups_are_surfaced_registers_and_show_in_the_summary() {
    MANIFEST.validate().unwrap();
    let opted = MANIFEST.summary();
    let plain = manifest_with(&[]).summary();
    assert_eq!(opted.matches(" merge bases").count(), 2);
    assert!(!plain.contains(" merge bases"));

    for (groups, reason) in [
        (
            &[(TASKS_TABLE, task_group::PRIORITY)],
            "a group that never shows a conflict",
        ),
        (
            &[(TASKS_TABLE, task_group::KIND)],
            "a group that is not a register",
        ),
        (
            &[(TableId(u16::MAX), task_group::TITLE)],
            "a table the manifest lacks",
        ),
    ] as [(&'static [(TableId, GroupId)], &str); 3]
    {
        let error = manifest_with(groups).validate().unwrap_err().to_string();
        assert!(error.contains("keeps merge bases"), "{reason}: {error}");
    }
}
