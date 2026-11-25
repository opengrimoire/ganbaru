//! Purging a shared space from a device that left it: the space's rows leave the device without
//! an operation, the other spaces keep theirs, and the personal space, the anchor, and a parent
//! space are never purged.

use super::block_on;
use super::projects::{PROJECT, project_sql, task_sql};
use super::replica::{ANCHOR_DEVICE_ID, Replica};
use super::seal_firewall::{NOTE_SQL, Shared, row_space};
use crate::manifest::vault::{projects, quick_notes};
use crate::{PurgeRefusal, PurgeReport, SpaceContext, SyncError};

async fn purge(
    replica: &mut Replica,
    ctx: &SpaceContext,
    device: &str,
) -> Result<PurgeReport, PurgeRefusal> {
    replica
        .engine
        .purge_space(&mut replica.conn, ctx, device)
        .await
        .unwrap()
}

#[test]
fn a_purge_deletes_the_rows_the_space_homes_without_capturing_them() {
    block_on(async {
        let mut replica = Replica::new(0, 653).await;
        let mut shared = Shared::found(&mut replica, PROJECT, 81).await;
        shared.root(&mut replica, PROJECT, "active").await;
        replica
            .exec(&format!(
                "{NOTE_SQL}{}{}",
                project_sql(),
                task_sql("task-a", "Write", 1)
            ))
            .await;
        replica.seal().await.unwrap();
        let sealed = shared.seal(&mut replica).await;
        assert!(sealed.sealed_ops >= 1, "{sealed:?}");
        let personal = replica.ctx.clone();
        let personal_ops_sql = format!(
            "SELECT COUNT(*) FROM sync_ops WHERE space_id = x'{}'",
            hex(personal.space.as_bytes())
        );
        let personal_ops = replica.count(&personal_ops_sql).await;
        let device = replica.device_id.clone();

        assert_eq!(
            purge(&mut replica, &personal, &device).await,
            Err(PurgeRefusal::Personal)
        );
        assert_eq!(
            purge(&mut replica, &shared.ctx, ANCHOR_DEVICE_ID).await,
            Err(PurgeRefusal::Anchor)
        );
        let homed = replica
            .count(&format!(
                "SELECT COUNT(*) FROM sync_rows WHERE space_id = x'{}'",
                hex(shared.ctx.space.as_bytes())
            ))
            .await;
        assert!(homed >= 2, "{homed}");

        let report = purge(&mut replica, &shared.ctx, &device).await.unwrap();
        assert_eq!(usize::try_from(homed).unwrap(), report.rows);
        assert_eq!(report.unknown_table_rows, 0);
        assert_eq!(
            replica
                .count(&format!(
                    "SELECT COUNT(*) FROM projects WHERE id = '{PROJECT}'"
                ))
                .await,
            0
        );
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM project_tasks WHERE id = 'task-a'")
                .await,
            0
        );
        assert_eq!(
            row_space(&mut replica, projects::TASKS_TABLE, "task-a").await,
            None
        );
        // The personal space keeps its rows and records nothing of the purge.
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM quick_notes WHERE id = 'note-1'")
                .await,
            1
        );
        assert_eq!(
            row_space(&mut replica, quick_notes::NOTES_TABLE, "note-1").await,
            Some(personal.space)
        );
        assert_eq!(replica.count("SELECT COUNT(*) FROM sync_capture").await, 0);
        for table in [
            "sync_spaces",
            "sync_writers",
            "sync_scopes",
            "sync_auth_envelopes",
        ] {
            assert_eq!(
                replica
                    .count(&format!(
                        "SELECT COUNT(*) FROM {table} WHERE space_id = x'{}'",
                        hex(shared.ctx.space.as_bytes())
                    ))
                    .await,
                0,
                "{table}"
            );
        }
        assert_eq!(replica.count(&personal_ops_sql).await, personal_ops);
        assert!(matches!(
            replica
                .engine
                .purge_space(&mut replica.conn, &shared.ctx, &device)
                .await,
            Err(SyncError::UnknownSpace)
        ));
    });
}

#[test]
fn a_space_that_parents_another_is_purged_only_after_its_child() {
    block_on(async {
        let mut replica = Replica::new(0, 654).await;
        let shared = Shared::found(&mut replica, PROJECT, 82).await;
        let child = Shared::found(&mut replica, "project-b", 83).await;
        replica
            .exec(&format!(
                "UPDATE sync_spaces SET parent_space_id = x'{}' WHERE space_id = x'{}'",
                hex(shared.ctx.space.as_bytes()),
                hex(child.ctx.space.as_bytes())
            ))
            .await;
        let device = replica.device_id.clone();
        assert_eq!(
            purge(&mut replica, &shared.ctx, &device).await,
            Err(PurgeRefusal::HasChildren)
        );
        purge(&mut replica, &child.ctx, &device).await.unwrap();
        purge(&mut replica, &shared.ctx, &device).await.unwrap();
    });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
