//! Projects command adapters. Persistence, guarded writes, structure, tasks, history,
//! dependency cascades, reordering, scheduling, icon files, and validation live in
//! `ganbaru-projects`; these commands authorize the active vault before calling it.

pub(crate) mod agents;
pub(crate) mod authority_changes;
pub(crate) mod conflicts;
pub(crate) mod custom_fields;
pub(crate) mod dependency_cascade;
pub(crate) mod emojis;
pub(crate) mod icons;
pub(crate) mod preferences;
pub(crate) mod project_commands;
pub(crate) mod relationship_commands;
pub(crate) mod reorder;
pub(crate) mod structure_commands;
pub(crate) mod task_agents;
pub(crate) mod task_bulk;
pub(crate) mod task_commands;
pub(crate) mod task_copy;
pub(crate) mod views;
pub(crate) mod workspace;
