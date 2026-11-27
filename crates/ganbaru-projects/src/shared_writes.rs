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

    /// The values the request writes that a shared project holds only empty, as they stay
    /// personal: a Focus playlist, work environment, or blocker rule reference on the project,
    /// or a date reminder on a task. Empty values are left out.
    fn personal_values(&self) -> Option<PersonalValues> {
        None
    }
}

/// A value a shared project holds only empty, as a request writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonalValue {
    /// A text value, such as a playlist id.
    Text(String),
    /// An integer value, such as reminder minutes.
    Integer(i64),
}

/// The non-empty personal values a request writes into row `key` of `table`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalValues {
    /// The table of the written row.
    pub table: TableId,
    /// The key of the written row.
    pub key: String,
    /// Each written column with its value.
    pub values: Vec<(&'static str, PersonalValue)>,
}

impl PersonalValues {
    fn of(table: TableId, key: &str, values: Vec<(&'static str, PersonalValue)>) -> Option<Self> {
        (!values.is_empty()).then(|| Self {
            table,
            key: key.trim().to_string(),
            values,
        })
    }
}

impl SharedWrites for ProjectUpdate {
    fn shared_writes(&self) -> Vec<SharedWrite> {
        vec![SharedWrite::row(PROJECTS_TABLE, &self.id)]
    }

    fn personal_values(&self) -> Option<PersonalValues> {
        let values = [
            ("focus_playlist_id", &self.focus_playlist_id),
            ("break_playlist_id", &self.break_playlist_id),
            ("work_environment_id", &self.work_environment_id),
            ("blocker_ruleset_id", &self.blocker_ruleset_id),
        ]
        .into_iter()
        .filter_map(|(column, value)| {
            value
                .as_deref()
                .filter(|id| !id.is_empty())
                .map(|id| (column, PersonalValue::Text(id.to_string())))
        })
        .collect();
        PersonalValues::of(PROJECTS_TABLE, &self.id, values)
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

    fn personal_values(&self) -> Option<PersonalValues> {
        let values = [
            ("start_reminder_minutes", self.start_reminder_minutes),
            ("due_reminder_minutes", self.due_reminder_minutes),
        ]
        .into_iter()
        .filter_map(|(column, value)| {
            value.map(|minutes| (column, PersonalValue::Integer(minutes)))
        })
        .collect();
        PersonalValues::of(TASKS_TABLE, &self.id, values)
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
