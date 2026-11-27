//! The rows a Projects command writes, for the guard that checks a person's access in a shared
//! project before the command runs. Each [`SharedWrite`] names the table whose write rule the
//! change needs and the existing row whose home decides the space: the written row itself, or
//! the row a new one is created under.

use ganbaru_sync::manifest::vault::projects::{
    CHECKLIST_TABLE, DEPENDENCIES_TABLE, FIELDS_TABLE, OPTIONS_TABLE, PRIORITIES_TABLE,
    PROJECTS_TABLE, SECTIONS_TABLE, STATUSES_TABLE, TAG_LINKS_TABLE, TAGS_TABLE, TASKS_TABLE,
    VALUES_TABLE, VIEWS_TABLE,
};
use ganbaru_sync_contracts::TableId;

use crate::conflicts::{ProjectsConflictResolution, ProjectsConflictTarget};
use crate::{
    ProjectChecklistItemCreate, ProjectChecklistItemUpdate, ProjectCustomFieldCreate,
    ProjectCustomFieldOptionCreate, ProjectCustomFieldOptionUpdate, ProjectCustomFieldUpdate,
    ProjectCustomFieldValueUpdate, ProjectPriorityCreate, ProjectPriorityUpdate,
    ProjectSectionCreate, ProjectSectionUpdate, ProjectStatusCreate, ProjectStatusUpdate,
    ProjectTagCreate, ProjectTagUpdate, ProjectTaskCreate, ProjectTaskDependencyCreate,
    ProjectTaskTagLinkCreate, ProjectTaskUpdate, ProjectUpdate, ProjectViewCreate,
    ProjectViewRename, ProjectViewReorder,
};

/// One change a command makes: a row of `table`, judged where row `key` of `home` lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedWrite {
    /// The table whose write rule the change needs.
    pub table: TableId,
    /// The table of the row whose home decides the space.
    pub home: TableId,
    /// The key of that row.
    pub key: String,
}

impl SharedWrite {
    /// A change to row `key` of `table`.
    pub fn row(table: TableId, key: &str) -> Self {
        Self::under(table, table, key)
    }

    /// A change to a row of `table` created or kept under row `key` of `home`.
    pub fn under(table: TableId, home: TableId, key: &str) -> Self {
        Self {
            table,
            home,
            key: key.trim().to_string(),
        }
    }
}

/// A command request whose writes a shared project judges.
pub trait SharedWrites {
    /// The changes the request makes.
    fn shared_writes(&self) -> Vec<SharedWrite>;

    /// Whether the request carries a value a shared project holds only empty, as it stays
    /// personal: a Focus playlist, work environment, or blocker rule reference on the project,
    /// or a date reminder on a task.
    fn carries_personal_values(&self) -> bool {
        false
    }
}

impl SharedWrites for ProjectUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(PROJECTS_TABLE, &self.id)]
    }

    fn carries_personal_values(&self) -> bool {
        [
            &self.focus_playlist_id,
            &self.break_playlist_id,
            &self.work_environment_id,
            &self.blocker_ruleset_id,
        ]
        .into_iter()
        .any(|value| value.as_deref().is_some_and(|id| !id.is_empty()))
    }
}

impl SharedWrites for ProjectTaskCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            TASKS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectTaskUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(TASKS_TABLE, &self.id)]
    }

    fn carries_personal_values(&self) -> bool {
        self.start_reminder_minutes.is_some() || self.due_reminder_minutes.is_some()
    }
}

impl SharedWrites for ProjectChecklistItemCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            CHECKLIST_TABLE,
            TASKS_TABLE,
            &self.task_id,
        )]
    }
}

impl SharedWrites for ProjectChecklistItemUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(CHECKLIST_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectSectionCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            SECTIONS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectSectionUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(SECTIONS_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectStatusCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            STATUSES_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectStatusUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(STATUSES_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectPriorityCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            PRIORITIES_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectPriorityUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            PRIORITIES_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectTagCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            TAGS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectTagUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(TAGS_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectCustomFieldCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            FIELDS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectCustomFieldUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(FIELDS_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectCustomFieldOptionCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            OPTIONS_TABLE,
            FIELDS_TABLE,
            &self.field_id,
        )]
    }
}

impl SharedWrites for ProjectCustomFieldOptionUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(OPTIONS_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectCustomFieldValueUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(VALUES_TABLE, TASKS_TABLE, &self.task_id)]
    }
}

impl SharedWrites for ProjectTaskDependencyCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            DEPENDENCIES_TABLE,
            TASKS_TABLE,
            &self.blocking_task_id,
        )]
    }
}

impl SharedWrites for ProjectTaskTagLinkCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            TAG_LINKS_TABLE,
            TASKS_TABLE,
            &self.task_id,
        )]
    }
}

impl SharedWrites for ProjectViewCreate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            VIEWS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectViewRename {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(VIEWS_TABLE, &self.id)]
    }
}

impl SharedWrites for ProjectViewReorder {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::under(
            VIEWS_TABLE,
            PROJECTS_TABLE,
            &self.project_id,
        )]
    }
}

impl SharedWrites for ProjectsConflictResolution {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        match self {
            Self::Field { target, id, .. } => {
                let table = match target {
                    ProjectsConflictTarget::Project => PROJECTS_TABLE,
                    ProjectsConflictTarget::Task => TASKS_TABLE,
                    ProjectsConflictTarget::ChecklistItem => CHECKLIST_TABLE,
                };
                vec![SharedWrite::row(table, id)]
            }
            Self::Dependency {
                blocking_task_id, ..
            } => vec![SharedWrite::under(
                DEPENDENCIES_TABLE,
                TASKS_TABLE,
                blocking_task_id,
            )],
        }
    }
}
