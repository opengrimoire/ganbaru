use super::models::*;
use ganbaru_sync::domains::projects::{
    IMAGE_MAX_ZOOM, IMAGE_UNIT, MAX_ICON_NAME_CHARS, MAX_PERSON_ENTRIES, MAX_PERSON_NAME_CHARS,
};
use ganbaru_sync::manifest::vault::projects::NO_PROJECT_DEFAULTS_KEY;

pub(crate) const PALETTE_SIZE: i64 = 32;
const MAX_PROJECT_EVENT_DURATION_MINUTES: i64 = 24 * 60;
const MAX_PROJECT_POMODORO_FOCUS_MINUTES: i64 = 120;
const MAX_PROJECT_POMODORO_SHORT_BREAK_MINUTES: i64 = 30;
const MAX_PROJECT_POMODORO_LONG_BREAK_MINUTES: i64 = 60;
const MAX_PROJECT_POMODORO_CYCLE_COUNT: i64 = 12;
const PROJECT_EVENT_TIME_MODES: &[&str] = &["timed", "all_day"];
const PROJECT_IDLE_SETTINGS_SOURCES: &[&str] = &["global", "custom"];
const PROJECT_IDLE_THRESHOLD_MINUTES: &[i64] = &[1, 2, 3, 4, 5, 10, 15];
/// The longest a task date reminder can fire before its date: four weeks, matching Notes date reminders.
const MAX_TASK_REMINDER_MINUTES: i64 = 4 * 7 * 24 * 60;
pub(super) const MAX_TASK_CHANGE_REASON_LENGTH: usize = 1000;

fn is_valid_lucide_slug(value: &str) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// Checks an icon encoding. A managed file reference must be stored exactly as the content-addressed
/// `asset:project-icons/{sha256}.{ext}` form, since sync transfers the file it names.
pub fn validate_project_icon(icon: &str) -> Result<(), String> {
    let value = icon.trim();
    let valid = value == "none"
        || value
            .strip_prefix("emoji:")
            .is_some_and(|emoji| !emoji.trim().is_empty())
        || value
            .strip_prefix("custom-emoji:")
            .is_some_and(|id| !id.trim().is_empty())
        || crate::icons::icon_asset_path(icon).is_some()
        || value.strip_prefix("lucide:").is_some_and(|icon| {
            let mut parts = icon.split(':');
            let slug = parts.next().unwrap_or_default();
            let color = parts.next();
            if parts.next().is_some() || !is_valid_lucide_slug(slug) {
                return false;
            }
            color.is_none_or(|value| {
                value
                    .parse::<i64>()
                    .is_ok_and(|slot| (0..PALETTE_SIZE).contains(&slot))
            })
        });
    if valid {
        Ok(())
    } else {
        Err("icon must use a canonical icon encoding".to_string())
    }
}

/// Checks an image: a path must name a managed file exactly, since sync transfers the file it names.
fn validate_image(image: &ProjectImage) -> Result<(), String> {
    if let Some(path) = &image.path
        && !crate::icons::is_project_icon_path(path)
    {
        return Err("image path must name a managed image file".to_string());
    }
    if ![image.center_x, image.center_y]
        .iter()
        .all(|center| (0..=IMAGE_UNIT).contains(center))
    {
        return Err("image center must be inside the image".to_string());
    }
    if !(IMAGE_UNIT..=IMAGE_MAX_ZOOM).contains(&image.zoom) {
        return Err("image zoom is out of range".to_string());
    }
    Ok(())
}

/// Returns true for text shaped like an emoji: not only ASCII, since keycaps start with a digit, and without letters,
/// spaces, or control characters.
fn is_emoji_like(value: &str) -> bool {
    !value.is_ascii()
        && !value.chars().any(|character| {
            character.is_ascii_alphabetic() || character.is_whitespace() || character.is_control()
        })
}

/// Checks a picture icon: a name must have the form of a Lucide icon name or be `emoji:` followed by an emoji. The
/// interface shows the initials for a name it cannot draw.
fn validate_picture_icon(icon: &ProjectPictureIcon) -> Result<(), String> {
    let Some(name) = icon.name.as_deref() else {
        return Ok(());
    };
    let drawable = match name.strip_prefix("emoji:") {
        Some(emoji) => is_emoji_like(emoji),
        None => is_valid_lucide_slug(name),
    };
    if !drawable || name.chars().count() > MAX_ICON_NAME_CHARS {
        return Err("icon name must be a Lucide icon name or an emoji".to_string());
    }
    Ok(())
}

pub(super) fn validate_group_create(group: &ProjectGroupCreate) -> Result<(), String> {
    require_non_empty(&group.id, "id")?;
    require_non_empty(&group.name, "name")?;
    validate_color(group.color)?;
    validate_image(&group.image)?;
    validate_picture_icon(&group.icon)?;
    Ok(())
}

pub(super) fn validate_group_update(group: &ProjectGroupUpdate) -> Result<(), String> {
    require_non_empty(&group.id, "id")?;
    require_non_empty(&group.name, "name")?;
    validate_color(group.color)?;
    validate_image(&group.image)?;
    validate_picture_icon(&group.icon)?;
    Ok(())
}

pub(super) fn validate_project_create(project: &ProjectCreate) -> Result<(), String> {
    require_non_empty(&project.id, "id")?;
    ganbaru_working_folders::validate_managed_folder_name(&project.id)?;
    validate_optional_group_id(project.group_id.as_deref())?;
    require_non_empty(&project.name, "name")?;
    validate_color(project.color)?;
    validate_image(&project.image)?;
    validate_picture_icon(&project.icon)?;
    validate_optional_text(&project.default_event_name, "default_event_name")?;
    validate_project_event_time_defaults(
        &project.default_event_time_mode,
        project.default_event_duration_minutes,
    )?;
    validate_project_default_pomodoro(
        &project.default_pomodoro_mode,
        project.default_pomodoro_preset_key.as_deref(),
        project.default_pomodoro_focus_minutes,
        project.default_pomodoro_short_break_minutes,
        project.default_pomodoro_long_break_minutes,
        project.default_pomodoro_long_break_after_focus_count,
    )?;
    validate_project_default_idle_settings(
        &project.default_idle_settings_source,
        project.default_idle_threshold_minutes,
    )?;
    Ok(())
}

pub(super) fn validate_project_update(project: &ProjectUpdate) -> Result<(), String> {
    require_non_empty(&project.id, "id")?;
    validate_optional_group_id(project.group_id.as_deref())?;
    require_non_empty(&project.name, "name")?;
    validate_color(project.color)?;
    validate_image(&project.image)?;
    validate_picture_icon(&project.icon)?;
    validate_optional_text(&project.default_event_name, "default_event_name")?;
    validate_project_event_time_defaults(
        &project.default_event_time_mode,
        project.default_event_duration_minutes,
    )?;
    validate_project_default_pomodoro(
        &project.default_pomodoro_mode,
        project.default_pomodoro_preset_key.as_deref(),
        project.default_pomodoro_focus_minutes,
        project.default_pomodoro_short_break_minutes,
        project.default_pomodoro_long_break_minutes,
        project.default_pomodoro_long_break_after_focus_count,
    )?;
    validate_project_default_idle_settings(
        &project.default_idle_settings_source,
        project.default_idle_threshold_minutes,
    )?;
    validate_optional_identifier(&project.focus_playlist_id, "focus_playlist_id")?;
    validate_optional_identifier(&project.break_playlist_id, "break_playlist_id")?;
    validate_music_assignments_stamp(
        project.music_assignments.is_some(),
        project.music_assignments_updated_at,
    )?;
    validate_optional_identifier(&project.work_environment_id, "work_environment_id")?;
    validate_optional_identifier(&project.blocker_ruleset_id, "blocker_ruleset_id")?;
    Ok(())
}

pub(super) fn validate_event_defaults_save(save: &EventDefaultsSave) -> Result<(), String> {
    if let Some(group_id) = &save.group_id {
        require_non_empty(group_id, "group_id")?;
        if group_id == NO_PROJECT_DEFAULTS_KEY {
            return Err("group_id names the defaults of events without a project".to_string());
        }
    }
    validate_optional_text(&save.default_event_name, "default_event_name")?;
    validate_project_event_time_defaults(
        &save.default_event_time_mode,
        save.default_event_duration_minutes,
    )?;
    validate_project_default_pomodoro(
        &save.default_pomodoro_mode,
        save.default_pomodoro_preset_key.as_deref(),
        save.default_pomodoro_focus_minutes,
        save.default_pomodoro_short_break_minutes,
        save.default_pomodoro_long_break_minutes,
        save.default_pomodoro_long_break_after_focus_count,
    )?;
    validate_project_default_idle_settings(
        &save.default_idle_settings_source,
        save.default_idle_threshold_minutes,
    )?;
    validate_music_assignments_stamp(
        save.music_assignments.is_some(),
        save.music_assignments_updated_at,
    )
}

/// Music assignments and their positive timestamp arrive together or not at all.
fn validate_music_assignments_stamp(
    has_assignments: bool,
    updated_at: Option<i64>,
) -> Result<(), String> {
    if has_assignments != updated_at.is_some() {
        return Err("music assignments and their timestamp must be provided together".to_string());
    }
    if updated_at.is_some_and(|value| value <= 0) {
        return Err("music_assignments_updated_at must be positive".to_string());
    }
    Ok(())
}

pub(super) fn validate_section_create(section: &ProjectSectionCreate) -> Result<(), String> {
    require_non_empty(&section.id, "id")?;
    require_non_empty(&section.project_id, "project_id")?;
    require_non_empty(&section.name, "name")?;
    Ok(())
}

pub(super) fn validate_section_update(section: &ProjectSectionUpdate) -> Result<(), String> {
    require_non_empty(&section.id, "id")?;
    require_non_empty(&section.name, "name")?;
    Ok(())
}

pub(super) fn validate_status_create(status: &ProjectStatusCreate) -> Result<(), String> {
    require_non_empty(&status.id, "id")?;
    require_non_empty(&status.project_id, "project_id")?;
    validate_status_fields(
        &status.name,
        &status.category,
        status.color,
        status.terminal,
    )
}

pub(super) fn validate_status_update(status: &ProjectStatusUpdate) -> Result<(), String> {
    require_non_empty(&status.id, "id")?;
    validate_status_fields(
        &status.name,
        &status.category,
        status.color,
        status.terminal,
    )
}

pub(super) fn validate_status_fields(
    name: &str,
    category: &str,
    color: i64,
    terminal: bool,
) -> Result<(), String> {
    require_non_empty(name, "name")?;
    validate_enum(
        category,
        "category",
        &["not_started", "active", "blocked", "done"],
    )?;
    validate_color(Some(color))?;
    if (category == "done") != terminal {
        return Err(
            "done statuses must be terminal and terminal statuses must use done category"
                .to_string(),
        );
    }
    Ok(())
}

pub(super) fn validate_priority_create(priority: &ProjectPriorityCreate) -> Result<(), String> {
    require_non_empty(&priority.id, "id")?;
    require_non_empty(&priority.project_id, "project_id")?;
    validate_priority_fields(&priority.name, priority.color)
}

pub(super) fn validate_priority_update(priority: &ProjectPriorityUpdate) -> Result<(), String> {
    require_non_empty(&priority.id, "id")?;
    require_non_empty(&priority.project_id, "project_id")?;
    validate_priority_fields(&priority.name, priority.color)
}

pub(super) fn validate_priority_fields(name: &str, color: i64) -> Result<(), String> {
    require_non_empty(name, "name")?;
    validate_color(Some(color))?;
    Ok(())
}

pub(super) fn validate_task_create(task: &ProjectTaskCreate) -> Result<(), String> {
    require_non_empty(&task.id, "id")?;
    require_non_empty(&task.project_id, "project_id")?;
    require_non_empty(&task.section_id, "section_id")?;
    require_non_empty(&task.status_id, "status_id")?;
    require_non_empty(&task.title, "title")?;
    if let Some(parent_task_id) = &task.parent_task_id {
        require_non_empty(parent_task_id, "parent_task_id")?;
        if parent_task_id == &task.id {
            return Err("task cannot be its own parent".to_string());
        }
    }
    Ok(())
}

pub(super) fn validate_optional_identifier(
    value: &Option<String>,
    field: &str,
) -> Result<(), String> {
    validate_optional_text(value, field)
}

pub(super) fn validate_optional_text(value: &Option<String>, field: &str) -> Result<(), String> {
    if let Some(text) = value {
        require_non_empty(text, field)?;
    }
    Ok(())
}

pub(super) fn validate_task_update(task: &ProjectTaskUpdate) -> Result<(), String> {
    require_non_empty(&task.id, "id")?;
    require_non_empty(&task.section_id, "section_id")?;
    require_non_empty(&task.status_id, "status_id")?;
    require_non_empty(&task.title, "title")?;
    require_non_empty(&task.priority, "priority")?;
    validate_enum(
        &task.task_type,
        "task_type",
        &["task", "milestone", "bug", "habit"],
    )?;
    if task.estimate_minutes.is_some_and(|value| value <= 0) {
        return Err("estimate_minutes must be positive".to_string());
    }
    validate_optional_task_time(&task.start_time, "start_time")?;
    validate_optional_task_time(&task.due_time, "due_time")?;
    if task.start_time.is_some() && task.start_date.is_none() {
        return Err("start_time requires start_date".to_string());
    }
    if task.due_time.is_some() && task.due_date.is_none() {
        return Err("due_time requires due_date".to_string());
    }
    validate_optional_task_reminder(
        task.start_reminder_minutes,
        task.start_date.is_some(),
        "start_reminder_minutes",
        "start_date",
    )?;
    validate_optional_task_reminder(
        task.due_reminder_minutes,
        task.due_date.is_some(),
        "due_reminder_minutes",
        "due_date",
    )?;
    if let (Some(start_date), Some(target_end_date)) = (&task.start_date, &task.target_end_date) {
        if start_date > target_end_date {
            return Err("start_date must be before target_end_date".to_string());
        }
    }
    if task
        .change_reason
        .as_deref()
        .map(str::trim)
        .is_some_and(|reason| reason.len() > MAX_TASK_CHANGE_REASON_LENGTH)
    {
        return Err("change_reason is too long".to_string());
    }
    Ok(())
}

fn validate_optional_task_time(value: &Option<String>, field: &str) -> Result<(), String> {
    let Some(time) = value else {
        return Ok(());
    };
    let bytes = time.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[0].is_ascii_digit()
        || !bytes[1].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
    {
        return Err(format!("{field} must use HH:MM"));
    }
    let hour = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let minute = (bytes[3] - b'0') * 10 + (bytes[4] - b'0');
    if hour > 23 || minute > 59 {
        return Err(format!("{field} must use HH:MM"));
    }
    Ok(())
}

/// Checks a date reminder offset against the schema range; a reminder needs its date, as a time does.
fn validate_optional_task_reminder(
    minutes: Option<i64>,
    has_date: bool,
    field: &str,
    date_field: &str,
) -> Result<(), String> {
    let Some(minutes) = minutes else {
        return Ok(());
    };
    if !has_date {
        return Err(format!("{field} requires {date_field}"));
    }
    if !(0..=MAX_TASK_REMINDER_MINUTES).contains(&minutes) {
        return Err(format!(
            "{field} must be between 0 and {MAX_TASK_REMINDER_MINUTES}"
        ));
    }
    Ok(())
}

pub(super) fn validate_task_dependency_create(
    dependency: &ProjectTaskDependencyCreate,
) -> Result<(), String> {
    require_non_empty(&dependency.blocking_task_id, "blocking_task_id")?;
    require_non_empty(&dependency.blocked_task_id, "blocked_task_id")?;
    validate_enum(&dependency.dependency_type, "dependency_type", &["blocks"])?;
    if dependency.blocking_task_id == dependency.blocked_task_id {
        return Err("task cannot depend on itself".to_string());
    }
    Ok(())
}

pub(super) fn validate_checklist_item_create(
    item: &ProjectChecklistItemCreate,
) -> Result<(), String> {
    require_non_empty(&item.id, "id")?;
    require_non_empty(&item.task_id, "task_id")?;
    require_non_empty(&item.title, "title")?;
    Ok(())
}

pub(super) fn validate_checklist_item_update(
    item: &ProjectChecklistItemUpdate,
) -> Result<(), String> {
    require_non_empty(&item.id, "id")?;
    require_non_empty(&item.title, "title")?;
    Ok(())
}

pub(super) fn validate_tag_create(tag: &ProjectTagCreate) -> Result<(), String> {
    require_non_empty(&tag.id, "id")?;
    require_non_empty(&tag.project_id, "project_id")?;
    require_non_empty(&tag.name, "name")?;
    validate_color(tag.color)?;
    Ok(())
}

pub(super) fn validate_tag_update(tag: &ProjectTagUpdate) -> Result<(), String> {
    require_non_empty(&tag.id, "id")?;
    require_non_empty(&tag.name, "name")?;
    validate_color(tag.color)?;
    Ok(())
}

pub(super) fn validate_task_tag_link_create(link: &ProjectTaskTagLinkCreate) -> Result<(), String> {
    require_non_empty(&link.task_id, "task_id")?;
    require_non_empty(&link.tag_id, "tag_id")
}

pub(super) fn validate_custom_field_create(field: &ProjectCustomFieldCreate) -> Result<(), String> {
    require_non_empty(&field.id, "id")?;
    require_non_empty(&field.project_id, "project_id")?;
    require_non_empty(&field.name, "name")?;
    validate_custom_field_type(&field.field_type)?;
    validate_custom_field_icon(field.icon.as_deref())?;
    Ok(())
}

pub(super) fn validate_custom_field_update(field: &ProjectCustomFieldUpdate) -> Result<(), String> {
    require_non_empty(&field.id, "id")?;
    require_non_empty(&field.name, "name")?;
    validate_custom_field_icon(field.icon.as_deref())?;
    Ok(())
}

/// Custom field icons are Lucide icons only, so they never reference managed assets.
fn validate_custom_field_icon(icon: Option<&str>) -> Result<(), String> {
    let Some(icon) = icon else { return Ok(()) };
    if !icon.trim().starts_with("lucide:") {
        return Err("custom field icon must be a Lucide icon".to_string());
    }
    validate_project_icon(icon)
}

pub(super) fn validate_custom_field_option_create(
    option: &ProjectCustomFieldOptionCreate,
) -> Result<(), String> {
    require_non_empty(&option.id, "id")?;
    require_non_empty(&option.field_id, "field_id")?;
    require_non_empty(&option.name, "name")?;
    Ok(())
}

pub(super) fn validate_custom_field_option_update(
    option: &ProjectCustomFieldOptionUpdate,
) -> Result<(), String> {
    require_non_empty(&option.id, "id")?;
    require_non_empty(&option.name, "name")?;
    Ok(())
}

pub(super) fn validate_custom_field_value_update(
    value: &ProjectCustomFieldValueUpdate,
) -> Result<(), String> {
    require_non_empty(&value.task_id, "task_id")?;
    require_non_empty(&value.field_id, "field_id")?;
    for option_id in &value.option_ids {
        require_non_empty(option_id, "option_id")?;
    }
    if let Some(date_value) = &value.date_value {
        validate_date(date_value, "date_value")?;
    }
    if value.person_entries.len() > MAX_PERSON_ENTRIES {
        return Err(format!(
            "a person field holds at most {MAX_PERSON_ENTRIES} entries"
        ));
    }
    for entry in &value.person_entries {
        match entry {
            ProjectCustomFieldPersonEntry::Member { person_id } => {
                crate::person::validate_person_id(person_id, "person_id")?;
            }
            ProjectCustomFieldPersonEntry::Agent { agent_id } => {
                crate::person::validate_agent_id(agent_id, "agent_id")?;
            }
            ProjectCustomFieldPersonEntry::Outside { name } => {
                require_non_empty(name, "name")?;
                if name.trim().chars().count() > MAX_PERSON_NAME_CHARS {
                    return Err(format!(
                        "an outside name holds at most {MAX_PERSON_NAME_CHARS} characters"
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate_custom_field_type(field_type: &str) -> Result<(), String> {
    validate_enum(
        field_type,
        "field_type",
        &[
            "text",
            "number",
            "select",
            "multi_select",
            "status",
            "date",
            "person",
            "files",
            "checkbox",
            "url",
            "phone",
            "email",
        ],
    )
}

pub(super) fn validate_task_event_link_create(
    link: &ProjectTaskEventLinkCreate,
) -> Result<(), String> {
    require_non_empty(&link.task_id, "task_id")?;
    require_non_empty(&link.event_id, "event_id")?;
    validate_enum(&link.link_kind, "link_kind", &["scheduled", "reference"])
}

pub(super) fn validate_view_preference(
    preference: &ProjectViewPreferenceUpsert,
) -> Result<(), String> {
    require_non_empty(&preference.view_id, "view_id")?;
    require_non_empty(&preference.preference_key, "preference_key")?;
    if preference.preference_value.len() > 20_000 {
        return Err("preference_value is too large".to_string());
    }
    Ok(())
}

/// View types a project can list. Notes and Chat open the project's pages and channels, so a project keeps at most one
/// of each.
pub(super) const PROJECT_VIEW_TYPES: &[&str] = &[
    "dashboard",
    "list",
    "kanban",
    "calendar",
    "gantt",
    "notes",
    "chat",
];
pub(super) const SINGLE_PROJECT_VIEW_TYPES: &[&str] = &["notes", "chat"];

pub(super) fn validate_view_create(view: &ProjectViewCreate) -> Result<(), String> {
    require_non_empty(&view.id, "id")?;
    require_non_empty(&view.project_id, "project_id")?;
    validate_enum(view.view_type.trim(), "view_type", PROJECT_VIEW_TYPES)
}

pub(super) fn validate_view_reorder(reorder: &ProjectViewReorder) -> Result<(), String> {
    require_non_empty(&reorder.project_id, "project_id")?;
    for view_id in &reorder.view_ids {
        require_non_empty(view_id, "view_ids")?;
    }
    Ok(())
}

pub(super) fn validate_custom_emoji_create(emoji: &ProjectCustomEmojiCreate) -> Result<(), String> {
    require_non_empty(&emoji.id, "id")?;
    require_non_empty(&emoji.name, "name")?;
    validate_project_icon_asset_path(&emoji.asset_path)?;
    Ok(())
}

/// Checks a custom emoji file path: a content-addressed PNG, JPG, or WebP file directly under
/// `project-icons`, the form the icon upload commands produce.
fn validate_project_icon_asset_path(asset_path: &str) -> Result<(), String> {
    if !crate::icons::is_project_icon_path(asset_path.trim()) {
        return Err(
            "asset_path must name a content-addressed PNG, JPG, or WebP file under project-icons"
                .to_string(),
        );
    }
    Ok(())
}

pub(super) fn validate_color(value: Option<i64>) -> Result<(), String> {
    if value.is_some_and(|color| !(0..PALETTE_SIZE).contains(&color)) {
        return Err("color is outside the event palette".to_string());
    }
    Ok(())
}

pub(super) fn validate_project_event_time_defaults(
    time_mode: &str,
    duration_minutes: Option<i64>,
) -> Result<(), String> {
    validate_enum(
        time_mode,
        "default_event_time_mode",
        PROJECT_EVENT_TIME_MODES,
    )?;
    if time_mode == "all_day" && duration_minutes.is_some() {
        return Err(
            "default_event_duration_minutes must be empty for all-day defaults".to_string(),
        );
    }
    validate_project_event_duration(duration_minutes)
}

pub(super) fn validate_project_event_duration(value: Option<i64>) -> Result<(), String> {
    if let Some(minutes) = value {
        if minutes <= 0 {
            return Err("default_event_duration_minutes must be positive".to_string());
        }
        if minutes > MAX_PROJECT_EVENT_DURATION_MINUTES {
            return Err("default_event_duration_minutes must be at most 24 hours".to_string());
        }
    }
    Ok(())
}

pub(super) fn validate_pomodoro_preset(value: Option<&str>) -> Result<(), String> {
    if let Some(value) = value {
        validate_enum(
            value,
            "default_pomodoro_preset_key",
            &["adaptive", "creative", "balanced", "deep", "extended"],
        )?;
    }
    Ok(())
}

fn validate_project_default_pomodoro(
    mode: &str,
    preset_key: Option<&str>,
    focus_minutes: Option<i64>,
    short_break_minutes: Option<i64>,
    long_break_minutes: Option<i64>,
    long_break_after_focus_count: Option<i64>,
) -> Result<(), String> {
    validate_enum(mode, "default_pomodoro_mode", &["none", "preset", "custom"])?;
    match mode {
        "none" => {
            if preset_key.is_some()
                || focus_minutes.is_some()
                || short_break_minutes.is_some()
                || long_break_minutes.is_some()
                || long_break_after_focus_count.is_some()
            {
                return Err("default_pomodoro_mode none cannot include config values".to_string());
            }
        }
        "preset" => {
            validate_pomodoro_preset(preset_key)?;
            if focus_minutes.is_some()
                || short_break_minutes.is_some()
                || long_break_minutes.is_some()
                || long_break_after_focus_count.is_some()
            {
                return Err("default_pomodoro_mode preset cannot include custom values".to_string());
            }
        }
        "custom" => {
            if preset_key.is_some() {
                return Err("default_pomodoro_mode custom cannot include preset_key".to_string());
            }
            validate_range(
                focus_minutes,
                "default_pomodoro_focus_minutes",
                1,
                MAX_PROJECT_POMODORO_FOCUS_MINUTES,
            )?;
            validate_range(
                short_break_minutes,
                "default_pomodoro_short_break_minutes",
                1,
                MAX_PROJECT_POMODORO_SHORT_BREAK_MINUTES,
            )?;
            validate_range(
                long_break_minutes,
                "default_pomodoro_long_break_minutes",
                1,
                MAX_PROJECT_POMODORO_LONG_BREAK_MINUTES,
            )?;
            validate_range(
                long_break_after_focus_count,
                "default_pomodoro_long_break_after_focus_count",
                1,
                MAX_PROJECT_POMODORO_CYCLE_COUNT,
            )?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_project_default_idle_settings(
    source: &str,
    threshold_minutes: i64,
) -> Result<(), String> {
    validate_enum(
        source,
        "default_idle_settings_source",
        PROJECT_IDLE_SETTINGS_SOURCES,
    )?;
    if !PROJECT_IDLE_THRESHOLD_MINUTES.contains(&threshold_minutes) {
        return Err("default_idle_threshold_minutes has unsupported value".to_string());
    }
    Ok(())
}

fn validate_range(value: Option<i64>, field: &str, min: i64, max: i64) -> Result<(), String> {
    let Some(value) = value else {
        return Err(format!("{field} is required"));
    };
    if !(min..=max).contains(&value) {
        return Err(format!("{field} must be between {min} and {max}"));
    }
    Ok(())
}

pub(super) fn validate_enum(value: &str, field: &str, allowed: &[&str]) -> Result<(), String> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(format!("{field} has unsupported value '{value}'"))
    }
}

/// Refuses a present but blank group id. A project outside every group carries `None`, never an
/// empty string.
pub(super) fn validate_optional_group_id(group_id: Option<&str>) -> Result<(), String> {
    group_id.map_or(Ok(()), |id| require_non_empty(id, "group_id"))
}

pub(super) fn require_non_empty(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{field} cannot be empty"))
    } else {
        Ok(())
    }
}

pub(crate) fn validate_date(value: &str, field: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.len() != 10 {
        return Err(format!("{field} must use YYYY-MM-DD"));
    }
    let bytes = trimmed.as_bytes();
    let valid_shape = bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    if !valid_shape {
        return Err(format!("{field} must use YYYY-MM-DD"));
    }
    Ok(())
}

pub(super) fn normalize_optional_date_filter(
    value: Option<String>,
    field: &str,
) -> Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    validate_date(trimmed, field)?;
    Ok(Some(trimmed.to_string()))
}

pub(super) fn sql_like_contains_pattern(value: &str) -> String {
    let mut escaped = String::from("%");
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '%' => escaped.push_str("\\%"),
            '_' => escaped.push_str("\\_"),
            _ => escaped.push(character),
        }
    }
    escaped.push('%');
    escaped
}

#[cfg(test)]
mod icon_tests {
    use super::validate_project_icon;

    #[test]
    fn project_icons_accept_only_canonical_encodings() {
        for value in [
            "none",
            "emoji:🚀",
            "lucide:folder",
            "lucide:folder:18",
            "custom-emoji:focus",
            "asset:project-icons/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.webp",
        ] {
            assert!(
                validate_project_icon(value).is_ok(),
                "{value} should be valid"
            );
        }
        for value in [
            "folder",
            "lucide:folder:blue",
            "lucide:folder:32",
            "emoji:",
            "custom-emoji:",
            "asset:project-icons/../icon.png",
            "asset:project-icons/icon.png",
            " asset:project-icons/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.webp",
            "asset:project-icons/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.jpeg",
            "asset:project-icons/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.png",
        ] {
            assert!(
                validate_project_icon(value).is_err(),
                "{value} should be invalid"
            );
        }
    }
}
