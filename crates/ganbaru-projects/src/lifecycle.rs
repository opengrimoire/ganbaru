//! Visibility lifecycle shared by projects and sections: active, hidden, or archived, with one
//! guarded transition per row kind.

use serde::Deserialize;
use sqlx::{AssertSqlSafe, SqlitePool};

use super::models::ProjectsMutationRows;
use super::mutations::{project_mutation, section_mutation};
use super::placement::{PROJECT_ROW_SELECT, set_hidden};
use super::validation::require_non_empty;

/// Where a project or section sits in its visibility lifecycle.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Lifecycle {
    Active,
    Hidden,
    Archived,
}

impl Lifecycle {
    /// The persisted name, as sections store it and projects present it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Hidden => "hidden",
            Self::Archived => "archived",
        }
    }

    /// Moves to `next`. Every state reaches every other one, and staying put is refused so a
    /// caller that lost track of the current state learns it instead of rewriting the row.
    pub fn transition(self, next: Self) -> Result<Self, String> {
        if self == next {
            return Err(format!("already {}", self.as_str()));
        }
        Ok(next)
    }
}

/// A requested project lifecycle move, refused when the project no longer has `expected`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectLifecycleChange {
    pub project_id: String,
    pub expected: Lifecycle,
    pub next: Lifecycle,
}

/// Moves a project to `change.next`, guarded on the state the caller last read. Archiving is shared with everyone
/// who has the project; hiding is the caller's own and never reaches anyone else. Hiding never touches the shared status, so
/// hiding an archived project leaves it archived for everyone.
pub async fn set_project_lifecycle(
    pool: &SqlitePool,
    change: ProjectLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&change.project_id, "project_id")?;
    let next = change.expected.transition(change.next)?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|e| format!("begin project status update: {e}"))?;
    let current: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT status FROM ({}) WHERE id = ?",
        PROJECT_ROW_SELECT
    )))
    .bind(&change.project_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| format!("load project status: {e}"))?;
    match current.as_deref() {
        None => return Err("project not found".to_string()),
        Some(status) if status != change.expected.as_str() => {
            return Err("the project status changed since it was read".to_string());
        }
        Some(_) => {}
    }
    let archived = next == Lifecycle::Archived;
    if next != Lifecycle::Hidden {
        sqlx::query(
            "UPDATE projects
             SET status = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ? AND status <> ?",
        )
        .bind(if archived { "archived" } else { "active" })
        .bind(&change.project_id)
        .bind(if archived { "archived" } else { "active" })
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("update project status: {e}"))?;
    }
    set_hidden(&mut tx, &change.project_id, next == Lifecycle::Hidden).await?;
    tx.commit()
        .await
        .map_err(|e| format!("commit project status update: {e}"))?;
    project_mutation(pool, &change.project_id).await
}

/// A requested section lifecycle move, refused when the section no longer has `expected`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionLifecycleChange {
    pub section_id: String,
    pub expected: Lifecycle,
    pub next: Lifecycle,
}

/// Moves a section to `change.next`, guarded on the state the caller last read. A section is
/// hidden while `hidden_at` is set and archived while `archived_at` is set, never both, so the
/// move stamps the time it entered a hidden or archived state and clears the other one.
pub async fn set_section_lifecycle(
    pool: &SqlitePool,
    change: SectionLifecycleChange,
) -> Result<ProjectsMutationRows, String> {
    require_non_empty(&change.section_id, "section_id")?;
    let next = change.expected.transition(change.next)?;
    let result = sqlx::query(
        "UPDATE project_sections
         SET hidden_at = CASE WHEN ?1 = 'hidden' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END,
             archived_at = CASE WHEN ?1 = 'archived' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') END,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?2
           AND CASE WHEN archived_at IS NOT NULL THEN 'archived'
                    WHEN hidden_at IS NOT NULL THEN 'hidden'
                    ELSE 'active' END = ?3",
    )
    .bind(next.as_str())
    .bind(&change.section_id)
    .bind(change.expected.as_str())
    .execute(pool)
    .await
    .map_err(|e| format!("update project section lifecycle: {e}"))?;
    if result.rows_affected() == 0 {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM project_sections WHERE id = ?)")
                .bind(&change.section_id)
                .fetch_one(pool)
                .await
                .map_err(|e| format!("load project section lifecycle: {e}"))?;
        return Err(if exists {
            "the section lifecycle changed since it was read".to_string()
        } else {
            "project section not found".to_string()
        });
    }
    section_mutation(pool, &change.section_id).await
}
