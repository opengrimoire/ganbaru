use crate::number::FixedPointNumber;
use crate::order::OrderPlacement;
use crate::person::ParticipantKind;
use crate::task_people::TaskPersonRole;
use ganbaru_db::impl_sqlite_from_row;
use ganbaru_sync::domains::projects::IMAGE_UNIT;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Default, Serialize)]
pub struct ProjectsMutationRows {
    pub(crate) groups: Vec<ProjectGroupRow>,
    pub(crate) event_defaults: Vec<EventDefaultsRow>,
    pub(crate) projects: Vec<ProjectRow>,
    pub(crate) sections: Vec<ProjectSectionRow>,
    pub(crate) statuses: Vec<ProjectStatusRow>,
    pub(crate) priorities: Vec<ProjectPriorityRow>,
    pub(crate) tasks: Vec<ProjectTaskRow>,
    pub(crate) checklist_items: Vec<ProjectChecklistItemRow>,
    pub(crate) tags: Vec<ProjectTagRow>,
    pub(crate) task_tag_links: Vec<ProjectTaskTagLinkRow>,
    pub(crate) task_people: Vec<ProjectTaskPersonRow>,
    pub(crate) custom_fields: Vec<ProjectCustomFieldRow>,
    pub(crate) custom_field_options: Vec<ProjectCustomFieldOptionRow>,
    pub(crate) custom_field_values: Vec<ProjectCustomFieldValueRow>,
    pub(crate) custom_field_option_values: Vec<ProjectCustomFieldOptionValueRow>,
    pub(crate) dependencies: Vec<ProjectTaskDependencyRow>,
    pub(crate) event_links: Vec<ProjectTaskEventLinkRow>,
    pub(crate) task_change_events: Vec<ProjectTaskChangeEventRow>,
    pub(crate) view_preferences: Vec<ProjectViewPreferenceRow>,
    pub(crate) views: Vec<ProjectViewRow>,
    pub(crate) custom_emojis: Vec<ProjectCustomEmojiRow>,
    pub(crate) removals: Vec<ProjectMutationRemoval>,
    pub(crate) calendar_event_project_assignments: Vec<CalendarEventProjectAssignment>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectMutationRemoval {
    Group {
        id: String,
    },
    Project {
        id: String,
    },
    Status {
        id: String,
    },
    Priority {
        id: String,
    },
    ChecklistItem {
        id: String,
    },
    Tag {
        id: String,
    },
    TaskTagLink {
        task_id: String,
        tag_id: String,
    },
    TaskPerson {
        task_id: String,
        role: TaskPersonRole,
        participant_id: String,
    },
    CustomField {
        id: String,
    },
    CustomFieldOption {
        id: String,
    },
    CustomFieldValue {
        task_id: String,
        field_id: String,
    },
    Dependency {
        id: String,
    },
    EventLink {
        task_id: String,
        event_id: String,
    },
    CustomEmoji {
        id: String,
    },
    View {
        id: String,
    },
}

#[derive(Serialize)]
pub struct CalendarEventProjectAssignment {
    pub(crate) event_id: String,
    pub(crate) project_id: String,
}

#[derive(Serialize)]
pub struct ProjectGroupRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    /// Managed file of the image, `None` while the initials show on the color.
    pub(crate) image_path: Option<String>,
    /// Center of the shown square, in ten thousandths of the image width.
    pub(crate) image_center_x: i64,
    /// Center of the shown square, in ten thousandths of the image height.
    pub(crate) image_center_y: i64,
    /// Zoom of the shown square, in ten thousandths.
    pub(crate) image_zoom: i64,
    /// Whether the image shows instead of the initials.
    pub(crate) image_enabled: i64,
    /// Chosen icon: a Lucide name, or `emoji:` followed by an emoji.
    pub(crate) icon_name: Option<String>,
    /// Whether the icon shows instead of the initials while no image does.
    pub(crate) icon_enabled: i64,
    pub(crate) order_key: String,
    pub(crate) collapsed: i64,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectGroupRow {
    id,
    name,
    color,
    image_path,
    image_center_x,
    image_center_y,
    image_zoom,
    image_enabled,
    icon_name,
    icon_enabled,
    order_key,
    collapsed,
    created_at,
    updated_at,
});

/// Event defaults of a project group, or of events without a project under a reserved id.
#[derive(Serialize)]
pub struct EventDefaultsRow {
    pub(crate) id: String,
    pub(crate) default_event_name: Option<String>,
    pub(crate) default_event_time_mode: String,
    pub(crate) default_event_duration_minutes: Option<i64>,
    pub(crate) default_pomodoro_mode: String,
    pub(crate) default_pomodoro_preset_key: Option<String>,
    pub(crate) default_pomodoro_focus_minutes: Option<i64>,
    pub(crate) default_pomodoro_short_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_after_focus_count: Option<i64>,
    pub(crate) default_idle_settings_source: String,
    pub(crate) default_idle_pause_enabled: i64,
    pub(crate) default_idle_threshold_minutes: i64,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(EventDefaultsRow {
    id,
    default_event_name,
    default_event_time_mode,
    default_event_duration_minutes,
    default_pomodoro_mode,
    default_pomodoro_preset_key,
    default_pomodoro_focus_minutes,
    default_pomodoro_short_break_minutes,
    default_pomodoro_long_break_minutes,
    default_pomodoro_long_break_after_focus_count,
    default_idle_settings_source,
    default_idle_pause_enabled,
    default_idle_threshold_minutes,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectRow {
    pub(crate) id: String,
    /// The group the project belongs to, or `None` for a project outside every group.
    pub(crate) group_id: Option<String>,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    /// Managed file of the image, `None` while the initials show on the color.
    pub(crate) image_path: Option<String>,
    /// Center of the shown square, in ten thousandths of the image width.
    pub(crate) image_center_x: i64,
    /// Center of the shown square, in ten thousandths of the image height.
    pub(crate) image_center_y: i64,
    /// Zoom of the shown square, in ten thousandths.
    pub(crate) image_zoom: i64,
    /// Whether the image shows instead of the initials.
    pub(crate) image_enabled: i64,
    /// Chosen icon: a Lucide name, or `emoji:` followed by an emoji.
    pub(crate) icon_name: Option<String>,
    /// Whether the icon shows instead of the initials while no image does.
    pub(crate) icon_enabled: i64,
    pub(crate) order_key: String,
    /// Whether the caller has a placement row for the project; an unplaced project sorts after every placed one.
    pub(crate) placed: bool,
    pub(crate) status: String,
    pub(crate) default_event_name: Option<String>,
    pub(crate) default_event_time_mode: String,
    pub(crate) default_event_duration_minutes: Option<i64>,
    pub(crate) default_pomodoro_mode: String,
    pub(crate) default_pomodoro_preset_key: Option<String>,
    pub(crate) default_pomodoro_focus_minutes: Option<i64>,
    pub(crate) default_pomodoro_short_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_after_focus_count: Option<i64>,
    pub(crate) default_idle_settings_source: String,
    pub(crate) default_idle_pause_enabled: i64,
    pub(crate) default_idle_threshold_minutes: i64,
    pub(crate) focus_playlist_id: Option<String>,
    pub(crate) break_playlist_id: Option<String>,
    pub(crate) work_environment_id: Option<String>,
    pub(crate) blocker_ruleset_id: Option<String>,
    pub(crate) notes_default_open_mode: Option<String>,
    pub(crate) notes_history_retention_days: Option<i64>,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectRow {
    id,
    group_id,
    name,
    color,
    image_path,
    image_center_x,
    image_center_y,
    image_zoom,
    image_enabled,
    icon_name,
    icon_enabled,
    order_key,
    placed,
    status,
    default_event_name,
    default_event_time_mode,
    default_event_duration_minutes,
    default_pomodoro_mode,
    default_pomodoro_preset_key,
    default_pomodoro_focus_minutes,
    default_pomodoro_short_break_minutes,
    default_pomodoro_long_break_minutes,
    default_pomodoro_long_break_after_focus_count,
    default_idle_settings_source,
    default_idle_pause_enabled,
    default_idle_threshold_minutes,
    focus_playlist_id,
    break_playlist_id,
    work_environment_id,
    blocker_ruleset_id,
    notes_default_open_mode,
    notes_history_retention_days,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectSectionRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) order_key: String,
    pub(crate) collapsed: i64,
    pub(crate) hidden_at: Option<String>,
    pub(crate) archived_at: Option<String>,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectSectionRow {
    id,
    project_id,
    name,
    order_key,
    collapsed,
    hidden_at,
    archived_at,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectStatusRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) color: i64,
    pub(crate) order_key: String,
    pub(crate) terminal: i64,
    /// Set when the status is deleted. Deleted statuses stay readable for the tasks that still use them.
    pub(crate) deleted_at: Option<String>,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectStatusRow {
    id,
    project_id,
    name,
    category,
    color,
    order_key,
    terminal,
    deleted_at,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectPriorityRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) color: i64,
    pub(crate) order_key: String,
    /// Set when the priority is deleted. Deleted priorities stay readable for the tasks that still use them.
    pub(crate) deleted_at: Option<String>,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectPriorityRow {
    id,
    project_id,
    name,
    color,
    order_key,
    deleted_at,
    created_at,
    updated_at,
});

#[derive(Serialize, Deserialize)]
pub struct ProjectTaskRow {
    #[serde(default)]
    pub(crate) revision: i64,
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) section_id: String,
    pub(crate) status_id: String,
    pub(crate) parent_task_id: Option<String>,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) priority: String,
    pub(crate) task_type: String,
    pub(crate) section_order_key: String,
    pub(crate) status_order_key: String,
    pub(crate) estimate_minutes: Option<i64>,
    pub(crate) due_date: Option<String>,
    pub(crate) due_time: Option<String>,
    pub(crate) due_reminder_minutes: Option<i64>,
    pub(crate) start_date: Option<String>,
    pub(crate) start_time: Option<String>,
    pub(crate) start_reminder_minutes: Option<i64>,
    pub(crate) target_end_date: Option<String>,
    pub(crate) completed_at: Option<String>,
    pub(crate) archived_at: Option<String>,
    pub(crate) blocker_reason: Option<String>,
    pub(crate) milestone: i64,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}

#[derive(Serialize)]
pub struct ProjectTaskSummaryRow {
    pub(crate) revision: i64,
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) section_id: String,
    pub(crate) status_id: String,
    pub(crate) parent_task_id: Option<String>,
    pub(crate) title: String,
    pub(crate) priority: String,
    pub(crate) task_type: String,
    pub(crate) section_order_key: String,
    pub(crate) status_order_key: String,
    pub(crate) estimate_minutes: Option<i64>,
    pub(crate) due_date: Option<String>,
    pub(crate) due_time: Option<String>,
    pub(crate) start_date: Option<String>,
    pub(crate) start_time: Option<String>,
    pub(crate) target_end_date: Option<String>,
    pub(crate) completed_at: Option<String>,
    pub(crate) archived_at: Option<String>,
    pub(crate) blocker_reason_present: i64,
    pub(crate) milestone: i64,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectTaskSummaryRow {
    revision,
    id,
    project_id,
    section_id,
    status_id,
    parent_task_id,
    title,
    priority,
    task_type,
    section_order_key,
    status_order_key,
    estimate_minutes,
    due_date,
    due_time,
    start_date,
    start_time,
    target_end_date,
    completed_at,
    archived_at,
    blocker_reason_present,
    milestone,
    created_at,
    updated_at,
});
impl_sqlite_from_row!(ProjectTaskRow {
    revision,
    id,
    project_id,
    section_id,
    status_id,
    parent_task_id,
    title,
    description,
    priority,
    task_type,
    section_order_key,
    status_order_key,
    estimate_minutes,
    due_date,
    due_time,
    due_reminder_minutes,
    start_date,
    start_time,
    start_reminder_minutes,
    target_end_date,
    completed_at,
    archived_at,
    blocker_reason,
    milestone,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectChecklistItemRow {
    pub(crate) id: String,
    pub(crate) task_id: String,
    pub(crate) title: String,
    pub(crate) completed_at: Option<String>,
    pub(crate) order_key: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectChecklistItemRow {
    id,
    task_id,
    title,
    completed_at,
    order_key,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectTagRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    pub(crate) order_key: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectTagRow {
    id,
    project_id,
    name,
    color,
    order_key,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectTaskTagLinkRow {
    pub(crate) task_id: String,
    pub(crate) tag_id: String,
    pub(crate) created_at: String,
}
impl_sqlite_from_row!(ProjectTaskTagLinkRow {
    task_id,
    tag_id,
    created_at,
});

/// A participant who takes a part on a task, an assignee or a reviewer: a person by person id or
/// a Chat agent by participant id.
#[derive(Serialize)]
pub struct ProjectTaskPersonRow {
    pub(crate) task_id: String,
    /// The stored role, `assignee` or `reviewer`.
    pub(crate) role: String,
    /// Whether the participant is a person or an agent, read from the participant id's form.
    pub(crate) kind: ParticipantKind,
    pub(crate) participant_id: String,
    pub(crate) created_at: String,
}

impl<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> for ProjectTaskPersonRow {
    fn from_row(row: &'r sqlx::sqlite::SqliteRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        let participant_id: String = row.try_get("participant_id")?;
        let kind =
            ParticipantKind::of(&participant_id).ok_or_else(|| sqlx::Error::ColumnDecode {
                index: "participant_id".to_string(),
                source: "stored task participant id is neither a person id nor an agent id".into(),
            })?;
        Ok(Self {
            task_id: row.try_get("task_id")?,
            role: row.try_get("role")?,
            kind,
            participant_id,
            created_at: row.try_get("created_at")?,
        })
    }
}

#[derive(Deserialize, Serialize)]
pub struct ProjectCustomFieldRow {
    pub(crate) revision: i64,
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) field_type: String,
    pub(crate) order_key: String,
    /// Chosen `lucide:` icon; `None` shows the field type icon.
    pub(crate) icon: Option<String>,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectCustomFieldRow {
    revision,
    id,
    project_id,
    name,
    field_type,
    order_key,
    icon,
    created_at,
    updated_at,
});

#[derive(Deserialize, Serialize)]
pub struct ProjectCustomFieldOptionRow {
    pub(crate) revision: i64,
    pub(crate) id: String,
    pub(crate) field_id: String,
    pub(crate) name: String,
    pub(crate) order_key: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectCustomFieldOptionRow {
    revision,
    id,
    field_id,
    name,
    order_key,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectCustomFieldValueRow {
    pub(crate) task_id: String,
    pub(crate) field_id: String,
    pub(crate) text_value: Option<String>,
    pub(crate) number_value: Option<FixedPointNumber>,
    pub(crate) date_value: Option<String>,
    pub(crate) checkbox_value: Option<i64>,
    /// Entries of a person field, in order; empty for every other field type.
    pub(crate) person_entries: Vec<ProjectCustomFieldPersonEntry>,
    pub(crate) updated_at: String,
}
impl<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow> for ProjectCustomFieldValueRow {
    fn from_row(row: &'r sqlx::sqlite::SqliteRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;
        Ok(Self {
            task_id: row.try_get("task_id")?,
            field_id: row.try_get("field_id")?,
            text_value: row.try_get("text_value")?,
            number_value: row
                .try_get::<Option<i64>, _>("number_value")?
                .map(FixedPointNumber::from_millionths),
            date_value: row.try_get("date_value")?,
            checkbox_value: row.try_get("checkbox_value")?,
            person_entries: person_entries_from_json(&row.try_get::<String, _>("person_entries")?)?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

/// One entry of a person custom field value: a person by id, a Chat agent by participant id, or a
/// name of someone outside the project.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ProjectCustomFieldPersonEntry {
    /// A person by person id, whether or not they still hold access to the project.
    Member { person_id: String },
    /// A Chat agent by participant id, whether or not the project can still use it. Naming an
    /// agent starts nothing.
    Agent { agent_id: String },
    /// A free-text name of someone without a person id.
    Outside { name: String },
}

/// Reads the `person_entries` column: a JSON array of `[person_id, agent_id, name]` triples, in
/// order.
fn person_entries_from_json(json: &str) -> Result<Vec<ProjectCustomFieldPersonEntry>, sqlx::Error> {
    let triples: Vec<(Option<String>, Option<String>, Option<String>)> = serde_json::from_str(json)
        .map_err(|error| sqlx::Error::ColumnDecode {
            index: "person_entries".to_string(),
            source: Box::new(error),
        })?;
    triples
        .into_iter()
        .map(|triple| match triple {
            (Some(person_id), None, None) => {
                Ok(ProjectCustomFieldPersonEntry::Member { person_id })
            }
            (None, Some(agent_id), None) => Ok(ProjectCustomFieldPersonEntry::Agent { agent_id }),
            (None, None, Some(name)) => Ok(ProjectCustomFieldPersonEntry::Outside { name }),
            _ => Err(sqlx::Error::ColumnDecode {
                index: "person_entries".to_string(),
                source: "a person entry holds exactly one of a person id, an agent id, or a name"
                    .into(),
            }),
        })
        .collect()
}

/// One selected option of a select value, in selection order. Read through the value row, so an option of another
/// field is never reported.
#[derive(Serialize)]
pub struct ProjectCustomFieldOptionValueRow {
    pub(crate) task_id: String,
    pub(crate) field_id: String,
    pub(crate) option_id: String,
}
impl_sqlite_from_row!(ProjectCustomFieldOptionValueRow {
    task_id,
    field_id,
    option_id,
});

#[derive(Serialize)]
pub struct ProjectTaskDependencyRow {
    pub(crate) id: String,
    pub(crate) blocking_task_id: String,
    pub(crate) blocked_task_id: String,
    pub(crate) dependency_type: String,
    pub(crate) created_at: String,
}
impl_sqlite_from_row!(ProjectTaskDependencyRow {
    id,
    blocking_task_id,
    blocked_task_id,
    dependency_type,
    created_at,
});

#[derive(Serialize)]
pub struct ProjectTaskEventLinkRow {
    pub(crate) task_id: String,
    pub(crate) event_id: String,
    pub(crate) link_kind: String,
    pub(crate) created_at: String,
}
impl_sqlite_from_row!(ProjectTaskEventLinkRow {
    task_id,
    event_id,
    link_kind,
    created_at,
});

#[derive(Serialize, Deserialize)]
pub struct ProjectTaskChangeEventRow {
    pub(crate) id: String,
    pub(crate) task_id: String,
    pub(crate) event_type: String,
    pub(crate) field_name: Option<String>,
    pub(crate) old_value: Option<String>,
    pub(crate) new_value: Option<String>,
    pub(crate) reason: Option<String>,
    pub(crate) actor_person_id: Option<String>,
    pub(crate) occurred_at: String,
}
impl_sqlite_from_row!(ProjectTaskChangeEventRow {
    id,
    task_id,
    event_type,
    field_name,
    old_value,
    new_value,
    reason,
    actor_person_id,
    occurred_at,
});

/// One view in a project's sidebar. A `None` name shows the localized label of the view type.
#[derive(Serialize)]
pub struct ProjectViewRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) view_type: String,
    pub(crate) name: Option<String>,
    pub(crate) order_key: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectViewRow {
    id,
    project_id,
    view_type,
    name,
    order_key,
    created_at,
    updated_at,
});

/// A preference of one view, reported with the project that owns the view.
#[derive(Serialize)]
pub struct ProjectViewPreferenceRow {
    pub(crate) project_id: String,
    pub(crate) view_id: String,
    pub(crate) preference_key: String,
    pub(crate) preference_value: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectViewPreferenceRow {
    project_id,
    view_id,
    preference_key,
    preference_value,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectCustomEmojiRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) asset_path: String,
    pub(crate) order_key: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}
impl_sqlite_from_row!(ProjectCustomEmojiRow {
    id,
    name,
    asset_path,
    order_key,
    created_at,
    updated_at,
});

#[derive(Serialize)]
pub struct ProjectLinkableEventTask {
    pub(crate) task_id: String,
    pub(crate) title: String,
    pub(crate) archived_at: Option<String>,
}

#[derive(Serialize)]
pub struct ProjectLinkableEvent {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) title: String,
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    pub(crate) timezone: String,
    pub(crate) calendar_id: String,
    pub(crate) color: Option<i64>,
    pub(crate) all_day: i64,
    pub(crate) status: String,
    pub(crate) linked_tasks: Vec<ProjectLinkableEventTask>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectLinkableEventSearch {
    pub(crate) project_id: String,
    pub(crate) task_id: Option<String>,
    pub(crate) query: Option<String>,
    pub(crate) start_date: Option<String>,
    pub(crate) end_date: Option<String>,
    pub(crate) limit: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct ProjectLinkableEventRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) title: String,
    pub(crate) start_time: String,
    pub(crate) end_time: String,
    pub(crate) timezone: String,
    pub(crate) calendar_id: String,
    pub(crate) color: Option<i64>,
    pub(crate) all_day: i64,
    pub(crate) status: String,
}
impl_sqlite_from_row!(ProjectLinkableEventRow {
    id,
    project_id,
    title,
    start_time,
    end_time,
    timezone,
    calendar_id,
    color,
    all_day,
    status,
});

pub(crate) struct ProjectLinkableEventTaskRow {
    pub(crate) event_id: String,
    pub(crate) task_id: String,
    pub(crate) title: String,
    pub(crate) archived_at: Option<String>,
}
impl_sqlite_from_row!(ProjectLinkableEventTaskRow {
    event_id,
    task_id,
    title,
    archived_at,
});

#[derive(Serialize)]
pub struct ProjectsSnapshot {
    pub(crate) groups: Vec<ProjectGroupRow>,
    pub(crate) event_defaults: Vec<EventDefaultsRow>,
    pub(crate) projects: Vec<ProjectRow>,
    pub(crate) sections: Vec<ProjectSectionRow>,
    pub(crate) statuses: Vec<ProjectStatusRow>,
    pub(crate) priorities: Vec<ProjectPriorityRow>,
    pub(crate) tasks: Vec<ProjectTaskRow>,
    pub(crate) checklist_items: Vec<ProjectChecklistItemRow>,
    pub(crate) tags: Vec<ProjectTagRow>,
    pub(crate) task_tag_links: Vec<ProjectTaskTagLinkRow>,
    pub(crate) task_people: Vec<ProjectTaskPersonRow>,
    pub(crate) custom_fields: Vec<ProjectCustomFieldRow>,
    pub(crate) custom_field_options: Vec<ProjectCustomFieldOptionRow>,
    pub(crate) custom_field_values: Vec<ProjectCustomFieldValueRow>,
    pub(crate) custom_field_option_values: Vec<ProjectCustomFieldOptionValueRow>,
    pub(crate) dependencies: Vec<ProjectTaskDependencyRow>,
    pub(crate) event_links: Vec<ProjectTaskEventLinkRow>,
    pub(crate) task_change_events: Vec<ProjectTaskChangeEventRow>,
    pub(crate) view_preferences: Vec<ProjectViewPreferenceRow>,
    pub(crate) views: Vec<ProjectViewRow>,
    pub(crate) custom_emojis: Vec<ProjectCustomEmojiRow>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectViewId {
    List,
    Kanban,
    Calendar,
    Gantt,
    Dashboard,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskCustomFieldFilterRequest {
    pub(crate) field_id: String,
    pub(crate) mode: String,
    pub(crate) checked: Option<bool>,
    pub(crate) option_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskViewRequest {
    pub(crate) project_id: String,
    pub(crate) view: ProjectViewId,
    pub(crate) page_size: i64,
    pub(crate) cursor: Option<String>,
    pub(crate) column_cursors: HashMap<String, String>,
    pub(crate) show_archived: bool,
    pub(crate) visible_section_ids: Vec<String>,
    pub(crate) search: String,
    pub(crate) status_filter: String,
    pub(crate) section_filter: String,
    pub(crate) priority_filter: String,
    pub(crate) due_filter: String,
    pub(crate) due_range_start: String,
    pub(crate) due_range_end: String,
    pub(crate) today: String,
    pub(crate) week_end: String,
    /// Minutes the viewer's local time is ahead of UTC, so the dashboard counts timestamps on local dates.
    #[serde(default)]
    pub(crate) utc_offset_minutes: i32,
    pub(crate) schedule_filter: String,
    pub(crate) dependency_filter: String,
    pub(crate) tag_filter: String,
    pub(crate) custom_field_filters: Vec<ProjectTaskCustomFieldFilterRequest>,
    pub(crate) sort_mode: String,
    pub(crate) sort_direction: String,
    pub(crate) candidate_event_ids: Vec<String>,
    /// Dashboard cross-filters; other views ignore them.
    #[serde(default)]
    pub(crate) dashboard_slices: ProjectDashboardSlices,
}

#[derive(Serialize)]
pub struct ProjectTaskColumnCount {
    pub(crate) status_id: String,
    pub(crate) count: i64,
    pub(crate) next_cursor: Option<String>,
}

/// Values the dashboard narrows its tasks to on top of the view's filters, one per dimension, so selecting a bar or
/// a status cross-filters every other figure. They live only while the dashboard is open and never join a saved query.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectDashboardSlices {
    pub(crate) status_id: Option<String>,
    pub(crate) priority: Option<String>,
    /// A person id, or an empty string for tasks nobody is assigned to.
    pub(crate) assignee: Option<String>,
    /// A tag id, or an empty string for tasks without tags.
    pub(crate) tag_id: Option<String>,
    pub(crate) task_type: Option<String>,
}

/// A property the dashboard breaks tasks down by and can slice them on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectDashboardDimension {
    Status,
    Priority,
    Assignee,
    Tag,
    Type,
}

/// What the project dashboard shows for the tasks a view's filters and the dashboard's slices match: counts over the
/// complete result, breakdowns by dimension, bounded task lists whose rows the page carries, and the history of work.
#[derive(Default, Serialize)]
pub struct ProjectDashboardTaskAggregates {
    pub(crate) total: i64,
    pub(crate) completed: i64,
    pub(crate) open_estimate_minutes: i64,
    /// Open tasks that are blocked by their status, a blocker reason, or a dependency.
    pub(crate) blocked: i64,
    /// Open tasks due before today.
    pub(crate) overdue: i64,
    /// Open tasks due from today through the request's week end.
    pub(crate) due_this_week: i64,
    /// Open tasks with a due date and no scheduled Calendar event.
    pub(crate) unscheduled_due: i64,
    pub(crate) missing_estimate: i64,
    /// Open tasks nobody is assigned to.
    pub(crate) unassigned: i64,
    /// Open tasks in progress whose status has not changed for the stall threshold.
    pub(crate) stalled: i64,
    /// Open, completed, and overdue tasks per value of each dimension; a dimension's rows ignore its own slice.
    pub(crate) breakdowns: Vec<ProjectDashboardBreakdownRow>,
    /// Overdue tasks, the most recently due first.
    pub(crate) overdue_task_ids: Vec<String>,
    /// Blocked open tasks, the most recently updated first.
    pub(crate) blocked_task_ids: Vec<String>,
    /// Stalled tasks, the longest unchanged first.
    pub(crate) stalled_task_ids: Vec<String>,
    /// Open tasks due without a scheduled Calendar event, the soonest due first.
    pub(crate) unscheduled_task_ids: Vec<String>,
    /// Open tasks due per local date over the due calendar window, only for dates with any.
    pub(crate) due_days: Vec<ProjectDashboardDueDay>,
    /// Open tasks due within the due calendar window, the soonest first.
    pub(crate) due_task_ids: Vec<String>,
    /// Tasks created and completed per local date over the whole history, only for dates with any.
    pub(crate) daily_flow: Vec<ProjectDashboardDailyFlow>,
    /// How long recently completed tasks took from creation to completion, the most recent first.
    pub(crate) lead_times: Vec<ProjectDashboardLeadTime>,
}

/// Open, completed, and overdue tasks with one value of a dimension.
#[derive(Serialize)]
pub struct ProjectDashboardBreakdownRow {
    pub(crate) dimension: ProjectDashboardDimension,
    /// The value: a status, person, or tag id, a priority, or a task type; empty for no assignee or no tag.
    pub(crate) key: String,
    pub(crate) open: i64,
    pub(crate) completed: i64,
    pub(crate) overdue: i64,
    pub(crate) open_estimate_minutes: i64,
}

/// Open tasks due on one local date.
#[derive(Serialize, sqlx::FromRow)]
pub struct ProjectDashboardDueDay {
    pub(crate) date: String,
    pub(crate) open: i64,
    pub(crate) milestones: i64,
}

/// Tasks created and completed on one local date.
#[derive(Serialize, sqlx::FromRow)]
pub struct ProjectDashboardDailyFlow {
    pub(crate) date: String,
    pub(crate) created: i64,
    pub(crate) completed: i64,
}

/// Time from creation to completion of one completed task.
#[derive(Serialize, sqlx::FromRow)]
pub struct ProjectDashboardLeadTime {
    pub(crate) task_id: String,
    pub(crate) completed_date: String,
    pub(crate) days: f64,
}

#[derive(Serialize)]
pub struct ProjectTaskViewPage {
    pub(crate) project_id: String,
    pub(crate) view: ProjectViewId,
    pub(crate) tasks: Vec<ProjectTaskSummaryRow>,
    pub(crate) total_count: i64,
    pub(crate) matched_count: i64,
    pub(crate) archived_count: i64,
    pub(crate) next_cursor: Option<String>,
    pub(crate) column_counts: Vec<ProjectTaskColumnCount>,
    pub(crate) aggregates: Option<ProjectDashboardTaskAggregates>,
    pub(crate) column_calculations: Vec<ProjectTaskColumnCalculations>,
    pub(crate) matched_event_ids: Vec<String>,
    pub(crate) task_tag_links: Vec<ProjectTaskTagLinkRow>,
    pub(crate) task_people: Vec<ProjectTaskPersonRow>,
    pub(crate) custom_field_values: Vec<ProjectCustomFieldValueRow>,
    pub(crate) custom_field_option_values: Vec<ProjectCustomFieldOptionValueRow>,
    pub(crate) dependencies: Vec<ProjectTaskDependencyRow>,
    pub(crate) event_links: Vec<ProjectTaskEventLinkRow>,
    pub(crate) tags: Vec<ProjectTagRow>,
    pub(crate) custom_fields: Vec<ProjectCustomFieldRow>,
    pub(crate) custom_field_options: Vec<ProjectCustomFieldOptionRow>,
}

/// Property reductions over the complete matched task set, excluding pagination and parent context.
#[derive(Serialize)]
pub struct ProjectTaskColumnCalculations {
    pub(crate) column: String,
    pub(crate) total: i64,
    pub(crate) filled: i64,
    pub(crate) sum: Option<f64>,
    pub(crate) average: Option<f64>,
    pub(crate) minimum: Option<f64>,
    pub(crate) maximum: Option<f64>,
}

#[derive(Serialize)]
pub struct ProjectTaskDetailData {
    pub(crate) task: ProjectTaskRow,
    pub(crate) related_tasks: Vec<ProjectTaskSummaryRow>,
    pub(crate) checklist_items: Vec<ProjectChecklistItemRow>,
    pub(crate) tags: Vec<ProjectTagRow>,
    pub(crate) task_tag_links: Vec<ProjectTaskTagLinkRow>,
    pub(crate) task_people: Vec<ProjectTaskPersonRow>,
    pub(crate) custom_fields: Vec<ProjectCustomFieldRow>,
    pub(crate) custom_field_options: Vec<ProjectCustomFieldOptionRow>,
    pub(crate) custom_field_values: Vec<ProjectCustomFieldValueRow>,
    pub(crate) custom_field_option_values: Vec<ProjectCustomFieldOptionValueRow>,
    pub(crate) dependencies: Vec<ProjectTaskDependencyRow>,
    pub(crate) event_links: Vec<ProjectTaskEventLinkRow>,
    pub(crate) task_change_events: Vec<ProjectTaskChangeEventRow>,
}

#[derive(Serialize)]
pub struct ProjectsWorkspaceSnapshot {
    pub(crate) resolved_project_id: Option<String>,
    pub(crate) snapshot: ProjectsSnapshot,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectOptionalDataKind {
    Relationships,
    CustomFields,
    History,
    Checklist,
    ViewPreferences,
    CustomEmojis,
}

#[derive(Serialize)]
pub struct ProjectsOptionalData {
    pub(crate) kind: ProjectOptionalDataKind,
    pub(crate) project_id: Option<String>,
    pub(crate) checklist_items: Vec<ProjectChecklistItemRow>,
    pub(crate) tags: Vec<ProjectTagRow>,
    pub(crate) task_tag_links: Vec<ProjectTaskTagLinkRow>,
    pub(crate) task_people: Vec<ProjectTaskPersonRow>,
    pub(crate) custom_fields: Vec<ProjectCustomFieldRow>,
    pub(crate) custom_field_options: Vec<ProjectCustomFieldOptionRow>,
    pub(crate) custom_field_values: Vec<ProjectCustomFieldValueRow>,
    pub(crate) custom_field_option_values: Vec<ProjectCustomFieldOptionValueRow>,
    pub(crate) dependencies: Vec<ProjectTaskDependencyRow>,
    pub(crate) event_links: Vec<ProjectTaskEventLinkRow>,
    pub(crate) task_change_events: Vec<ProjectTaskChangeEventRow>,
    pub(crate) view_preferences: Vec<ProjectViewPreferenceRow>,
    pub(crate) custom_emojis: Vec<ProjectCustomEmojiRow>,
}

/// The image of a project or group and the square shown from it. Without one, the project or group shows its icon or its
/// initials on its color.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectImage {
    /// Managed file of the image, `None` for no image.
    pub(crate) path: Option<String>,
    /// Center of the shown square, in ten thousandths of the image width.
    pub(crate) center_x: i64,
    /// Center of the shown square, in ten thousandths of the image height.
    pub(crate) center_y: i64,
    /// Zoom of the shown square, in ten thousandths; one fills the square with the image.
    pub(crate) zoom: i64,
    /// Whether the image shows instead of the initials.
    pub(crate) enabled: bool,
}

/// No image, with the crop an image starts from.
impl Default for ProjectImage {
    fn default() -> Self {
        Self {
            path: None,
            center_x: IMAGE_UNIT / 2,
            center_y: IMAGE_UNIT / 2,
            zoom: IMAGE_UNIT,
            enabled: true,
        }
    }
}

/// The icon a project or group can show on its color instead of its initials. A shown image wins over it.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPictureIcon {
    /// A Lucide name, or `emoji:` followed by an emoji; `None` for none.
    pub(crate) name: Option<String>,
    /// Whether the icon shows instead of the initials.
    pub(crate) enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGroupCreate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    #[serde(default)]
    pub(crate) image: ProjectImage,
    #[serde(default)]
    pub(crate) icon: ProjectPictureIcon,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGroupUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    pub(crate) image: ProjectImage,
    pub(crate) icon: ProjectPictureIcon,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
    pub(crate) collapsed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCreate {
    pub(crate) id: String,
    /// The group of the new project, or `None` to create it outside every group.
    pub(crate) group_id: Option<String>,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    #[serde(default)]
    pub(crate) image: ProjectImage,
    #[serde(default)]
    pub(crate) icon: ProjectPictureIcon,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
    pub(crate) default_event_name: Option<String>,
    pub(crate) default_event_time_mode: String,
    pub(crate) default_event_duration_minutes: Option<i64>,
    pub(crate) default_pomodoro_mode: String,
    pub(crate) default_pomodoro_preset_key: Option<String>,
    pub(crate) default_pomodoro_focus_minutes: Option<i64>,
    pub(crate) default_pomodoro_short_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_after_focus_count: Option<i64>,
    pub(crate) default_idle_settings_source: String,
    pub(crate) default_idle_pause_enabled: bool,
    pub(crate) default_idle_threshold_minutes: i64,
}

/// New event defaults of a project group, or of events without a project when no group is named.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventDefaultsSave {
    pub(crate) group_id: Option<String>,
    pub(crate) default_event_name: Option<String>,
    pub(crate) default_event_time_mode: String,
    pub(crate) default_event_duration_minutes: Option<i64>,
    pub(crate) default_pomodoro_mode: String,
    pub(crate) default_pomodoro_preset_key: Option<String>,
    pub(crate) default_pomodoro_focus_minutes: Option<i64>,
    pub(crate) default_pomodoro_short_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_after_focus_count: Option<i64>,
    pub(crate) default_idle_settings_source: String,
    pub(crate) default_idle_pause_enabled: bool,
    pub(crate) default_idle_threshold_minutes: i64,
    pub(crate) music_assignments:
        Option<Vec<ganbaru_music::assignments::MusicContextAssignmentDraft>>,
    pub(crate) music_assignments_updated_at: Option<i64>,
}

/// A project field edit. The lifecycle status moves only through
/// [`crate::lifecycle::set_project_lifecycle`], so an edit leaves it as it is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUpdate {
    pub(crate) id: String,
    /// The group the project belongs to after the update, or `None` for no group.
    pub(crate) group_id: Option<String>,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    pub(crate) image: ProjectImage,
    pub(crate) icon: ProjectPictureIcon,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
    pub(crate) default_event_name: Option<String>,
    pub(crate) default_event_time_mode: String,
    pub(crate) default_event_duration_minutes: Option<i64>,
    pub(crate) default_pomodoro_mode: String,
    pub(crate) default_pomodoro_preset_key: Option<String>,
    pub(crate) default_pomodoro_focus_minutes: Option<i64>,
    pub(crate) default_pomodoro_short_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_minutes: Option<i64>,
    pub(crate) default_pomodoro_long_break_after_focus_count: Option<i64>,
    pub(crate) default_idle_settings_source: String,
    pub(crate) default_idle_pause_enabled: bool,
    pub(crate) default_idle_threshold_minutes: i64,
    pub(crate) focus_playlist_id: Option<String>,
    pub(crate) break_playlist_id: Option<String>,
    pub(crate) work_environment_id: Option<String>,
    pub(crate) blocker_ruleset_id: Option<String>,
    pub(crate) music_assignments:
        Option<Vec<ganbaru_music::assignments::MusicContextAssignmentDraft>>,
    pub(crate) music_assignments_updated_at: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSectionCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

/// A section field edit. Hiding, archiving, and restoring go through
/// [`crate::lifecycle::set_section_lifecycle`], so an edit leaves the lifecycle as it is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSectionUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
    pub(crate) collapsed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatusCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) color: i64,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
    pub(crate) terminal: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatusUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) category: String,
    pub(crate) color: i64,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
    pub(crate) terminal: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPriorityCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) color: i64,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPriorityUpdate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) color: i64,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) section_id: String,
    pub(crate) status_id: String,
    pub(crate) parent_task_id: Option<String>,
    pub(crate) title: String,
}

/// A task field edit. Archiving and restoring belong to the bulk task change, which keeps a
/// subtree together, so an edit leaves `archived_at` as it is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskUpdate {
    pub(crate) id: String,
    pub(crate) section_id: String,
    pub(crate) status_id: String,
    pub(crate) parent_task_id: Option<String>,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) priority: String,
    pub(crate) task_type: String,
    /// Place within the section order. When omitted the task keeps its place, or goes to the end of a new section
    /// or parent.
    #[serde(default)]
    pub(crate) section_placement: Option<OrderPlacement>,
    /// Place within the status order. When omitted the task keeps its place, or goes to the end of a new status.
    #[serde(default)]
    pub(crate) status_placement: Option<OrderPlacement>,
    pub(crate) estimate_minutes: Option<i64>,
    pub(crate) due_date: Option<String>,
    pub(crate) due_time: Option<String>,
    pub(crate) due_reminder_minutes: Option<i64>,
    pub(crate) start_date: Option<String>,
    pub(crate) start_time: Option<String>,
    pub(crate) start_reminder_minutes: Option<i64>,
    pub(crate) target_end_date: Option<String>,
    pub(crate) blocker_reason: Option<String>,
    pub(crate) milestone: bool,
    pub(crate) change_reason: Option<String>,
    /// Revision the edit was based on. When present, the update is refused if the task changed since, so a stale
    /// window never overwrites fields it did not edit.
    #[serde(default)]
    pub(crate) expected_revision: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskDependencyCreate {
    pub(crate) blocking_task_id: String,
    pub(crate) blocked_task_id: String,
    pub(crate) dependency_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectChecklistItemCreate {
    pub(crate) id: String,
    pub(crate) task_id: String,
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectChecklistItemUpdate {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) completed: bool,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTagCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTagUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) color: Option<i64>,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskTagLinkCreate {
    pub(crate) task_id: String,
    pub(crate) tag_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomFieldCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) name: String,
    pub(crate) field_type: String,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
    #[serde(default)]
    pub(crate) icon: Option<String>,
    #[serde(default)]
    pub(crate) duplicate_source_id: Option<String>,
}

/// Full replacement of a field's editable definition; a missing `icon` resets it to the type icon.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomFieldUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
    #[serde(default)]
    pub(crate) icon: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomFieldOptionCreate {
    pub(crate) id: String,
    pub(crate) field_id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomFieldOptionUpdate {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) placement: Option<OrderPlacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomFieldValueUpdate {
    pub(crate) task_id: String,
    pub(crate) field_id: String,
    pub(crate) text_value: Option<String>,
    pub(crate) number_value: Option<FixedPointNumber>,
    pub(crate) date_value: Option<String>,
    pub(crate) checkbox_value: Option<bool>,
    /// Entries held by a person field, in order; empty for every other field type.
    #[serde(default)]
    pub(crate) person_entries: Vec<ProjectCustomFieldPersonEntry>,
    pub(crate) option_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskEventLinkCreate {
    pub(crate) task_id: String,
    pub(crate) event_id: String,
    pub(crate) link_kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectViewPreferenceUpsert {
    pub(crate) view_id: String,
    pub(crate) preference_key: String,
    pub(crate) preference_value: String,
}

/// Adds a view at the end of a project's views.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectViewCreate {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) view_type: String,
    pub(crate) name: Option<String>,
}

/// Renames a view; `None` or a blank name restores the label of its type.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectViewRename {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
}

/// The complete new order of a project's views.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectViewReorder {
    pub(crate) project_id: String,
    pub(crate) view_ids: Vec<String>,
}

/// The complete new order of every project group.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGroupReorder {
    pub(crate) group_ids: Vec<String>,
}

/// The complete new order of the projects in one group, or of the projects outside every group
/// when `group_id` is `None`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupProjectReorder {
    pub(crate) group_id: Option<String>,
    pub(crate) project_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomEmojiCreate {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) asset_path: String,
    #[serde(default)]
    pub(crate) placement: OrderPlacement,
}
