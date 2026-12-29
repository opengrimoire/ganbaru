//! Distraction rules and usage adapter: value checks the column types cannot express, recovery
//! titles, and the hook that reports rule changes so the app republishes what its blockers read.

use std::collections::HashSet;

use ganbaru_sync_contracts::{Field, GroupId, GroupValue, RowKey, TableId, Value};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;

use crate::adapter::{AdapterError, DomainAdapter, Presentation};
use crate::codec;
use crate::hooks::{ChangeSink, HookFuture, Hooks, MaterializeHook};
use crate::manifest::TableSpec;
use crate::manifest::vault::distractions::{
    ADAPTER, APP_LIST_RULES_TABLE, APP_RULES_TABLE, BLOCK_EVENTS_TABLE, BLOCK_RULE_SNAPSHOTS,
    CUSTOM_CATEGORIES_TABLE, DEVICE_APPS_TABLE, DOMAIN, HOST_RULES_TABLE, LIMIT_CATEGORIES_TABLE,
    LIMIT_ENTRIES, SETTINGS_TABLE, USAGE_LIMITS_TABLE, USAGE_TOTALS_TABLE, app_group,
    app_list_group, block_event_group, custom_category_group, device_apps_group, host_group,
    limit_category_group, limit_group, settings_group, usage_total_group,
};

/// Most characters of an enumerated value: a mode, list kind, or platform.
pub const MAX_ENUM_CHARS: usize = 16;

/// Most characters of a category, custom category, limit, or limit entry id.
pub const MAX_ID_CHARS: usize = 80;

/// Most characters of a host name.
pub const MAX_HOST_CHARS: usize = 253;

/// Most characters of a custom category name.
pub const MAX_CATEGORY_NAME_CHARS: usize = 60;

/// Most characters of an app name or a limit entry name.
pub const MAX_APP_NAME_CHARS: usize = 80;

/// Most characters of a usage limit or limit entry name.
pub const MAX_LIMIT_NAME_CHARS: usize = 80;

/// Most bytes of a usage limit name or source text. The limit parser refuses a whole configuration
/// past this bound, so admission and load refuse the single name or source first.
pub const MAX_LIMIT_TEXT_BYTES: usize = 512;

/// Fewest characters of an Android package name: two one-letter segments and a dot.
pub const MIN_PACKAGE_CHARS: usize = 3;

/// Most characters of an Android package name.
pub const MAX_PACKAGE_CHARS: usize = 255;

/// Most characters of an app rule identity: a package name or a lowercase desktop name.
pub const MAX_APP_IDENTITY_CHARS: usize = MAX_PACKAGE_CHARS;

/// Most desktop process names one app rule or limit entry matches.
pub const MAX_MATCH_NAMES: usize = 64;

/// Most characters of the JSON array of desktop match names: every name escaped in full.
pub const MAX_MATCH_NAMES_JSON_CHARS: usize = 2 + MAX_MATCH_NAMES * (2 * MAX_APP_NAME_CHARS + 3);

/// Most apps of one phone's shared list, the native limit on listed apps.
pub const MAX_DEVICE_APPS: usize = 512;

/// Most characters of the JSON array of one phone's apps. Writers keep the text within as many
/// bytes and leave out the apps past it.
pub const MAX_DEVICE_APPS_JSON_CHARS: usize = 128 * 1024;

/// Largest event palette index of a limit entry color.
pub const MAX_COLOR: i64 = 31;

/// Most entries of one usage limit, the native limit on entries of every limit together.
pub const MAX_LIMIT_ENTRIES: usize = 2_000;

/// Largest daily budget in minutes.
pub const MAX_MINUTES_PER_DAY: i64 = 1_440;

/// Largest weekly budget in minutes.
pub const MAX_MINUTES_PER_WEEK: i64 = 10_080;

/// Most characters of a usage source key: a host, a desktop app name, or a package name.
pub const MAX_USAGE_SOURCE_KEY_CHARS: usize = MAX_PACKAGE_CHARS;

/// Most characters of a usage display name, as sample normalization truncates it.
pub const MAX_USAGE_LABEL_CHARS: usize = 120;

/// Characters of a `yyyy-mm-dd` local date.
pub const USAGE_DATE_CHARS: usize = 10;

/// Most seconds one usage total holds: a 25-hour local day, which a daylight saving change can
/// produce. Overlapping samples cannot push a total past one day of wall time.
pub const MAX_USAGE_DAY_SECONDS: i64 = 25 * 60 * 60;

/// Usage source types: a website host, a desktop app, or a mobile app package.
pub const USAGE_SOURCE_TYPES: &[&str] = &["website", "desktop-app", "mobile-app"];

/// Most characters of an enumerated block event or rule snapshot value.
pub const MAX_BLOCK_ENUM_CHARS: usize = 32;

/// Most characters of a free block event or rule snapshot text: a source key, label, or id.
/// One snapshot row of every such column stays within one blob field.
pub const MAX_BLOCK_TEXT_CHARS: usize = 1_024;

/// Block event source types.
pub const BLOCK_SOURCE_TYPES: &[&str] = &["browser", "desktop_app", "mobile_app"];

/// Focus phases a block event records, including the pause kinds.
pub const BLOCK_PHASES: &[&str] = &[
    "focus",
    "short_break",
    "long_break",
    "manual_pause",
    "idle_pause",
    "suspend_pause",
];

/// Block event decisions.
pub const BLOCK_DECISIONS: &[&str] = &[
    "blocked",
    "temporary_allowed",
    "false_positive_reported",
    "limit_exhausted",
];

/// Rule kinds a block event's rule snapshot names.
pub const SNAPSHOT_RULE_KINDS: &[&str] = &[
    "domain",
    "url_pattern",
    "category",
    "custom_category",
    "usage_limit",
    "desktop_app",
    "mobile_app",
];

/// Blocker modes a block event's rule snapshot names.
pub const SNAPSHOT_BLOCKER_MODES: &[&str] = &["blacklist", "whitelist", "limit"];

/// Change notice topic of a replicated rule table; the notice key is the table name.
pub const RULES_TOPIC: &str = "distractions_rules";

/// Blocking modes of the settings row.
pub const MODES: &[&str] = &["blacklist", "whitelist"];

/// Host lists: the three global lists and the hosts of a custom category.
pub const HOST_LIST_KINDS: &[&str] = &["blocked", "exception", "allowed", "category"];

/// List kind of a custom category host, whose scope is the category id.
pub const CATEGORY_LIST_KIND: &str = "category";

/// Lists an app list rule belongs to: the apps of a custom category, or the apps no category
/// covers.
pub const APP_LIST_KINDS: &[&str] = &[EXCEPTION_LIST_KIND, CATEGORY_LIST_KIND];

/// The list of what a category leaves out.
pub const EXCEPTION_LIST_KIND: &str = "exception";

/// Platforms of an app rule.
pub const APP_PLATFORMS: &[&str] = &["desktop", MOBILE_PLATFORM];

/// Platform of an app rule whose identity is an Android package name.
pub const MOBILE_PLATFORM: &str = "mobile";

/// Whether `host` is a normalized host rule: lowercase ASCII labels of letters, digits, and
/// inner hyphens joined by dots, as rule normalization writes them.
pub fn is_rule_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST_CHARS
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

/// Whether `value` is an Android package name: at least two dotted segments, each starting with
/// an ASCII letter and using ASCII letters, digits, and underscores. Sync admission, rule writers,
/// and Guardian share this one grammar, which the native plugin mirrors.
pub fn is_android_package_name(value: &str) -> bool {
    (MIN_PACKAGE_CHARS..=MAX_PACKAGE_CHARS).contains(&value.len())
        && value.split('.').count() >= 2
        && value.split('.').all(|segment| {
            segment
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

/// The desktop match names of a JSON array, or `None` when the text is not an array of at most
/// [`MAX_MATCH_NAMES`] non-blank names.
pub fn parse_match_names(json: &str) -> Option<Vec<String>> {
    let names: Vec<String> = ganbaru_sync_contracts::json::parse(json).ok()?;
    let valid = names.len() <= MAX_MATCH_NAMES
        && names
            .iter()
            .all(|name| !name.trim().is_empty() && name.chars().count() <= MAX_APP_NAME_CHARS);
    valid.then_some(names)
}

/// The kind of an app that Android lists as a game.
pub const GAME_APP_KIND: &str = "game";

/// One app of a phone's shared list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceApp {
    /// App name shown on the phone.
    pub name: String,
    /// Android package name.
    pub package_name: String,
    /// The kind Android gives the app, such as [`GAME_APP_KIND`], when it names one the rules use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

/// The apps of a phone's shared list, or `None` when the text is not an array of at most
/// [`MAX_DEVICE_APPS`] apps, each with a non-blank name within [`MAX_APP_NAME_CHARS`] and an
/// Android package name.
pub fn parse_device_apps(json: &str) -> Option<Vec<DeviceApp>> {
    let apps: Vec<DeviceApp> = ganbaru_sync_contracts::json::parse(json).ok()?;
    let valid = apps.len() <= MAX_DEVICE_APPS
        && apps.iter().all(|app| {
            !app.name.trim().is_empty()
                && app.name.chars().count() <= MAX_APP_NAME_CHARS
                && is_android_package_name(&app.package_name)
                && app
                    .kind
                    .as_ref()
                    .is_none_or(|kind| !kind.is_empty() && kind.len() <= MAX_ENUM_CHARS)
        });
    valid.then_some(apps)
}

/// Whether `id` is a custom category, usage limit, or limit entry id: ASCII letters, digits,
/// underscores, and hyphens, starting with a letter or digit, within [`MAX_ID_CHARS`].
pub fn is_rule_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// The sources of one usage limit entry.
#[derive(Debug, Clone, Copy)]
pub struct LimitSources<'a> {
    /// Website host.
    pub website_host: Option<&'a str>,
    /// Mobile app display name.
    pub mobile_app_name: Option<&'a str>,
    /// Android package name.
    pub mobile_app_package: Option<&'a str>,
    /// Desktop app name.
    pub desktop_app_name: Option<&'a str>,
    /// Desktop process match names.
    pub desktop_app_match_names: &'a [String],
}

/// Whether `text` is one the limit parser reads: not blank and within [`MAX_LIMIT_TEXT_BYTES`].
fn is_usable_limit_text(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_LIMIT_TEXT_BYTES
}

/// Whether a usage limit name is one the limit parser reads.
pub fn is_usable_limit_name(name: &str) -> bool {
    name.len() <= MAX_LIMIT_TEXT_BYTES
}

/// Whether a limit entry's sources are ones the limit parser and usage accounting read: at least
/// one source, no blank or oversized text, and a package in the Android grammar. Sync admission
/// and load share this check, so one row cannot fail the configuration of every limit.
pub fn is_usable_limit_source(sources: LimitSources<'_>) -> bool {
    let LimitSources {
        website_host,
        mobile_app_name,
        mobile_app_package,
        desktop_app_name,
        desktop_app_match_names,
    } = sources;
    let named = [
        website_host,
        mobile_app_name,
        mobile_app_package,
        desktop_app_name,
    ];
    named.iter().any(Option::is_some)
        && named.into_iter().flatten().all(is_usable_limit_text)
        && desktop_app_match_names.len() <= MAX_MATCH_NAMES
        && desktop_app_match_names
            .iter()
            .all(|name| is_usable_limit_text(name))
        && mobile_app_package.is_none_or(is_android_package_name)
}

fn one_of(field: Option<&Field>, allowed: &[&str], what: &'static str) -> Result<(), AdapterError> {
    match field {
        Some(Field::Text(text)) if allowed.contains(&text.as_str()) => Ok(()),
        _ => Err(AdapterError(what)),
    }
}

/// The platform of an app rule, and a mobile rule's identity, which is its package name. A desktop
/// identity is a free lowercase name.
fn validate_app_rule(value: &Value) -> Result<(), AdapterError> {
    let fields = value.fields();
    one_of(fields.first(), APP_PLATFORMS, "distraction app platform")?;
    match fields {
        [Field::Text(platform), Field::Text(identity)]
            if platform == MOBILE_PLATFORM && !is_android_package_name(identity) =>
        {
            Err(AdapterError("distraction mobile app identity"))
        }
        _ => Ok(()),
    }
}

fn validate_host_rule(value: &Value) -> Result<(), AdapterError> {
    let [Field::Text(kind), Field::Text(scope), Field::Text(host)] = value.fields() else {
        return Err(AdapterError("distraction host rule"));
    };
    if !HOST_LIST_KINDS.contains(&kind.as_str()) {
        return Err(AdapterError("distraction host list"));
    }
    if (kind == CATEGORY_LIST_KIND) == scope.is_empty() {
        return Err(AdapterError("distraction host scope"));
    }
    if !is_rule_host(host) {
        return Err(AdapterError("distraction host"));
    }
    Ok(())
}

/// An app list rule: a known list and platform, a scope exactly for a category app, and a package
/// name for a mobile app.
fn validate_app_list_rule(value: &Value) -> Result<(), AdapterError> {
    let [
        Field::Text(kind),
        Field::Text(scope),
        Field::Text(platform),
        Field::Text(identity),
    ] = value.fields()
    else {
        return Err(AdapterError("distraction app list rule"));
    };
    if !APP_LIST_KINDS.contains(&kind.as_str()) {
        return Err(AdapterError("distraction app list"));
    }
    if (kind == CATEGORY_LIST_KIND) == scope.is_empty() {
        return Err(AdapterError("distraction app list scope"));
    }
    if !APP_PLATFORMS.contains(&platform.as_str()) {
        return Err(AdapterError("distraction app platform"));
    }
    if platform == MOBILE_PLATFORM && !is_android_package_name(identity) {
        return Err(AdapterError("distraction mobile app identity"));
    }
    Ok(())
}

fn validate_device_apps(value: &Value) -> Result<(), AdapterError> {
    match value.fields() {
        [Field::Text(apps)] if parse_device_apps(apps).is_some() => Ok(()),
        _ => Err(AdapterError("distraction device apps")),
    }
}

/// Whether `date` is a real `yyyy-mm-dd` Gregorian date from year 1 on, the form usage writers
/// store. Sync admission and usage accounting share this check, because a stored date that is not
/// on the calendar would fail every budget computed over a window containing it.
pub fn is_usage_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    let digits = |range: std::ops::Range<usize>| {
        bytes[range.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| {
                bytes[range]
                    .iter()
                    .fold(0_u32, |value, digit| value * 10 + u32::from(digit - b'0'))
            })
    };
    if bytes.len() != USAGE_DATE_CHARS || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (Some(year @ 1..), Some(month @ 1..=12), Some(day)) =
        (digits(0..4), digits(5..7), digits(8..10))
    else {
        return false;
    };
    let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last_day = match month {
        2 if leap_year => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=last_day).contains(&day)
}

fn optional_one_of(
    field: Option<&Field>,
    allowed: &[&str],
    what: &'static str,
) -> Result<(), AdapterError> {
    match field {
        Some(Field::Null) => Ok(()),
        field => one_of(field, allowed, what),
    }
}

/// The source type, phase, and decision of a block event, and a source key that is never a URL.
fn validate_block_event(value: &Value) -> Result<(), AdapterError> {
    let [
        _,
        source_type,
        Field::Text(source_key),
        _,
        phase,
        decision,
        _,
        _,
        _,
    ] = value.fields()
    else {
        return Err(AdapterError("distraction block event"));
    };
    one_of(
        Some(source_type),
        BLOCK_SOURCE_TYPES,
        "distraction block source type",
    )?;
    if source_key.contains("://") {
        return Err(AdapterError("distraction block source key"));
    }
    optional_one_of(Some(phase), BLOCK_PHASES, "distraction block phase")?;
    one_of(
        Some(decision),
        BLOCK_DECISIONS,
        "distraction block decision",
    )
}

/// The rule kind and blocker mode of a block event's rule snapshot.
fn validate_block_snapshot(value: &Value) -> Result<(), AdapterError> {
    let [Field::Blob(bytes)] = value.fields() else {
        return Err(AdapterError("distraction block rule snapshot"));
    };
    let rows = codec::decode(&BLOCK_RULE_SNAPSHOTS, bytes)
        .map_err(|_| AdapterError("distraction block rule snapshot"))?;
    rows.iter().try_for_each(|row| match row.fields.as_slice() {
        [_, kind, _, _, mode] => {
            optional_one_of(Some(kind), SNAPSHOT_RULE_KINDS, "distraction rule kind")?;
            optional_one_of(
                Some(mode),
                SNAPSHOT_BLOCKER_MODES,
                "distraction blocker mode",
            )
        }
        _ => Err(AdapterError("distraction block rule snapshot")),
    })
}

/// The text of a nullable column, or an error for any other field type.
fn nullable_text(field: &Field) -> Result<Option<&str>, AdapterError> {
    match field {
        Field::Null => Ok(None),
        Field::Text(text) => Ok(Some(text)),
        _ => Err(AdapterError("distraction limit source")),
    }
}

/// The entries of a usage limit, each with a distinct rule id and usable sources, so load reads
/// every admitted entry. A limit that only counts categories has none.
fn validate_limit_entries(value: &Value) -> Result<(), AdapterError> {
    let [Field::Blob(bytes)] = value.fields() else {
        return Err(AdapterError("distraction limit entries"));
    };
    let rows = codec::decode(&LIMIT_ENTRIES, bytes)
        .map_err(|_| AdapterError("distraction limit entries"))?;
    let mut ids = HashSet::with_capacity(rows.len());
    rows.iter().try_for_each(|row| {
        let [
            Field::Text(id),
            _,
            _,
            website,
            mobile_name,
            package,
            desktop,
            Field::Text(json),
        ] = row.fields.as_slice()
        else {
            return Err(AdapterError("distraction limit entries"));
        };
        if !is_rule_id(id) || !ids.insert(id.as_str()) {
            return Err(AdapterError("distraction limit entry id"));
        }
        let match_names =
            parse_match_names(json).ok_or(AdapterError("distraction limit match names"))?;
        let sources = LimitSources {
            website_host: nullable_text(website)?,
            mobile_app_name: nullable_text(mobile_name)?,
            mobile_app_package: nullable_text(package)?,
            desktop_app_name: nullable_text(desktop)?,
            desktop_app_match_names: &match_names,
        };
        if is_usable_limit_source(sources) {
            Ok(())
        } else {
            Err(AdapterError("distraction limit source"))
        }
    })
}

fn validate_usage_bucket(value: &Value) -> Result<(), AdapterError> {
    let [_, source_type, _, Field::Text(date)] = value.fields() else {
        return Err(AdapterError("distraction usage bucket"));
    };
    one_of(
        Some(source_type),
        USAGE_SOURCE_TYPES,
        "distraction usage source type",
    )?;
    if !is_usage_date(date) {
        return Err(AdapterError("distraction usage date"));
    }
    Ok(())
}

/// Adapter of the distraction rules and usage domain.
#[derive(Debug, Default, Clone, Copy)]
pub struct DistractionsAdapter;

impl DomainAdapter for DistractionsAdapter {
    fn name(&self) -> &'static str {
        ADAPTER
    }

    fn derived(
        &self,
        _table: TableId,
        _group: GroupId,
        _value: &Value,
    ) -> Result<Vec<(&'static str, Field)>, AdapterError> {
        Ok(Vec::new())
    }

    /// Coupled rule groups are toggles with no preferred side, so clocks decide.
    fn priority(&self, _table: TableId, _group: GroupId, _value: &Value) -> u8 {
        0
    }

    fn validate(&self, table: TableId, group: GroupId, value: &Value) -> Result<(), AdapterError> {
        let fields = value.fields();
        if table == SETTINGS_TABLE && group == settings_group::MODE {
            one_of(fields.first(), MODES, "distraction mode")
        } else if table == HOST_RULES_TABLE && group == host_group::RULE {
            validate_host_rule(value)
        } else if table == APP_RULES_TABLE && group == app_group::RULE {
            validate_app_rule(value)
        } else if table == APP_LIST_RULES_TABLE && group == app_list_group::RULE {
            validate_app_list_rule(value)
        } else if (table == APP_RULES_TABLE && group == app_group::LABEL)
            || (table == APP_LIST_RULES_TABLE && group == app_list_group::LABEL)
        {
            match fields.get(1) {
                Some(Field::Text(json)) if parse_match_names(json).is_some() => Ok(()),
                _ => Err(AdapterError("distraction app match names")),
            }
        } else if table == USAGE_LIMITS_TABLE && group == limit_group::BUDGET {
            match fields {
                [Field::Null, Field::Null] => Err(AdapterError("distraction limit budget")),
                _ => Ok(()),
            }
        } else if table == USAGE_LIMITS_TABLE && group == limit_group::ENTRIES {
            validate_limit_entries(value)
        } else if table == USAGE_LIMITS_TABLE && group == limit_group::NAME {
            match fields {
                [Field::Text(name)] if is_usable_limit_name(name) => Ok(()),
                _ => Err(AdapterError("distraction limit name")),
            }
        } else if table == LIMIT_CATEGORIES_TABLE && group == limit_category_group::RULE {
            match fields.get(1) {
                Some(Field::Text(category)) if is_rule_id(category) => Ok(()),
                _ => Err(AdapterError("distraction limit category")),
            }
        } else if table == USAGE_TOTALS_TABLE && group == usage_total_group::BUCKET {
            validate_usage_bucket(value)
        } else if table == BLOCK_EVENTS_TABLE && group == block_event_group::EVENT {
            validate_block_event(value)
        } else if table == BLOCK_EVENTS_TABLE && group == block_event_group::SNAPSHOT {
            validate_block_snapshot(value)
        } else if table == DEVICE_APPS_TABLE && group == device_apps_group::APPS {
            validate_device_apps(value)
        } else {
            Ok(())
        }
    }

    /// A block event names a segment only together with its run: a segment of no published run
    /// would never arrive, so the reference would stay dangling.
    fn validate_row(
        &self,
        table: TableId,
        _row: &RowKey,
        groups: &[GroupValue],
    ) -> Result<(), AdapterError> {
        if table != BLOCK_EVENTS_TABLE {
            return Ok(());
        }
        let first_field = |group: GroupId| {
            groups
                .iter()
                .find(|value| value.group == group)
                .and_then(|value| value.value.fields().first())
        };
        match (
            first_field(block_event_group::RUN),
            first_field(block_event_group::SEGMENT),
        ) {
            (Some(Field::Null), Some(segment)) if *segment != Field::Null => {
                Err(AdapterError("distraction block segment without run"))
            }
            _ => Ok(()),
        }
    }

    /// Recovery titles of custom categories and usage limits come from their names.
    fn presentation(&self, table: TableId, values: &[(GroupId, Value)]) -> Presentation {
        let name_group = if table == CUSTOM_CATEGORIES_TABLE {
            custom_category_group::NAME
        } else if table == USAGE_LIMITS_TABLE {
            limit_group::NAME
        } else {
            return Presentation::default();
        };
        let mut presentation = Presentation::default();
        for (group, value) in values {
            if *group == name_group
                && let [Field::Text(name)] = value.fields()
            {
                presentation.title = name.trim_matches(' ').to_string();
            }
        }
        presentation
    }
}

/// Reports a rule table a materialization changed under [`RULES_TOPIC`], once per table, so
/// the app reassembles the rules and republishes what its blockers read.
#[derive(Debug, Default, Clone, Copy)]
pub struct DistractionsHook;

impl MaterializeHook for DistractionsHook {
    /// Distraction rules derive nothing: the hook only reports changes.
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
            if !changed_keys.is_empty() {
                changes.report(RULES_TOPIC, table.name.to_string());
            }
            Ok(())
        })
    }
}

/// Whether a table of the domain carries rules. Usage totals, block events, and the app lists of
/// phones do not: their readers query them when they need them, so a change to one republishes
/// nothing.
pub fn is_rule_table(table: TableId) -> bool {
    ![USAGE_TOTALS_TABLE, BLOCK_EVENTS_TABLE, DEVICE_APPS_TABLE].contains(&table)
}

/// `hooks` with the rules hook on every rule table of the domain.
pub fn with_hooks(hooks: Hooks) -> Hooks {
    DOMAIN
        .tables
        .iter()
        .filter(|table| is_rule_table(table.id))
        .fold(hooks, |hooks, table| {
            hooks.with(table.id, Box::new(DistractionsHook))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::OwnedRow;
    use crate::manifest::vault::distractions::CATEGORY_RULES_TABLE;

    /// One byte past the longest text the strict limit parser reads.
    const PAST_PARSER_BOUND: usize = MAX_LIMIT_TEXT_BYTES + 1;

    fn text(value: &str) -> Field {
        Field::Text(value.to_string())
    }

    fn value(fields: Vec<Field>) -> Value {
        Value::new(fields).unwrap()
    }

    /// The entries group of a limit holding a valid entry and one with these sources.
    fn limit_entries(
        website: Field,
        mobile_name: Field,
        package: Field,
        desktop: Field,
        match_names: &str,
    ) -> Result<(), AdapterError> {
        let valid = OwnedRow::flat(vec![
            text("valid"),
            Field::Null,
            Field::Null,
            text("video.example.com"),
            Field::Null,
            Field::Null,
            Field::Null,
            text("[]"),
        ]);
        let tested = OwnedRow::flat(vec![
            text("tested"),
            Field::Null,
            Field::Null,
            website,
            mobile_name,
            package,
            desktop,
            text(match_names),
        ]);
        let blob = codec::encode(&LIMIT_ENTRIES, &[valid, tested]).unwrap();
        DistractionsAdapter.validate(
            USAGE_LIMITS_TABLE,
            limit_group::ENTRIES,
            &value(vec![Field::Blob(blob)]),
        )
    }

    #[test]
    fn blank_usage_limit_source_is_held_invalid() {
        let website =
            |host: &str| limit_entries(text(host), Field::Null, Field::Null, Field::Null, "[]");
        let desktop = |names: &str| {
            limit_entries(Field::Null, Field::Null, Field::Null, text("Steam"), names)
        };
        let mobile = |package: &str| {
            limit_entries(Field::Null, text("Video"), text(package), Field::Null, "[]")
        };
        assert_eq!(website("clips.example.com"), Ok(()));
        assert_eq!(desktop(r#"["Steam","steamwebhelper"]"#), Ok(()));
        assert_eq!(desktop("[]"), Ok(()));
        assert_eq!(mobile("com.example.video"), Ok(()));

        assert!(website("").is_err());
        assert!(website("   ").is_err());
        assert!(website("\u{2003}").is_err());
        assert!(desktop(r#"[""]"#).is_err());
        assert!(desktop(r#"["Steam"," "]"#).is_err());
        assert!(
            desktop(&serde_json::to_string(&["n".repeat(PAST_PARSER_BOUND)]).unwrap()).is_err()
        );
        assert!(
            desktop(&serde_json::to_string(&vec!["app"; MAX_MATCH_NAMES + 1]).unwrap()).is_err()
        );
        assert!(desktop("not json").is_err());
        assert!(mobile("not a package").is_err());
        assert!(
            limit_entries(Field::Null, Field::Null, Field::Null, Field::Null, "[]").is_err(),
            "an entry with no source"
        );
    }

    /// The entries group of a limit holding one website entry for each of `ids`.
    fn limit_entries_with_ids(ids: &[&str]) -> Result<(), AdapterError> {
        let rows: Vec<OwnedRow> = ids
            .iter()
            .map(|id| {
                OwnedRow::flat(vec![
                    text(id),
                    Field::Null,
                    Field::Null,
                    text("video.example.com"),
                    Field::Null,
                    Field::Null,
                    Field::Null,
                    text("[]"),
                ])
            })
            .collect();
        let blob = codec::encode(&LIMIT_ENTRIES, &rows).unwrap();
        DistractionsAdapter.validate(
            USAGE_LIMITS_TABLE,
            limit_group::ENTRIES,
            &value(vec![Field::Blob(blob)]),
        )
    }

    #[test]
    fn limit_entries_that_load_skips_are_held_invalid() {
        assert_eq!(limit_entries_with_ids(&["video"]), Ok(()));
        assert_eq!(limit_entries_with_ids(&["video", "clips_2-b"]), Ok(()));

        assert_eq!(
            limit_entries_with_ids(&[]),
            Ok(()),
            "a limit that only counts categories"
        );
        assert!(limit_entries_with_ids(&["bad id"]).is_err());
        assert!(limit_entries_with_ids(&["video", "-video"]).is_err());
        assert!(limit_entries_with_ids(&["video", "vídeo"]).is_err());
        assert!(
            limit_entries_with_ids(&["video", "video"]).is_err(),
            "a repeated entry id"
        );
    }

    #[test]
    fn oversized_usage_limit_name_is_held_invalid() {
        let name = |name: &str| {
            DistractionsAdapter.validate(
                USAGE_LIMITS_TABLE,
                limit_group::NAME,
                &value(vec![text(name)]),
            )
        };
        assert_eq!(name("Video"), Ok(()));
        assert_eq!(name(&"\u{1F600}".repeat(80)), Ok(()));
        let padded = format!("{}Video", " ".repeat(PAST_PARSER_BOUND));
        assert!(name(&padded).is_err());
    }

    #[test]
    fn impossible_usage_date_is_held_invalid() {
        let bucket = |date: &str| {
            DistractionsAdapter.validate(
                USAGE_TOTALS_TABLE,
                usage_total_group::BUCKET,
                &value(vec![
                    text("device"),
                    text("website"),
                    text("example.com"),
                    text(date),
                ]),
            )
        };
        for date in ["2026-11-30", "2026-12-31", "2024-02-29", "2000-02-29"] {
            assert_eq!(bucket(date), Ok(()), "{date}");
        }
        for date in [
            "2026-11-31",
            "2026-02-29",
            "2100-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-11-00",
            "0000-01-01",
            "2026-1-01",
        ] {
            assert!(bucket(date).is_err(), "{date}");
        }
    }

    #[test]
    fn invalid_mobile_identity_is_held_invalid() {
        let adapter = DistractionsAdapter;
        let rule = |platform: &str, identity: &str| {
            adapter.validate(
                APP_RULES_TABLE,
                app_group::RULE,
                &value(vec![text(platform), text(identity)]),
            )
        };
        assert!(rule("mobile", "not a package").is_err());
        assert!(rule("mobile", "android").is_err());
        assert!(rule("mobile", "com.example-app").is_err());
        assert_eq!(rule("mobile", "com.example.video"), Ok(()));
        assert_eq!(rule("mobile", "Com.Example.Video"), Ok(()));
        assert_eq!(rule("desktop", "not a package"), Ok(()));
        assert!(rule("tablet", "com.example.video").is_err());
    }

    #[test]
    fn distractions_validation_refuses_values_rule_writers_never_produce() {
        let adapter = DistractionsAdapter;
        let host = |kind: &str, scope: &str, host: &str| {
            adapter.validate(
                HOST_RULES_TABLE,
                host_group::RULE,
                &value(vec![text(kind), text(scope), text(host)]),
            )
        };
        assert_eq!(host("blocked", "", "example.com"), Ok(()));
        assert_eq!(host("category", "focus-sites", "news.example.org"), Ok(()));
        assert!(host("category", "", "example.com").is_err());
        assert!(host("allowed", "focus-sites", "example.com").is_err());
        assert!(host("muted", "", "example.com").is_err());
        assert!(host("blocked", "", "Example.com").is_err());
        assert!(host("blocked", "", "example..com").is_err());
        assert!(host("blocked", "", "-example.com").is_err());

        let mode = |mode: &str| {
            adapter.validate(
                SETTINGS_TABLE,
                settings_group::MODE,
                &value(vec![text(mode)]),
            )
        };
        assert_eq!(mode("whitelist"), Ok(()));
        assert!(mode("graylist").is_err());

        let label = |json: &str| {
            adapter.validate(
                APP_RULES_TABLE,
                app_group::LABEL,
                &value(vec![text("Steam"), text(json)]),
            )
        };
        assert_eq!(label(r#"["Steam","steamwebhelper"]"#), Ok(()));
        assert_eq!(label("[]"), Ok(()));
        assert!(label(r#"[" "]"#).is_err());
        assert!(label(r#"{"name":"Steam"}"#).is_err());
        let too_many = serde_json::to_string(&vec!["app"; MAX_MATCH_NAMES + 1]).unwrap();
        assert!(label(&too_many).is_err());

        let budget = |day: Field, week: Field| {
            adapter.validate(
                USAGE_LIMITS_TABLE,
                limit_group::BUDGET,
                &value(vec![day, week]),
            )
        };
        assert_eq!(budget(Field::Integer(30), Field::Null), Ok(()));
        assert_eq!(budget(Field::Null, Field::Integer(300)), Ok(()));
        assert!(budget(Field::Null, Field::Null).is_err());

        let bucket = |source_type: &str, date: &str| {
            adapter.validate(
                USAGE_TOTALS_TABLE,
                usage_total_group::BUCKET,
                &value(vec![
                    text("device-a"),
                    text(source_type),
                    text("video.example.com"),
                    text(date),
                ]),
            )
        };
        assert_eq!(bucket("website", "2026-10-23"), Ok(()));
        assert_eq!(bucket("mobile-app", "2026-02-01"), Ok(()));
        assert!(bucket("tablet-app", "2026-10-23").is_err());
        assert!(bucket("website", "2026-13-01").is_err());
        assert!(bucket("website", "2026-10-00").is_err());
        assert!(bucket("website", "2026/10/23").is_err());
        assert!(bucket("website", "26-10-2023").is_err());
        assert!(bucket("website", "2026-1a-23").is_err());

        let block = |source_type: &str, source_key: &str, phase: Field, decision: &str| {
            adapter.validate(
                BLOCK_EVENTS_TABLE,
                block_event_group::EVENT,
                &value(vec![
                    text("2027-01-05T09:10:00.000Z"),
                    text(source_type),
                    text(source_key),
                    Field::Null,
                    phase,
                    text(decision),
                    Field::Null,
                    Field::Null,
                    text("2027-01-05T09:10:00.000Z"),
                ]),
            )
        };
        assert_eq!(
            block("browser", "video.example.com", text("focus"), "blocked"),
            Ok(())
        );
        assert_eq!(
            block(
                "mobile_app",
                "com.example.video",
                Field::Null,
                "limit_exhausted"
            ),
            Ok(())
        );
        assert!(
            block(
                "browser",
                "https://video.example.com",
                Field::Null,
                "blocked"
            )
            .is_err()
        );
        assert!(block("tablet_app", "video.example.com", Field::Null, "blocked").is_err());
        assert!(block("browser", "video.example.com", text("lunch"), "blocked").is_err());
        assert!(block("browser", "video.example.com", Field::Null, "ignored").is_err());

        let snapshot = |kind: Field, mode: Field| {
            let row = OwnedRow::flat(vec![Field::Null, kind, Field::Null, Field::Null, mode]);
            let blob = codec::encode(&BLOCK_RULE_SNAPSHOTS, &[row]).unwrap();
            adapter.validate(
                BLOCK_EVENTS_TABLE,
                block_event_group::SNAPSHOT,
                &value(vec![Field::Blob(blob)]),
            )
        };
        assert_eq!(snapshot(text("domain"), text("blacklist")), Ok(()));
        assert_eq!(snapshot(Field::Null, Field::Null), Ok(()));
        assert!(snapshot(text("screen_content"), text("blacklist")).is_err());
        assert!(snapshot(text("domain"), text("graylist")).is_err());
    }

    #[test]
    fn a_block_event_names_a_segment_only_with_its_run() {
        let adapter = DistractionsAdapter;
        let row = |run: Field, segment: Field| {
            adapter.validate_row(
                BLOCK_EVENTS_TABLE,
                &RowKey::new("event-1").unwrap(),
                &[
                    GroupValue::new(BLOCK_EVENTS_TABLE, block_event_group::RUN, value(vec![run])),
                    GroupValue::new(
                        BLOCK_EVENTS_TABLE,
                        block_event_group::SEGMENT,
                        value(vec![segment]),
                    ),
                ],
            )
        };
        assert_eq!(row(text("run-1"), text("segment-1")), Ok(()));
        assert_eq!(row(text("run-1"), Field::Null), Ok(()));
        assert_eq!(row(Field::Null, Field::Null), Ok(()));
        assert!(row(Field::Null, text("segment-1")).is_err());
    }

    #[test]
    fn distractions_recovery_titles_name_categories_and_limits() {
        let adapter = DistractionsAdapter;
        let named = |table, group| {
            adapter
                .presentation(table, &[(group, value(vec![text(" Games ")]))])
                .title
        };
        assert_eq!(
            named(CUSTOM_CATEGORIES_TABLE, custom_category_group::NAME),
            "Games"
        );
        assert_eq!(named(USAGE_LIMITS_TABLE, limit_group::NAME), "Games");
        assert_eq!(named(CATEGORY_RULES_TABLE, custom_category_group::NAME), "");
    }

    #[test]
    fn a_phone_app_list_holds_only_named_apps_with_android_packages() {
        let list = |apps: &[(&str, &str)]| {
            let apps: Vec<DeviceApp> = apps
                .iter()
                .map(|(name, package_name)| DeviceApp {
                    name: (*name).into(),
                    package_name: (*package_name).into(),
                    kind: None,
                })
                .collect();
            serde_json::to_string(&apps).unwrap()
        };
        let video = ("Vidéo", "com.example.video");
        assert_eq!(parse_device_apps("[]"), Some(Vec::new()));
        assert_eq!(parse_device_apps(&list(&[video])).unwrap()[0].name, "Vidéo");
        assert!(parse_device_apps(&list(&vec![video; MAX_DEVICE_APPS])).is_some());
        assert!(parse_device_apps(&list(&vec![video; MAX_DEVICE_APPS + 1])).is_none());

        let longest = "é".repeat(MAX_APP_NAME_CHARS);
        assert!(parse_device_apps(&list(&[(&longest, video.1)])).is_some());
        for invalid in [
            (format!("{longest}é").as_str(), video.1),
            (" ", video.1),
            ("Video", ""),
            ("Video", "not a package"),
        ] {
            assert!(
                parse_device_apps(&list(&[video, invalid])).is_none(),
                "{invalid:?}"
            );
        }
        for text in ["", "{}", "null", r#"[{"name":"Video"}]"#] {
            assert!(parse_device_apps(text).is_none(), "{text}");
        }
    }
}
