//! Projects value rules shared by the manifest and the engine: column bounds, the managed image
//! file path, and the adapter checking values the column types cannot express.
//!
//! A managed image file is stored as `project-icons/{sha256}.{ext}`, the class name of
//! [`ICON_CLASS`] followed by the engine's asset file name. Group and project images and custom
//! emojis store that path, so a value names exactly one content-addressed file and never an
//! arbitrary path.

use std::fmt;

use ganbaru_sync_contracts::chat_agents::is_agent_participant_key;
use ganbaru_sync_contracts::{Field, GroupId, GroupValue, RowKey, TableId, Value};
use ganbaru_working_folders::{UtcTimestamp, managed_folder_name, managed_folder_project};
use sqlx::SqliteConnection;

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::assets::{self, AssetRef};
use crate::codec;
use crate::hooks::{ChangeSink, HookFuture, Hooks, MaterializeHook};
use crate::manifest::TableSpec;
use crate::manifest::vault::projects::{
    ADAPTER, AGENTS_TABLE, CHANGE_EVENTS_TABLE, CHECKLIST_TABLE, DEPENDENCIES_TABLE, DOMAIN,
    EMOJIS_TABLE, EVENT_DEFAULTS_TABLE, FIELDS_TABLE, FOLDERS_TABLE, GROUPS_TABLE, ICON_CLASS,
    OPTION_VALUES, PERSON_VALUES, PRIORITIES_TABLE, PROJECTS_TABLE, SECTIONS_TABLE, STATUSES_TABLE,
    TAG_LINKS_TABLE, TASK_PEOPLE_TABLE, TASKS_TABLE, VALUES_TABLE, VIEW_PREFERENCES_TABLE,
    change_event_group, dependency_group, emoji_group, event_defaults_group, field_group,
    folder_group, group_group, priority_group, project_agent_group, project_group, section_group,
    status_group, tag_link_group, task_group, task_person_group, value_group,
    view_preference_group,
};

/// `kind` of a working folder the project owns.
pub const MANAGED_FOLDER_KIND: &str = "managed";

/// Characters in an enumerated column.
pub const MAX_ENUM_CHARS: usize = 32;

/// Characters in an opaque id held as a value, such as a priority id or a playlist id.
pub const MAX_ID_CHARS: usize = 128;

/// Characters in a name.
pub const MAX_NAME_CHARS: usize = 1_000;

/// Characters in an image or emoji asset path.
pub const MAX_ICON_CHARS: usize = 500;
/// Longest name of the icon a project or group shows (a Lucide name or `emoji:` and an emoji), in characters.
pub const MAX_ICON_NAME_CHARS: usize = 64;

/// Characters in a task or checklist title.
pub const MAX_TITLE_CHARS: usize = 2_000;

/// Characters in a description, blocker reason, custom text value, or change event text.
pub const MAX_LONG_TEXT_CHARS: usize = 65_536;

/// Characters in a view preference value, the command bound.
pub const MAX_PREFERENCE_CHARS: usize = 20_000;

/// Characters in a stored date.
pub const MAX_DATE_CHARS: usize = 32;

/// Characters in a stored `HH:MM` time.
pub const MAX_TIME_CHARS: usize = 5;

/// Characters in a working folder display name, the schema bound.
pub const MAX_FOLDER_NAME_CHARS: usize = 240;

/// Characters in a working folder id, the schema bound.
pub const MAX_FOLDER_ID_CHARS: usize = 1_024;

/// Characters in a managed working folder path, the schema bound.
pub const MAX_RELATIVE_PATH_CHARS: usize = 2_048;

/// Characters in a repository identity, the schema bound.
pub const MAX_REPOSITORY_IDENTITY_CHARS: usize = 1_024;

/// Bytes in a project image or custom emoji file, the asset class bound.
pub const MAX_ICON_FILE_BYTES: u32 = 3 * 1024 * 1024;

/// Bytes in a project image or custom emoji file, the schema bound.
pub const MAX_ICON_BYTES: i64 = MAX_ICON_FILE_BYTES as i64;

/// Selected options in one multi-select value.
pub const MAX_SELECTED_OPTIONS: usize = 1_000;

/// Entries in one person custom field value.
pub const MAX_PERSON_ENTRIES: usize = 100;

/// Characters in the outside name of a person custom field entry.
pub const MAX_PERSON_NAME_CHARS: usize = 200;

/// One in the fixed point of image crops: a center of ten thousand is the far edge of the image,
/// and a zoom of ten thousand fills the square with it.
pub const IMAGE_UNIT: i64 = 10_000;

/// Largest zoom of an image crop, in ten thousandths.
pub const IMAGE_MAX_ZOOM: i64 = 4 * IMAGE_UNIT;

/// Content types a project image or custom emoji file may have.
pub const ICON_CONTENT_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// A path that is not a managed project image file, or that cannot name an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidIconPath;

impl fmt::Display for InvalidIconPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "project image must be a managed {} file of a supported image",
            ICON_CLASS.name
        )
    }
}

impl std::error::Error for InvalidIconPath {}

/// The file a managed project image path names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconFile {
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
    /// One of [`ICON_CONTENT_TYPES`].
    pub content_type: String,
}

impl IconFile {
    /// The asset this file is, given its exact size.
    pub fn asset(&self, byte_size: u32) -> Result<AssetRef, InvalidIconPath> {
        AssetRef::new(
            &ICON_CLASS,
            self.sha256.clone(),
            self.content_type.clone(),
            byte_size,
        )
        .map_err(|_| InvalidIconPath)
    }

    /// The stored path, `project-icons/{sha256}.{ext}`.
    pub fn path(&self) -> Result<String, InvalidIconPath> {
        icon_path(&self.sha256, &self.content_type)
    }
}

/// The path stored for an icon file, after checking the digest and content type.
pub fn icon_path(sha256: &str, content_type: &str) -> Result<String, InvalidIconPath> {
    if !ICON_CONTENT_TYPES.contains(&content_type) {
        return Err(InvalidIconPath);
    }
    let name = assets::file_name(sha256, content_type).map_err(|_| InvalidIconPath)?;
    Ok(format!("{}/{name}", ICON_CLASS.name))
}

/// The file a stored icon path names, such as a custom emoji `asset_path`. Accepts only the exact
/// form [`icon_path`] produces, so no other spelling, directory, or extension reaches the
/// filesystem or the asset store.
pub fn parse_icon_path(path: &str) -> Result<IconFile, InvalidIconPath> {
    let name = path
        .strip_prefix(ICON_CLASS.name)
        .and_then(|rest| rest.strip_prefix('/'))
        .ok_or(InvalidIconPath)?;
    let (sha256, extension) = name.split_once('.').ok_or(InvalidIconPath)?;
    let content_type = ICON_CONTENT_TYPES
        .iter()
        .find(|content_type| assets::extension(content_type) == extension)
        .ok_or(InvalidIconPath)?;
    let file = IconFile {
        sha256: sha256.to_string(),
        content_type: (*content_type).to_string(),
    };
    if file.path()? != path {
        return Err(InvalidIconPath);
    }
    Ok(file)
}

/// Prefix of a custom field icon.
const FIELD_ICON_PREFIX: &str = "lucide:";

/// Values the schema allows for each enumerated Projects column.
mod allowed {
    pub const PROJECT_STATUSES: &[&str] = &["active", "archived"];
    pub const EVENT_TIME_MODES: &[&str] = &["timed", "all_day"];
    pub const POMODORO_MODES: &[&str] = &["none", "preset", "custom"];
    pub const POMODORO_PRESETS: &[&str] = &["adaptive", "creative", "balanced", "deep", "extended"];
    pub const IDLE_SOURCES: &[&str] = &["global", "custom"];
    pub const IDLE_THRESHOLDS: &[i64] = &[1, 2, 3, 4, 5, 10, 15];
    pub const NOTES_OPEN_MODES: &[&str] = &["center", "side", "full"];
    pub const NOTES_RETENTION_DAYS: &[i64] = &[0, 7, 30, 90, 180, 365];
    pub const FOLDER_KINDS: &[&str] = &[super::MANAGED_FOLDER_KIND, "external"];
    pub const REPOSITORY_KINDS: &[&str] = &["git", "none"];
    pub const STATUS_CATEGORIES: &[&str] = &["not_started", "active", "blocked", "done"];
    pub const TASK_TYPES: &[&str] = &["task", "milestone", "bug", "habit"];
    pub const DEPENDENCY_TYPES: &[&str] = &["blocks"];
    pub const TASK_PERSON_ROLES: &[&str] = &["assignee", "reviewer"];
    pub const FIELD_TYPES: &[&str] = &[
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
    ];
    pub const CHANGE_EVENT_TYPES: &[&str] = &[
        "created",
        "updated",
        "status_changed",
        "scheduled",
        "completed",
        "reopened",
        "archived",
        "event_unlinked",
        "dependency_added",
        "dependency_removed",
    ];
}

/// Rules of Projects values the column types cannot express: enumerations, the multi-column
/// CHECKs inside one group, required references, icon and path shapes, and time formats.
pub struct ProjectsAdapter;

fn one_of(field: &Field, values: &[&str], what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Text(text) if values.contains(&text.as_str()) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

fn optional_one_of(field: &Field, values: &[&str], what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        field => one_of(field, values, what),
    }
}

fn optional_integer_in(
    field: &Field,
    values: &[i64],
    what: &'static str,
) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        Field::Integer(value) if values.contains(value) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

/// A row key the schema declares `NOT NULL`.
fn required(field: &Field, what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Text(_) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

/// Null or text with a non-space character, the schema's `trim(column) <> ''`.
fn optional_non_blank(field: &Field, what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        Field::Text(text) if !text.trim_matches(' ').is_empty() => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

fn fields<'value, const N: usize>(
    value: &'value Value,
    what: &'static str,
) -> Result<&'value [Field; N], AdapterError> {
    value.fields().try_into().map_err(|_| AdapterError(what))
}

/// Checks the row keys of an identity group the schema declares `NOT NULL`.
fn required_identity(value: &Value, what: &'static str) -> Result<(), AdapterError> {
    value.fields().iter().try_for_each(|field| match field {
        Field::Null => Err(AdapterError(what)),
        _ => Ok(()),
    })
}

/// The managed file asset a group or project image value names, or `None` without an image. The
/// path and its size are present together.
fn image_asset(value: &Value, what: &'static str) -> Result<Option<AssetRef>, AdapterError> {
    let [path, size, _center_x, _center_y, _zoom, _enabled] = fields(value, what)?;
    match (path, size) {
        (Field::Null, Field::Null) => Ok(None),
        (Field::Text(path), Field::Integer(size)) => {
            let file = parse_icon_path(path).map_err(|_| AdapterError(what))?;
            sized_icon_asset(&file, *size, what).map(Some)
        }
        _ => Err(AdapterError(what)),
    }
}

/// The asset of a managed icon file with its stored size.
fn sized_icon_asset(
    file: &IconFile,
    size: i64,
    what: &'static str,
) -> Result<AssetRef, AdapterError> {
    let size = u32::try_from(size).map_err(|_| AdapterError(what))?;
    file.asset(size).map_err(|_| AdapterError(what))
}

/// The managed file asset of a custom emoji asset group, one file directly under the project
/// icon folder with its size.
fn emoji_asset(value: &Value) -> Result<AssetRef, AdapterError> {
    const WHAT: &str = "project emoji asset";
    match fields(value, WHAT)? {
        [Field::Text(path), Field::Integer(size)] => {
            let file = parse_icon_path(path).map_err(|_| AdapterError(WHAT))?;
            sized_icon_asset(&file, *size, WHAT)
        }
        _ => Err(AdapterError(WHAT)),
    }
}

/// A `HH:MM` time on a 24 hour clock.
fn is_clock_time(time: &str) -> bool {
    let bytes = time.as_bytes();
    let [hour_tens, hour_units, b':', minute_tens, minute_units] = bytes else {
        return false;
    };
    if ![hour_tens, hour_units, minute_tens, minute_units]
        .iter()
        .all(|digit| digit.is_ascii_digit())
    {
        return false;
    }
    let hour = (hour_tens - b'0') * 10 + (hour_units - b'0');
    let minute = (minute_tens - b'0') * 10 + (minute_units - b'0');
    hour <= 23 && minute <= 59
}

/// The task schedule CHECKs: a time or reminder needs its date, and a target end date does not
/// precede the start date.
fn validate_schedule(value: &Value) -> Result<(), AdapterError> {
    let [
        start_date,
        start_time,
        start_reminder,
        due_date,
        due_time,
        due_reminder,
        target_end,
    ] = fields(value, "project task schedule")?;
    for (date, time, reminder) in [
        (start_date, start_time, start_reminder),
        (due_date, due_time, due_reminder),
    ] {
        let has_date = matches!(date, Field::Text(_));
        match time {
            Field::Null => {}
            Field::Text(time) if has_date && is_clock_time(time) => {}
            _ => return Err(AdapterError("project task time")),
        }
        if !has_date && !matches!(reminder, Field::Null) {
            return Err(AdapterError("project task reminder"));
        }
    }
    match (start_date, target_end) {
        (Field::Text(start), Field::Text(end)) if end < start => {
            Err(AdapterError("project task target end date"))
        }
        _ => Ok(()),
    }
}

/// The project default Focus CHECK: no durations without a mode that uses them.
fn validate_pomodoro_defaults(value: &Value) -> Result<(), AdapterError> {
    let [mode, preset, focus, short_break, long_break, count] =
        fields(value, "project pomodoro defaults")?;
    one_of(mode, allowed::POMODORO_MODES, "project pomodoro mode")?;
    optional_one_of(preset, allowed::POMODORO_PRESETS, "project pomodoro preset")?;
    let durations = [focus, short_break, long_break, count];
    let none = |fields: &[&Field]| fields.iter().all(|field| matches!(field, Field::Null));
    let all = |fields: &[&Field]| fields.iter().all(|field| !matches!(field, Field::Null));
    let consistent = match mode {
        Field::Text(mode) if mode == "none" => none(&[preset]) && none(&durations),
        Field::Text(mode) if mode == "preset" => all(&[preset]) && none(&durations),
        Field::Text(mode) if mode == "custom" => none(&[preset]) && all(&durations),
        _ => false,
    };
    if consistent {
        Ok(())
    } else {
        Err(AdapterError("project pomodoro defaults"))
    }
}

/// The default Calendar event duration, name, and time mode of a project, a project group, or
/// events with no project.
fn validate_event_defaults(value: &Value) -> Result<(), AdapterError> {
    let [_, name, time_mode] = fields(value, "project event defaults")?;
    optional_non_blank(name, "project default event name")?;
    one_of(
        time_mode,
        allowed::EVENT_TIME_MODES,
        "project default event time mode",
    )
}

fn validate_idle_defaults(value: &Value) -> Result<(), AdapterError> {
    let [source, _, threshold] = fields(value, "project idle defaults")?;
    one_of(source, allowed::IDLE_SOURCES, "project idle source")?;
    optional_integer_in(
        threshold,
        allowed::IDLE_THRESHOLDS,
        "project idle threshold",
    )
}

fn validate_event_defaults_row(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == event_defaults_group::EVENT_DEFAULTS {
        validate_event_defaults(value)
    } else if group == event_defaults_group::POMODORO_DEFAULTS {
        validate_pomodoro_defaults(value)
    } else if group == event_defaults_group::IDLE_DEFAULTS {
        validate_idle_defaults(value)
    } else {
        Ok(())
    }
}

fn validate_project(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == project_group::IMAGE {
        image_asset(value, "project image").map(|_| ())
    } else if group == project_group::STATUS {
        let [status] = fields(value, "project status")?;
        one_of(status, allowed::PROJECT_STATUSES, "project status")
    } else if group == project_group::EVENT_DEFAULTS {
        validate_event_defaults(value)
    } else if group == project_group::POMODORO_DEFAULTS {
        validate_pomodoro_defaults(value)
    } else if group == project_group::IDLE_DEFAULTS {
        validate_idle_defaults(value)
    } else if group == project_group::NOTES_SETTINGS {
        let [mode, retention] = fields(value, "project notes settings")?;
        optional_one_of(mode, allowed::NOTES_OPEN_MODES, "project notes open mode")?;
        optional_integer_in(
            retention,
            allowed::NOTES_RETENTION_DAYS,
            "project notes retention",
        )
    } else {
        Ok(())
    }
}

/// A managed folder stores the folder name its creating device chose, as one portable folder name
/// directly inside `projects/`. Each device keeps its own claim of where the folder lives, so the
/// name is a preference; admitting a path of another shape would hand every device a name that
/// cannot name a folder there.
fn is_managed_folder_path(path: &str) -> bool {
    managed_folder_name(path).is_some()
}

/// A working folder timestamp every reader of the row can parse. Reads parse these columns as
/// [`UtcTimestamp`], so admitting other text would make the stored row unreadable on every device.
fn folder_timestamp(field: &Field, what: &'static str) -> Result<(), AdapterError> {
    let Field::Text(text) = field else {
        return Err(AdapterError(what));
    };
    UtcTimestamp::new(text.as_str())
        .map(|_| ())
        .map_err(|_| AdapterError(what))
}

fn validate_folder(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == folder_group::CREATED {
        let [project, kind, path, _, created_at] = fields(value, "project folder")?;
        required(project, "project folder project")?;
        one_of(kind, allowed::FOLDER_KINDS, "project folder kind")?;
        folder_timestamp(created_at, "project folder creation time")?;
        match (project, kind, path) {
            (Field::Text(_), Field::Text(kind), Field::Text(path))
                if kind == MANAGED_FOLDER_KIND && is_managed_folder_path(path) =>
            {
                Ok(())
            }
            (_, Field::Text(kind), Field::Null) if kind == "external" => Ok(()),
            _ => Err(AdapterError("project folder path")),
        }
    } else if group == folder_group::REPOSITORY {
        let [kind, identity] = fields(value, "project folder repository")?;
        one_of(
            kind,
            allowed::REPOSITORY_KINDS,
            "project folder repository kind",
        )?;
        match (kind, identity) {
            (Field::Text(kind), Field::Text(identity)) if kind == "git" && !identity.is_empty() => {
                Ok(())
            }
            (Field::Text(kind), Field::Null) if kind == "none" => Ok(()),
            _ => Err(AdapterError("project folder repository")),
        }
    } else if group == folder_group::ARCHIVED {
        match fields(value, "project folder archive")? {
            [Field::Null] => Ok(()),
            [archived] => folder_timestamp(archived, "project folder archive"),
        }
    } else if group == folder_group::UPDATED {
        let [updated_at] = fields(value, "project folder update time")?;
        folder_timestamp(updated_at, "project folder update time")
    } else {
        Ok(())
    }
}

/// A working folder key names its kind and project: a managed folder lives only under its
/// project's [`ganbaru_working_folders::managed_folder_id`], and no external folder takes a key of that shape. Every device
/// derives a managed folder's key from its project, so a forged create under that key with an
/// earlier clock would otherwise win the immutable merge and carry the honest folder to another
/// project or kind.
fn validate_folder_row(row: &RowKey, groups: &[GroupValue]) -> Result<(), AdapterError> {
    let Some(created) = groups
        .iter()
        .find(|value| value.group == folder_group::CREATED)
    else {
        return Ok(());
    };
    let [project, kind, _, _, _] = fields(&created.value, "project folder")?;
    let owner = managed_folder_project(row.as_str());
    match (kind, project) {
        (Field::Text(kind), Field::Text(project)) if kind == MANAGED_FOLDER_KIND => {
            if owner.as_deref() == Some(project.as_str()) {
                Ok(())
            } else {
                Err(AdapterError("project folder key"))
            }
        }
        _ if owner.is_some() => Err(AdapterError("project folder key")),
        _ => Ok(()),
    }
}

/// The forced groups of a working folder: a managed folder always materializes unarchived, since
/// the project's primary folder falls back to it and an archived one refuses every folder use.
fn forced_folder_groups(
    winners: &[(GroupId, &Value)],
) -> Result<Vec<(GroupId, Value)>, AdapterError> {
    let Some((_, created)) = winners
        .iter()
        .find(|(group, _)| *group == folder_group::CREATED)
    else {
        return Ok(Vec::new());
    };
    let [_, kind, _, _, _] = fields(created, "project folder")?;
    if !matches!(kind, Field::Text(kind) if kind == MANAGED_FOLDER_KIND) {
        return Ok(Vec::new());
    }
    let unarchived =
        Value::new(vec![Field::Null]).map_err(|_| AdapterError("project folder archive"))?;
    Ok(vec![(folder_group::ARCHIVED, unarchived)])
}

/// A status category from the allowed set, terminal exactly when it is done, as the table CHECK.
fn validate_status_kind(value: &Value) -> Result<(), AdapterError> {
    let [category, terminal] = fields(value, "project status kind")?;
    one_of(
        category,
        allowed::STATUS_CATEGORIES,
        "project status category",
    )?;
    let done = matches!(category, Field::Text(text) if text == "done");
    match terminal {
        Field::Integer(flag) if *flag == i64::from(done) => Ok(()),
        _ => Err(AdapterError("project status terminal flag")),
    }
}

/// A section is hidden or archived, never both, as the table CHECK.
fn validate_section_lifecycle(value: &Value) -> Result<(), AdapterError> {
    let [hidden_at, archived_at] = fields(value, "project section lifecycle")?;
    match (hidden_at, archived_at) {
        (Field::Null, _) | (_, Field::Null) => Ok(()),
        _ => Err(AdapterError("project section lifecycle")),
    }
}

fn validate_task(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == task_group::SECTION_PLACE {
        let [section, _] = fields(value, "project task section")?;
        required(section, "project task section")
    } else if group == task_group::STATUS_PLACE {
        let [status, _, _] = fields(value, "project task status")?;
        required(status, "project task status")
    } else if group == task_group::KIND {
        let [task_type, _] = fields(value, "project task type")?;
        one_of(task_type, allowed::TASK_TYPES, "project task type")
    } else if group == task_group::SCHEDULE {
        validate_schedule(value)
    } else {
        Ok(())
    }
}

/// A person id field is null or a contact id.
fn optional_person_id(field: &Field, what: &'static str) -> Result<(), AdapterError> {
    match field {
        Field::Null => Ok(()),
        Field::Text(id) if ganbaru_contacts::is_contact_id(id) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

/// The identity of a task person names a task, a known role, and a participant: a contact id for a
/// person or an agent participant id for an agent, the id alone telling which.
fn task_person_identity(value: &Value) -> Result<(), AdapterError> {
    let [task, role, participant] = fields(value, "project task person")?;
    required(task, "project task person task")?;
    one_of(role, allowed::TASK_PERSON_ROLES, "project task person role")?;
    match participant {
        Field::Text(id) if ganbaru_contacts::is_contact_id(id) || is_agent_participant_key(id) => {
            Ok(())
        }
        _ => Err(AdapterError("project task person")),
    }
}

/// The identity of a project agent names a project and an agent participant id.
fn project_agent_identity(value: &Value) -> Result<(), AdapterError> {
    let [project, agent] = fields(value, "project agent")?;
    required(project, "project agent project")?;
    match agent {
        Field::Text(id) if is_agent_participant_key(id) => Ok(()),
        _ => Err(AdapterError("project agent")),
    }
}

/// Who added a project agent is a contact id or no one.
fn project_agent_added(value: &Value) -> Result<(), AdapterError> {
    let [added_by, _] = fields(value, "project agent added")?;
    optional_person_id(added_by, "project agent added by")
}

/// A custom field value holds at most one scalar kind, or person entries and no scalar.
fn validate_field_value(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group == value_group::IDENTITY {
        return required_identity(value, "project custom field value identity");
    }
    if group != value_group::VALUE {
        return Ok(());
    }
    let [
        text,
        number,
        date,
        checkbox,
        Field::Blob(options),
        Field::Blob(people),
    ] = fields(value, "project custom field value")?
    else {
        return Err(AdapterError("project custom field value"));
    };
    let present = [text, number, date, checkbox]
        .iter()
        .filter(|field| !matches!(field, Field::Null))
        .count();
    if present > 1 {
        return Err(AdapterError("project custom field value"));
    }
    match checkbox {
        Field::Null | Field::Integer(0 | 1) => {}
        _ => return Err(AdapterError("project custom field checkbox")),
    }
    let rows = codec::decode(&OPTION_VALUES, options)
        .map_err(|_| AdapterError("project custom field options"))?;
    if rows
        .iter()
        .all(|row| matches!(row.fields.as_slice(), [Field::Text(_)]))
    {
        validate_person_entries(people, present)
    } else {
        Err(AdapterError("project custom field option"))
    }
}

/// Person entries each name a person id or an agent participant id or hold a non-blank outside
/// name, and stand alone in a value that holds no scalar.
fn validate_person_entries(people: &[u8], scalars: usize) -> Result<(), AdapterError> {
    let rows = codec::decode(&PERSON_VALUES, people)
        .map_err(|_| AdapterError("project custom field people"))?;
    if !rows.is_empty() && scalars > 0 {
        return Err(AdapterError("project custom field value"));
    }
    let valid = rows.iter().all(|row| match row.fields.as_slice() {
        [Field::Text(id), Field::Null, Field::Null] => ganbaru_contacts::is_contact_id(id),
        [Field::Null, Field::Text(id), Field::Null] => is_agent_participant_key(id),
        [Field::Null, Field::Null, Field::Text(name)] => {
            !name.trim().is_empty() && name.chars().count() <= MAX_PERSON_NAME_CHARS
        }
        _ => false,
    });
    if valid {
        Ok(())
    } else {
        Err(AdapterError("project custom field person"))
    }
}

/// A custom emoji asset is one managed file directly under the project icon folder.
fn validate_emoji(group: GroupId, value: &Value) -> Result<(), AdapterError> {
    if group != emoji_group::ASSET {
        return Ok(());
    }
    emoji_asset(value).map(|_| ())
}

impl DomainAdapter for ProjectsAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn asset_groups(&self, table: TableId) -> &'static [GroupId] {
        match table {
            GROUPS_TABLE => &[group_group::IMAGE],
            PROJECTS_TABLE => &[project_group::IMAGE],
            EMOJIS_TABLE => &[emoji_group::ASSET],
            _ => &[],
        }
    }

    fn asset_refs(
        &self,
        table: TableId,
        group: GroupId,
        value: &Value,
    ) -> Result<Vec<AssetRef>, AdapterError> {
        let asset = match table {
            GROUPS_TABLE if group == group_group::IMAGE => {
                image_asset(value, "project group image")?
            }
            PROJECTS_TABLE if group == project_group::IMAGE => image_asset(value, "project image")?,
            EMOJIS_TABLE if group == emoji_group::ASSET => Some(emoji_asset(value)?),
            _ => None,
        };
        Ok(asset.into_iter().collect())
    }

    fn derived(
        &self,
        _table: TableId,
        _group: GroupId,
        _value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        Ok(Vec::new())
    }

    fn forced_groups(
        &self,
        table: TableId,
        winners: &[(GroupId, &Value)],
    ) -> Result<Vec<(GroupId, Value)>, AdapterError> {
        match table {
            FOLDERS_TABLE => forced_folder_groups(winners),
            _ => Ok(Vec::new()),
        }
    }

    fn priority(&self, _table: TableId, _group: GroupId, _value: &Value) -> u8 {
        0
    }

    fn validate_row(
        &self,
        table: TableId,
        row: &RowKey,
        groups: &[GroupValue],
    ) -> Result<(), AdapterError> {
        match table {
            FOLDERS_TABLE => validate_folder_row(row, groups),
            _ => Ok(()),
        }
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        match table {
            GROUPS_TABLE if group == group_group::IMAGE => {
                image_asset(value, "project group image").map(|_| ())
            }
            PROJECTS_TABLE => validate_project(group, value),
            EVENT_DEFAULTS_TABLE => validate_event_defaults_row(group, value),
            FOLDERS_TABLE => validate_folder(group, value),
            STATUSES_TABLE if group == status_group::KIND => validate_status_kind(value),
            SECTIONS_TABLE if group == section_group::LIFECYCLE => {
                validate_section_lifecycle(value)
            }
            PRIORITIES_TABLE if group == priority_group::IDENTITY => {
                required_identity(value, "project priority identity")
            }
            TASKS_TABLE => validate_task(group, value),
            CHECKLIST_TABLE => Ok(()),
            DEPENDENCIES_TABLE if group == dependency_group::IDENTITY => {
                let [blocking, blocked] = fields(value, "project dependency")?;
                required(blocking, "project dependency blocking task")?;
                required(blocked, "project dependency blocked task")?;
                if blocking == blocked {
                    Err(AdapterError("project dependency on itself"))
                } else {
                    Ok(())
                }
            }
            DEPENDENCIES_TABLE if group == dependency_group::KIND => {
                let [kind] = fields(value, "project dependency type")?;
                one_of(kind, allowed::DEPENDENCY_TYPES, "project dependency type")
            }
            TAG_LINKS_TABLE if group == tag_link_group::IDENTITY => {
                required_identity(value, "project task tag identity")
            }
            FIELDS_TABLE if group == field_group::CREATED => {
                let [project, field_type, _] = fields(value, "project custom field")?;
                required(project, "project custom field project")?;
                one_of(
                    field_type,
                    allowed::FIELD_TYPES,
                    "project custom field type",
                )
            }
            FIELDS_TABLE if group == field_group::ICON => match fields(value, "field icon")? {
                [Field::Null] => Ok(()),
                [Field::Text(icon)]
                    if icon.len() > FIELD_ICON_PREFIX.len()
                        && icon.starts_with(FIELD_ICON_PREFIX) =>
                {
                    Ok(())
                }
                _ => Err(AdapterError("project custom field icon")),
            },
            VALUES_TABLE => validate_field_value(group, value),
            CHANGE_EVENTS_TABLE if group == change_event_group::CREATED => {
                let [task, event_type, _, _, _, _, actor, _] =
                    fields(value, "project task change event")?;
                required(task, "project task change event task")?;
                one_of(
                    event_type,
                    allowed::CHANGE_EVENT_TYPES,
                    "project task change event type",
                )?;
                optional_person_id(actor, "project task change event actor")
            }
            TASK_PEOPLE_TABLE if group == task_person_group::IDENTITY => {
                task_person_identity(value)
            }
            AGENTS_TABLE if group == project_agent_group::IDENTITY => project_agent_identity(value),
            AGENTS_TABLE if group == project_agent_group::ADDED => project_agent_added(value),
            VIEW_PREFERENCES_TABLE if group == view_preference_group::IDENTITY => {
                required_identity(value, "project view preference identity")
            }
            EMOJIS_TABLE => validate_emoji(group, value),
            _ => Ok(()),
        }
    }

    fn presentation(&self, table: TableId, values: &[(GroupId, Value)]) -> Presentation {
        let mut presentation = Presentation::default();
        let title_group = match table {
            GROUPS_TABLE => group_group::NAME,
            PROJECTS_TABLE => project_group::NAME,
            SECTIONS_TABLE => section_group::NAME,
            STATUSES_TABLE => status_group::NAME,
            TASKS_TABLE => task_group::TITLE,
            _ => return presentation,
        };
        for (group, value) in values {
            let [Field::Text(text)] = value.fields() else {
                continue;
            };
            if *group == title_group {
                presentation.title = text.trim_matches(' ').to_string();
            } else if table == TASKS_TABLE && *group == task_group::DESCRIPTION {
                presentation.preview = preview_text(text);
            }
        }
        presentation
    }
}

/// Characters of a task description kept as a recovery preview.
const PREVIEW_CHARS: usize = 160;

/// A description as one line of at most [`PREVIEW_CHARS`] characters, whitespace collapsed.
fn preview_text(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(PREVIEW_CHARS)
        .collect()
}

/// Reports every Projects row a materialization changed, with its table name as the topic and
/// its row key as the key, so the app refreshes open Projects views and task reminders. It
/// rebuilds nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProjectsHook;

impl MaterializeHook for ProjectsHook {
    /// Projects derive nothing: the hook only reports changes.
    fn rebuild_all<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        _table: &'static TableSpec,
        _changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(std::future::ready(Ok(())))
    }

    fn after_materialize<'a>(
        &'a self,
        _conn: &'a mut SqliteConnection,
        table: &'static TableSpec,
        changed_keys: &'a [String],
        changes: &'a mut dyn ChangeSink,
    ) -> HookFuture<'a> {
        Box::pin(async move {
            for key in changed_keys {
                changes.report(table.name, key.clone());
            }
            Ok(())
        })
    }
}

/// `hooks` with [`ProjectsHook`] registered for every Projects table.
pub fn with_hooks(hooks: Hooks) -> Hooks {
    DOMAIN.tables.iter().fold(hooks, |hooks, table| {
        hooks.with(table.id, Box::new(ProjectsHook))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::OwnedRow;

    fn text(value: &str) -> Field {
        Field::Text(value.to_string())
    }

    fn value(fields: Vec<Field>) -> Value {
        Value::new(fields).unwrap()
    }

    fn schedule(fields: [Field; 7]) -> Value {
        value(fields.to_vec())
    }

    #[test]
    fn recovery_titles_come_from_the_name_or_title_of_each_root_table() {
        let adapter = ProjectsAdapter;
        for (table, group) in [
            (GROUPS_TABLE, group_group::NAME),
            (PROJECTS_TABLE, project_group::NAME),
            (SECTIONS_TABLE, section_group::NAME),
            (STATUSES_TABLE, status_group::NAME),
            (TASKS_TABLE, task_group::TITLE),
        ] {
            let presented = adapter.presentation(table, &[(group, value(vec![text(" Launch ")]))]);
            assert_eq!(presented.title, "Launch", "table {}", table.0);
        }
        assert_eq!(
            adapter.presentation(
                DEPENDENCIES_TABLE,
                &[(project_group::NAME, value(vec![text("x")]))]
            ),
            Presentation::default()
        );
    }

    #[test]
    fn a_task_preview_is_its_description_on_one_bounded_line() {
        let adapter = ProjectsAdapter;
        let description = format!("First line\n\n  second   line {}", "x".repeat(400));
        let presented = adapter.presentation(
            TASKS_TABLE,
            &[
                (task_group::TITLE, value(vec![text("Ship")])),
                (task_group::DESCRIPTION, value(vec![text(&description)])),
            ],
        );
        assert_eq!(presented.title, "Ship");
        assert!(presented.preview.starts_with("First line second line x"));
        assert_eq!(presented.preview.chars().count(), PREVIEW_CHARS);
        let project = adapter.presentation(
            PROJECTS_TABLE,
            &[(task_group::DESCRIPTION, value(vec![text("ignored")]))],
        );
        assert_eq!(project.preview, "");
    }

    #[test]
    fn clock_times_accept_only_a_24_hour_minute() {
        assert!(is_clock_time("00:00"));
        assert!(is_clock_time("23:59"));
        assert!(!is_clock_time("24:00"));
        assert!(!is_clock_time("12:60"));
        assert!(!is_clock_time("1:30"));
        assert!(!is_clock_time("12-30"));
    }

    #[test]
    fn schedules_need_a_date_for_each_time_and_reminder() {
        let dated = schedule([
            text("2026-10-01"),
            text("09:30"),
            Field::Integer(15),
            Field::Null,
            Field::Null,
            Field::Null,
            text("2026-10-02"),
        ]);
        assert!(validate_schedule(&dated).is_ok());
        let undated_time = schedule([
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
            text("09:30"),
            Field::Null,
            Field::Null,
        ]);
        assert!(validate_schedule(&undated_time).is_err());
        let undated_reminder = schedule([
            Field::Null,
            Field::Null,
            Field::Integer(5),
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
        ]);
        assert!(validate_schedule(&undated_reminder).is_err());
        let reversed = schedule([
            text("2026-10-02"),
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
            text("2026-10-01"),
        ]);
        assert!(validate_schedule(&reversed).is_err());
    }

    #[test]
    fn pomodoro_defaults_follow_their_mode() {
        let preset = value(vec![
            text("preset"),
            text("deep"),
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
        ]);
        assert!(validate_pomodoro_defaults(&preset).is_ok());
        let custom = value(vec![
            text("custom"),
            Field::Null,
            Field::Integer(50),
            Field::Integer(10),
            Field::Integer(20),
            Field::Integer(3),
        ]);
        assert!(validate_pomodoro_defaults(&custom).is_ok());
        let partial = value(vec![
            text("custom"),
            Field::Null,
            Field::Integer(50),
            Field::Null,
            Field::Integer(20),
            Field::Integer(3),
        ]);
        assert!(validate_pomodoro_defaults(&partial).is_err());
        let stray_preset = value(vec![
            text("none"),
            text("deep"),
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Null,
        ]);
        assert!(validate_pomodoro_defaults(&stray_preset).is_err());
    }

    #[test]
    fn managed_folder_path_must_name_one_portable_folder() {
        let adapter = ProjectsAdapter;
        let admits = |project: &str, kind: &str, path: Field| {
            let created = value(vec![
                text(project),
                text(kind),
                path,
                Field::Integer(0),
                text("2027-01-02T00:00:00.000Z"),
            ]);
            adapter
                .validate(FOLDERS_TABLE, folder_group::CREATED, &created)
                .is_ok()
        };

        for named in [
            "projects/project",
            "projects/Thesis",
            "projects/Año nuevo 2",
            "projects/a..b",
        ] {
            assert!(admits("project", "managed", text(named)), "{named}");
        }
        assert!(admits("project", "external", Field::Null));
        assert!(!admits("project", "managed", Field::Null));
        assert!(!admits("project", "external", text("projects/project")));
        for unusable in [
            "",
            "x",
            "..",
            "project",
            "projects",
            "projects/",
            "projects/project/nested",
            "projects/project/",
            "./projects/project",
            "/projects/project",
            "projects/../project",
            "projects/..",
            "projects\\project",
            "projects/project:one",
            "projects/CON",
            "projects/trailing.",
            "projects/ leading",
            "projects/right\u{202E}left",
            "assets/project",
        ] {
            assert!(!admits("project", "managed", text(unusable)), "{unusable}");
        }
        for hidden in [".opencode", ".grok", ".git"] {
            assert!(
                !admits("project", "managed", text(&format!("projects/{hidden}"))),
                "{hidden}"
            );
        }
    }

    #[test]
    fn folder_key_must_match_its_kind_and_project() {
        let adapter = ProjectsAdapter;
        let admits = |key: &str, project: &str, kind: &str| {
            let path = if kind == MANAGED_FOLDER_KIND {
                text(&format!("projects/{project}"))
            } else {
                Field::Null
            };
            let created = GroupValue::new(
                FOLDERS_TABLE,
                folder_group::CREATED,
                value(vec![
                    text(project),
                    text(kind),
                    path,
                    Field::Integer(0),
                    text("2027-01-02T00:00:00.000Z"),
                ]),
            );
            adapter
                .validate_row(FOLDERS_TABLE, &RowKey::new(key).unwrap(), &[created])
                .is_ok()
        };

        assert!(admits("working-folder:project", "project", "managed"));
        let external = "working-folder:external:0f8e2c4a-6b1d-4e3f-9a7c-5d2b8e1f0a63";
        assert!(admits(external, "project", "external"));
        assert!(admits("folder-external", "project", "external"));

        assert!(!admits("working-folder:project", "other", "managed"));
        assert!(!admits("working-folder:extra", "project", "managed"));
        assert!(!admits(external, "project", "managed"));
        assert!(!admits("working-folder:project", "project", "external"));
        assert!(!admits("working-folder:project", "other", "external"));
    }

    #[test]
    fn folder_timestamps_accept_only_rfc3339_utc() {
        let adapter = ProjectsAdapter;
        let created_group = |created_at: &str| {
            value(vec![
                text("project"),
                text("external"),
                Field::Null,
                Field::Integer(10),
                text(created_at),
            ])
        };
        let register = |timestamp: &str| value(vec![text(timestamp)]);
        for valid in [
            "2027-01-02T00:00:00.000Z",
            "2027-01-02T00:00:00Z",
            "2027-01-02T00:00:00.000+00:00",
        ] {
            for (group, value) in [
                (folder_group::CREATED, created_group(valid)),
                (folder_group::ARCHIVED, register(valid)),
                (folder_group::UPDATED, register(valid)),
            ] {
                assert!(adapter.validate(FOLDERS_TABLE, group, &value).is_ok());
            }
        }
        for invalid in [
            "not a timestamp at all",
            "2027-01-02T00:00:00.000",
            "2027-01-02T00:00:00.000+01:00",
            "2027-13-02T00:00:00.000Z",
            "2027-01-02 00:00:00.000Z",
            "2027-01-02t00:00:00.000Z",
            "2027-01-02T00:00:00.000z",
            "2027-01-02T23:59:60.000Z",
        ] {
            for (group, value) in [
                (folder_group::CREATED, created_group(invalid)),
                (folder_group::ARCHIVED, register(invalid)),
                (folder_group::UPDATED, register(invalid)),
            ] {
                assert!(
                    adapter.validate(FOLDERS_TABLE, group, &value).is_err(),
                    "{invalid}"
                );
            }
        }
        let unarchived = value(vec![Field::Null]);
        assert!(
            adapter
                .validate(FOLDERS_TABLE, folder_group::ARCHIVED, &unarchived)
                .is_ok()
        );
        assert!(
            adapter
                .validate(FOLDERS_TABLE, folder_group::UPDATED, &unarchived)
                .is_err()
        );
    }

    #[test]
    fn only_a_managed_folder_has_its_archive_forced_null() {
        let adapter = ProjectsAdapter;
        let created_group = |kind: &str, path: Field| {
            value(vec![
                text("project"),
                text(kind),
                path,
                Field::Integer(0),
                text("2027-01-02T00:00:00.000Z"),
            ])
        };
        let managed = created_group("managed", text("projects/project"));
        let external = created_group("external", Field::Null);
        let archived = value(vec![text("2027-01-02T00:00:00.000Z")]);
        let forced = |table: TableId, created: &Value| {
            adapter
                .forced_groups(
                    table,
                    &[
                        (folder_group::CREATED, created),
                        (folder_group::ARCHIVED, &archived),
                    ],
                )
                .unwrap()
        };

        assert_eq!(
            forced(FOLDERS_TABLE, &managed),
            [(folder_group::ARCHIVED, value(vec![Field::Null]))]
        );
        assert!(forced(FOLDERS_TABLE, &external).is_empty());
        assert!(forced(PROJECTS_TABLE, &managed).is_empty());
        assert!(
            adapter
                .forced_groups(FOLDERS_TABLE, &[(folder_group::ARCHIVED, &archived)])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn custom_field_values_hold_at_most_one_scalar() {
        let adapter = ProjectsAdapter;
        let blob = Field::Blob(codec::encode(&OPTION_VALUES, &[]).unwrap());
        let no_people = Field::Blob(codec::encode(&PERSON_VALUES, &[]).unwrap());
        let single = value(vec![
            text("note"),
            Field::Null,
            Field::Null,
            Field::Null,
            blob.clone(),
            no_people.clone(),
        ]);
        assert!(
            adapter
                .validate(VALUES_TABLE, value_group::VALUE, &single)
                .is_ok()
        );
        let double = value(vec![
            text("note"),
            Field::Integer(3),
            Field::Null,
            Field::Null,
            blob,
            no_people,
        ]);
        assert!(
            adapter
                .validate(VALUES_TABLE, value_group::VALUE, &double)
                .is_err()
        );
    }

    const PERSON: &str = "person:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn person_value(scalar: Field, entries: &[OwnedRow]) -> Value {
        value(vec![
            scalar,
            Field::Null,
            Field::Null,
            Field::Null,
            Field::Blob(codec::encode(&OPTION_VALUES, &[]).unwrap()),
            Field::Blob(codec::encode(&PERSON_VALUES, entries).unwrap()),
        ])
    }

    const AGENT: &str = "agent:0123456789abcdef0123456789abcdef";

    fn member(id: &str) -> OwnedRow {
        OwnedRow::flat(vec![text(id), Field::Null, Field::Null])
    }

    fn agent(id: &str) -> OwnedRow {
        OwnedRow::flat(vec![Field::Null, text(id), Field::Null])
    }

    fn outside(name: &str) -> OwnedRow {
        OwnedRow::flat(vec![Field::Null, Field::Null, text(name)])
    }

    #[test]
    fn person_values_hold_members_agents_and_outside_names_alone() {
        let adapter = ProjectsAdapter;
        let check = |value: &Value| adapter.validate(VALUES_TABLE, value_group::VALUE, value);
        assert!(
            check(&person_value(
                Field::Null,
                &[member(PERSON), agent(AGENT), outside("Dana")]
            ))
            .is_ok()
        );
        assert!(
            check(&person_value(
                Field::Null,
                &[outside(&"n".repeat(MAX_PERSON_NAME_CHARS))]
            ))
            .is_ok()
        );
        for bad in [
            vec![member("not-a-person")],
            vec![member(AGENT)],
            vec![agent(PERSON)],
            vec![agent("agent:short")],
            vec![outside("  ")],
            vec![OwnedRow::flat(vec![
                text(PERSON),
                Field::Null,
                text("Dana"),
            ])],
            vec![OwnedRow::flat(vec![text(PERSON), text(AGENT), Field::Null])],
            vec![OwnedRow::flat(vec![Field::Null, Field::Null, Field::Null])],
        ] {
            assert!(check(&person_value(Field::Null, &bad)).is_err());
        }
        assert!(check(&person_value(text("note"), &[member(PERSON)])).is_err());
    }

    #[test]
    fn project_agents_name_a_project_an_agent_and_who_added_it() {
        let adapter = ProjectsAdapter;
        let identity = |project: Field, agent: Field| value(vec![project, agent]);
        let added = |person: Field| value(vec![person, text("2026-12-04T00:00:00.000Z")]);
        let check_identity = |candidate: &Value| {
            adapter.validate(AGENTS_TABLE, project_agent_group::IDENTITY, candidate)
        };
        let check_added = |candidate: &Value| {
            adapter.validate(AGENTS_TABLE, project_agent_group::ADDED, candidate)
        };
        assert!(check_identity(&identity(text("project-a"), text(AGENT))).is_ok());
        for bad in [text(PERSON), text("agent:short"), Field::Null] {
            assert!(check_identity(&identity(text("project-a"), bad)).is_err());
        }
        assert!(check_identity(&identity(Field::Null, text(AGENT))).is_err());
        assert!(check_added(&added(text(PERSON))).is_ok());
        assert!(check_added(&added(Field::Null)).is_ok());
        assert!(check_added(&added(text(AGENT))).is_err());
    }

    #[test]
    fn task_people_name_a_task_a_known_role_and_a_person_or_an_agent() {
        let adapter = ProjectsAdapter;
        let (table, group) = (TASK_PEOPLE_TABLE, task_person_group::IDENTITY);
        let identity =
            |task: Field, role: Field, participant: Field| value(vec![task, role, participant]);
        for role in ["assignee", "reviewer"] {
            for participant in [PERSON, AGENT] {
                assert!(
                    adapter
                        .validate(
                            table,
                            group,
                            &identity(text("task-a"), text(role), text(participant))
                        )
                        .is_ok()
                );
            }
            for bad in [text("not-a-person"), text("agent:short"), Field::Null] {
                assert!(
                    adapter
                        .validate(table, group, &identity(text("task-a"), text(role), bad))
                        .is_err()
                );
            }
            assert!(
                adapter
                    .validate(
                        table,
                        group,
                        &identity(Field::Null, text(role), text(PERSON))
                    )
                    .is_err()
            );
        }
        for bad_role in [text("owner"), text(""), Field::Null] {
            assert!(
                adapter
                    .validate(
                        table,
                        group,
                        &identity(text("task-a"), bad_role, text(PERSON))
                    )
                    .is_err()
            );
        }
    }

    #[test]
    fn change_event_actors_are_null_or_person_ids() {
        let adapter = ProjectsAdapter;
        let event = |actor: Field| {
            value(vec![
                text("task-a"),
                text("created"),
                Field::Null,
                Field::Null,
                Field::Null,
                Field::Null,
                actor,
                text("2026-01-01T00:00:00.000Z"),
            ])
        };
        for good in [Field::Null, text(PERSON)] {
            assert!(
                adapter
                    .validate(
                        CHANGE_EVENTS_TABLE,
                        change_event_group::CREATED,
                        &event(good)
                    )
                    .is_ok()
            );
        }
        assert!(
            adapter
                .validate(
                    CHANGE_EVENTS_TABLE,
                    change_event_group::CREATED,
                    &event(text("someone"))
                )
                .is_err()
        );
    }

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// An image group value of `path` and `size` with the crop that fills the square.
    fn image(path: Field, size: Field) -> Value {
        value(vec![
            path,
            size,
            Field::Integer(IMAGE_UNIT / 2),
            Field::Integer(IMAGE_UNIT / 2),
            Field::Integer(IMAGE_UNIT),
            Field::Integer(1),
        ])
    }

    #[test]
    fn an_image_has_its_path_and_size_together() {
        let adapter = ProjectsAdapter;
        let path = text(&icon_path(DIGEST, "image/png").unwrap());
        for (table, group) in [
            (GROUPS_TABLE, group_group::IMAGE),
            (PROJECTS_TABLE, project_group::IMAGE),
        ] {
            for valid in [
                image(path.clone(), Field::Integer(10)),
                image(Field::Null, Field::Null),
            ] {
                assert!(adapter.validate(table, group, &valid).is_ok());
            }
            for invalid in [
                image(path.clone(), Field::Null),
                image(Field::Null, Field::Integer(10)),
                image(text("lucide:folder"), Field::Integer(10)),
                value(vec![path.clone(), Field::Integer(10)]),
            ] {
                assert!(adapter.validate(table, group, &invalid).is_err());
            }
        }
    }

    #[test]
    fn icon_paths_round_trip_every_content_type() {
        for content_type in ICON_CONTENT_TYPES {
            let path = icon_path(DIGEST, content_type).unwrap();
            let file = parse_icon_path(&path).unwrap();
            assert_eq!(file.sha256, DIGEST);
            assert_eq!(file.content_type, content_type);
        }
        assert!(icon_path(DIGEST, "image/gif").is_err());
    }

    #[test]
    fn icon_paths_refuse_foreign_and_non_canonical_paths() {
        for path in [
            format!("project-icons/{}.png", DIGEST.to_uppercase()),
            format!("project-icons/{DIGEST}.jpeg"),
            format!("project-icons/{DIGEST}.gif"),
            format!("project-icons/{DIGEST}.svg"),
            format!("project-icons/nested/{DIGEST}.png"),
            format!("project-icons/../{DIGEST}.png"),
            format!("music/artwork/{DIGEST}.png"),
            format!("/project-icons/{DIGEST}.png"),
            format!(" project-icons/{DIGEST}.png"),
            format!("asset:project-icons/{DIGEST}.png"),
            "project-icons/abcdef.png".to_string(),
            "project-icons/".to_string(),
        ] {
            assert!(parse_icon_path(&path).is_err(), "{path} parsed");
        }
    }

    #[test]
    fn asset_refs_name_the_image_and_emoji_files() {
        let adapter = ProjectsAdapter;
        let path = icon_path(DIGEST, "image/webp").unwrap();
        for (table, group) in [
            (GROUPS_TABLE, group_group::IMAGE),
            (PROJECTS_TABLE, project_group::IMAGE),
        ] {
            assert_eq!(adapter.asset_groups(table), &[group]);
            let refs = adapter
                .asset_refs(table, group, &image(text(&path), Field::Integer(42)))
                .unwrap();
            assert_eq!(refs.len(), 1);
            assert_eq!(refs[0].class(), &ICON_CLASS);
            assert_eq!(refs[0].sha256(), DIGEST);
            assert_eq!(refs[0].content_type(), "image/webp");
            assert_eq!(refs[0].byte_size(), 42);
            let none = image(Field::Null, Field::Null);
            assert!(adapter.asset_refs(table, group, &none).unwrap().is_empty());
            let foreign = image(
                text(&format!("music/artwork/{DIGEST}.png")),
                Field::Integer(42),
            );
            assert!(adapter.asset_refs(table, group, &foreign).is_err());
            assert!(adapter.validate(table, group, &foreign).is_err());
        }

        assert_eq!(adapter.asset_groups(EMOJIS_TABLE), &[emoji_group::ASSET]);
        let emoji = value(vec![text(&path), Field::Integer(7)]);
        let refs = adapter
            .asset_refs(EMOJIS_TABLE, emoji_group::ASSET, &emoji)
            .unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].byte_size(), 7);
        for invalid in [
            value(vec![text(&format!("asset:{path}")), Field::Integer(7)]),
            value(vec![text("project-icons/../escape.png"), Field::Integer(7)]),
            value(vec![text(&path), Field::Null]),
        ] {
            assert!(
                adapter
                    .asset_refs(EMOJIS_TABLE, emoji_group::ASSET, &invalid)
                    .is_err()
            );
            assert!(
                adapter
                    .validate(EMOJIS_TABLE, emoji_group::ASSET, &invalid)
                    .is_err()
            );
        }
        assert!(adapter.asset_groups(TASKS_TABLE).is_empty());
    }

    #[test]
    fn image_files_respect_the_class_bound() {
        let adapter = ProjectsAdapter;
        let path = text(&icon_path(DIGEST, "image/png").unwrap());
        let largest = image(
            path.clone(),
            Field::Integer(i64::from(ICON_CLASS.max_bytes)),
        );
        assert!(
            adapter
                .asset_refs(PROJECTS_TABLE, project_group::IMAGE, &largest)
                .is_ok()
        );
        for size in [0, i64::from(ICON_CLASS.max_bytes) + 1, -1] {
            let invalid = image(path.clone(), Field::Integer(size));
            assert!(
                adapter
                    .asset_refs(PROJECTS_TABLE, project_group::IMAGE, &invalid)
                    .is_err()
            );
        }
    }

    #[test]
    fn dependencies_never_block_themselves() {
        let adapter = ProjectsAdapter;
        let edge = value(vec![text("a"), text("a")]);
        assert!(
            adapter
                .validate(DEPENDENCIES_TABLE, dependency_group::IDENTITY, &edge)
                .is_err()
        );
    }

    #[test]
    fn status_kind_mirrors_the_table_check() {
        let adapter = ProjectsAdapter;
        let kind =
            |category: &str, terminal: i64| value(vec![text(category), Field::Integer(terminal)]);
        for valid in [
            kind("not_started", 0),
            kind("active", 0),
            kind("blocked", 0),
            kind("done", 1),
        ] {
            adapter
                .validate(STATUSES_TABLE, status_group::KIND, &valid)
                .unwrap();
        }
        for invalid in [
            kind("done", 0),
            kind("blocked", 1),
            kind("active", 1),
            kind("done", 2),
            kind("finished", 1),
            value(vec![text("done"), Field::Null]),
        ] {
            assert!(
                adapter
                    .validate(STATUSES_TABLE, status_group::KIND, &invalid)
                    .is_err(),
                "{invalid:?} should be held invalid"
            );
        }
    }

    #[test]
    fn section_lifecycle_mirrors_the_table_check() {
        let adapter = ProjectsAdapter;
        let at = || text("2026-11-22T00:00:00.000Z");
        for valid in [
            value(vec![Field::Null, Field::Null]),
            value(vec![at(), Field::Null]),
            value(vec![Field::Null, at()]),
        ] {
            adapter
                .validate(SECTIONS_TABLE, section_group::LIFECYCLE, &valid)
                .unwrap();
        }
        let both = value(vec![at(), at()]);
        assert!(
            adapter
                .validate(SECTIONS_TABLE, section_group::LIFECYCLE, &both)
                .is_err()
        );
    }
}
