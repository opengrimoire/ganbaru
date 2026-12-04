//! Projects domain independent of Tauri and the WebView: groups, projects, sections, statuses,
//! priorities, tags, tasks, checklists, custom fields, relationships, task history, task date reminders, reviewed
//! dependency cascades, reordering, project views, workspace reads, and Calendar scheduling rows.
//!
//! Callers supply an authorized vault pool. Project creation also creates the managed working
//! folder under the supplied vault root, and [`managed_folders`] decides where this vault keeps
//! each managed folder.

pub mod agents;
pub mod conflicts;
pub mod conversion;
pub mod custom_fields;
mod defaults;
pub mod dependency_cascade;
mod dependency_cascade_graph;
mod dependency_cascade_plan;
pub mod emojis;
mod history;
pub mod icons;
pub mod keys;
pub mod lifecycle;
pub mod managed_folders;
mod models;
mod mutations;
mod number;
mod order;
pub mod person;
mod placement;
pub mod preferences;
pub mod project_commands;
pub mod recovery;
pub mod relationship_commands;
pub mod reorder;
mod routine;
pub mod scheduling;
pub mod shared_writes;
pub mod shells;
mod space;
pub mod structure_commands;
pub mod task_bulk;
pub mod task_commands;
mod task_completion;
pub mod task_copy;
pub mod task_people;
pub mod task_reminders;
pub mod task_summaries;
mod task_views;
pub mod validation;
pub mod views;
pub mod workspace;

pub use models::*;
pub use number::{FixedPointNumber, NUMBER_DECIMAL_PLACES};
pub use order::OrderPlacement;
#[cfg(test)]
use routine::BUILT_IN_ROUTINE_PROJECTS;
#[cfg(test)]
use routine::ROUTINE_GROUP_ID;
pub use space::{adopt_unattributed_activity, drop_agents_outside_space, forget_event_activity};
#[cfg(test)]
use task_views::{load_task_detail, load_task_view};
#[cfg(test)]
use validation::{
    MAX_TASK_CHANGE_REASON_LENGTH, normalize_optional_date_filter, sql_like_contains_pattern,
    validate_project_update, validate_task_update,
};
#[cfg(test)]
use workspace::load_project_custom_emojis;

#[cfg(test)]
mod tests;
