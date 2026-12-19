//! Project-level Notes history: a version of each project at the end of every checkpoint
//! period of the history window in which the project gained pages, taken through the Notes
//! history writes. The first version of a project is its baseline, the later ones are the
//! checkpoints an editing session leaves.
//!
//! The history writes give each version a random id and the wall-clock time. Until every
//! period is taken the versions keep the wall clock, which keeps the domain's latest-version
//! order and its retention pruning as they are while seeding. [`ProjectHistory::finish`] then
//! gives them seeded ids and their period's end as their time.

use super::super::Seed;
use super::super::rng::stamp;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashSet};

/// Days between two project history checkpoints.
pub(super) const CHECKPOINT_DAYS: i64 = 30;
/// The reason a scheduled project checkpoint records.
const CHECKPOINT_REASON: &str = "checkpoint";

/// The page whose change a project's next version answers for.
struct ChangedPage {
    page_id: String,
    title: String,
}

/// A version the history writes created, with the time and summary it is given.
struct TakenVersion {
    id: String,
    at: DateTime<Utc>,
    summary: Option<String>,
}

/// Projects changed since the last checkpoint, and the versions taken so far.
#[derive(Default)]
pub(super) struct ProjectHistory {
    changed: BTreeMap<String, ChangedPage>,
    taken: Vec<TakenVersion>,
    seen: HashSet<String>,
}

impl ProjectHistory {
    /// Notes that `page_id` changed `project_id` since the last checkpoint.
    pub(super) fn record(&mut self, project_id: &str, page_id: &str, title: &str) {
        self.changed.insert(
            project_id.to_string(),
            ChangedPage {
                page_id: page_id.to_string(),
                title: title.to_string(),
            },
        );
    }

    pub(super) fn has_changes(&self) -> bool {
        !self.changed.is_empty()
    }

    /// Takes a version of every changed project, as of `at`. The history writes open their own
    /// transactions on the pool's single connection, so the caller holds none.
    pub(super) async fn checkpoint(
        &mut self,
        seed: &Seed<'_>,
        at: DateTime<Utc>,
    ) -> Result<(), String> {
        for (project_id, page) in std::mem::take(&mut self.changed) {
            let has_version: bool = sqlx::query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM notes_project_history_versions WHERE project_id = ?
                 )",
            )
            .bind(&project_id)
            .fetch_one(seed.pool)
            .await
            .map_err(|e| format!("check Notes project history: {e}"))?;
            if has_version {
                ganbaru_notes::create_safety_checkpoint_for_page(
                    seed.pool,
                    &page.page_id,
                    CHECKPOINT_REASON,
                )
                .await?;
            } else {
                ganbaru_notes::ensure_project_baseline_for_mutation(seed.pool, &project_id).await?;
            }
            let latest: Option<String> = sqlx::query_scalar(
                "SELECT id FROM notes_project_history_versions WHERE project_id = ?
                 ORDER BY created_time DESC, id DESC LIMIT 1",
            )
            .bind(&project_id)
            .fetch_optional(seed.pool)
            .await
            .map_err(|e| format!("read the latest Notes project version: {e}"))?;
            if let Some(id) = latest
                && self.seen.insert(id.clone())
            {
                self.taken.push(TakenVersion {
                    id,
                    at,
                    summary: has_version.then_some(page.title),
                });
            }
        }
        Ok(())
    }

    /// Gives every version a seeded id, its period's end as its time, and the changed page's
    /// title as the summary of a checkpoint; the bundle and asset pins follow the id.
    pub(super) async fn finish(self, seed: &Seed<'_>) -> Result<(), String> {
        let mut rng = seed.rng("project-history");
        let mut tx = seed.pool.begin().await.map_err(|e| e.to_string())?;
        sqlx::query("PRAGMA defer_foreign_keys = ON")
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("defer Notes project history keys: {e}"))?;
        for version in &self.taken {
            let id = rng.uuid();
            sqlx::query(
                "UPDATE notes_project_history_versions
                 SET id = ?1, created_time = ?2,
                     changed_note_summary = COALESCE(?3, changed_note_summary)
                 WHERE id = ?4",
            )
            .bind(&id)
            .bind(stamp(version.at))
            .bind(version.summary.as_deref())
            .bind(&version.id)
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("restamp a Notes project version: {e}"))?;
            for table in [
                "notes_project_history_bundle_references",
                "notes_project_history_asset_pins",
            ] {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {table} SET version_id = ?1 WHERE version_id = ?2"
                )))
                .bind(&id)
                .bind(&version.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| format!("move {table} to a seeded version id: {e}"))?;
            }
        }
        tx.commit().await.map_err(|e| e.to_string())
    }
}
