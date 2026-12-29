//! App lists in the vault database: the apps of custom categories, the apps that no category
//! covers, the toggles of the built-in app categories, and the categories a usage limit counts.

use std::collections::{HashMap, HashSet};

use ganbaru_sync::domains::distractions::{EXCEPTION_LIST_KIND, MOBILE_PLATFORM};
use ganbaru_sync::manifest::vault::distractions::{
    APP_LIST_RULE_KEY_PREFIX, LIMIT_CATEGORY_KEY_PREFIX,
};
use ganbaru_sync_contracts::derived_key;
use sqlx::SqliteConnection;

use super::{
    CATEGORY_LIST_KIND, DESKTOP_PLATFORM, RuleRefusal, RulesError, execute, flag, storage, text,
};
use crate::config::{
    AppPlatform, CategoryRule, DistractionsConfig, ListedApp, MAX_LIMIT_CATEGORIES,
    MAX_MATCH_NAMES, MAX_NAME_CHARS, built_in_categories, is_built_in_category, is_rule_id,
    normalize_app_name, normalize_match_names, normalize_name, normalize_package,
};
use crate::rules::{app_name_key, is_protected_desktop_app_name};

fn platform_value(platform: AppPlatform) -> &'static str {
    match platform {
        AppPlatform::Desktop => DESKTOP_PLATFORM,
        AppPlatform::Mobile => MOBILE_PLATFORM,
    }
}

/// Checks one submitted app as the blocked app lists check theirs. The identity of a desktop app
/// follows from its name; an Android app keeps the package it was given.
fn normalize_app(app: &ListedApp) -> Result<ListedApp, RuleRefusal> {
    match app.platform {
        AppPlatform::Desktop => {
            let name = normalize_app_name(&app.name).ok_or(RuleRefusal::InvalidApp)?;
            if is_protected_desktop_app_name(&name) {
                return Err(RuleRefusal::ProtectedSource);
            }
            let match_names = normalize_match_names(&name, &app.match_names);
            if match_names.len() > MAX_MATCH_NAMES {
                return Err(RuleRefusal::TooLarge);
            }
            Ok(ListedApp {
                platform: AppPlatform::Desktop,
                identity: app_name_key(&name),
                name,
                match_names,
            })
        }
        AppPlatform::Mobile => Ok(ListedApp {
            platform: AppPlatform::Mobile,
            identity: normalize_package(&app.identity).ok_or(RuleRefusal::InvalidApp)?,
            name: normalize_name(&app.name, MAX_NAME_CHARS).ok_or(RuleRefusal::InvalidApp)?,
            match_names: Vec::new(),
        }),
    }
}

/// Checks submitted apps and drops repeated ones, keeping their order.
pub(super) fn normalize_apps(apps: &[ListedApp]) -> Result<Vec<ListedApp>, RuleRefusal> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(apps.len());
    for app in apps {
        let app = normalize_app(app)?;
        if seen.insert((app.platform, app.identity.to_ascii_lowercase())) {
            normalized.push(app);
        }
    }
    Ok(normalized)
}

/// Inserts normalized apps in order; an app already in the list keeps its row.
async fn insert_apps(
    conn: &mut SqliteConnection,
    list_kind: &str,
    scope: &str,
    apps: &[ListedApp],
    now_ms: i64,
) -> Result<(), RulesError> {
    for (index, app) in apps.iter().enumerate() {
        let platform = platform_value(app.platform);
        let id = derived_key(
            APP_LIST_RULE_KEY_PREFIX,
            &[list_kind, scope, platform, &app.identity],
        )
        .map_err(|error| RulesError::Storage(format!("derive app list key: {error:?}")))?;
        let match_names = serde_json::to_string(&app.match_names)
            .map_err(|error| RulesError::Storage(format!("encode match names: {error}")))?;
        sqlx::query(
            "INSERT INTO distractions_app_list_rules
                 (id, list_kind, scope, platform, identity, category_id, display_name,
                  match_names_json, created_at_ms)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(id.to_string())
        .bind(list_kind)
        .bind(scope)
        .bind(platform)
        .bind(&app.identity)
        .bind((!scope.is_empty()).then_some(scope))
        .bind(&app.name)
        .bind(match_names)
        .bind(now_ms.saturating_add(i64::try_from(index).unwrap_or(i64::MAX)))
        .execute(&mut *conn)
        .await
        .map_err(storage("add listed distraction app"))?;
    }
    Ok(())
}

/// Leaves apps out of every category; an app already left out keeps its row.
pub(super) async fn add_exception_apps(
    conn: &mut SqliteConnection,
    apps: &[ListedApp],
    now_ms: i64,
) -> Result<(), RulesError> {
    let apps = normalize_apps(apps)?;
    if apps.is_empty() {
        return Err(RuleRefusal::InvalidApp.into());
    }
    insert_apps(conn, EXCEPTION_LIST_KIND, "", &apps, now_ms).await
}

pub(super) async fn remove_exception_app(
    conn: &mut SqliteConnection,
    platform: AppPlatform,
    identity: &str,
) -> Result<(), RulesError> {
    execute(
        conn,
        "DELETE FROM distractions_app_list_rules
         WHERE list_kind = ? AND scope = '' AND platform = ? AND lower(identity) = lower(?)",
        &[
            EXCEPTION_LIST_KIND,
            platform_value(platform),
            identity.trim(),
        ],
        "remove app exception",
    )
    .await
    .map(drop)
}

/// Replaces the apps of a custom category; apps it keeps keep their rows.
pub(super) async fn replace_category_apps(
    conn: &mut SqliteConnection,
    category_id: &str,
    apps: &[ListedApp],
    now_ms: i64,
) -> Result<(), RulesError> {
    let rows = sqlx::query(
        "SELECT id, platform, identity FROM distractions_app_list_rules
         WHERE list_kind = ? AND category_id = ?",
    )
    .bind(CATEGORY_LIST_KIND)
    .bind(category_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(storage("read custom distraction category apps"))?;
    let kept: HashSet<(&str, &str)> = apps
        .iter()
        .map(|app| (platform_value(app.platform), app.identity.as_str()))
        .collect();
    for row in &rows {
        let (platform, identity) = (text(row, "platform")?, text(row, "identity")?);
        if !kept.contains(&(platform.as_str(), identity.as_str())) {
            execute(
                conn,
                "DELETE FROM distractions_app_list_rules WHERE id = ?",
                &[&text(row, "id")?],
                "remove custom distraction category app",
            )
            .await?;
        }
    }
    insert_apps(conn, CATEGORY_LIST_KIND, category_id, apps, now_ms).await
}

pub(super) async fn set_app_category_enabled(
    conn: &mut SqliteConnection,
    id: &str,
    enabled: bool,
) -> Result<(), RulesError> {
    if !is_built_in_category(id) {
        return Err(RuleRefusal::InvalidCategory.into());
    }
    sqlx::query(
        "INSERT INTO distractions_app_category_rules (id, enabled) VALUES (?, ?)
         ON CONFLICT(id) DO UPDATE SET enabled = excluded.enabled",
    )
    .bind(id)
    .bind(i64::from(enabled))
    .execute(conn)
    .await
    .map_err(storage("toggle app category"))?;
    Ok(())
}

pub(super) async fn load_app_categories(
    conn: &mut SqliteConnection,
    config: &mut DistractionsConfig,
) -> Result<(), RulesError> {
    let rows = sqlx::query("SELECT id, enabled FROM distractions_app_category_rules")
        .fetch_all(conn)
        .await
        .map_err(storage("read app categories"))?;
    let mut stored = HashMap::new();
    for row in &rows {
        stored.insert(text(row, "id")?, flag(row, "enabled")?);
    }
    config.blocked_app_categories = built_in_categories()
        .iter()
        .map(|category| CategoryRule {
            id: category.id.clone(),
            enabled: stored
                .get(&category.id)
                .copied()
                .unwrap_or(category.default_enabled),
        })
        .collect();
    Ok(())
}

/// Reads the app exceptions into `config` and returns the apps of each custom category. Rows no
/// blocker could match, which only another device can have written, are left out.
pub(super) async fn load_app_lists(
    conn: &mut SqliteConnection,
    config: &mut DistractionsConfig,
) -> Result<HashMap<String, Vec<ListedApp>>, RulesError> {
    let rows = sqlx::query(
        "SELECT list_kind, scope, platform, identity, display_name, match_names_json
         FROM distractions_app_list_rules ORDER BY created_at_ms, identity",
    )
    .fetch_all(conn)
    .await
    .map_err(storage("read listed distraction apps"))?;
    let mut categories: HashMap<String, Vec<ListedApp>> = HashMap::new();
    for row in &rows {
        let platform = match text(row, "platform")?.as_str() {
            DESKTOP_PLATFORM => AppPlatform::Desktop,
            MOBILE_PLATFORM => AppPlatform::Mobile,
            _ => continue,
        };
        let stored = ListedApp {
            platform,
            identity: text(row, "identity")?,
            name: text(row, "display_name")?,
            match_names: serde_json::from_str(&text(row, "match_names_json")?).unwrap_or_default(),
        };
        let Ok(app) = normalize_app(&stored) else {
            continue;
        };
        let scope = text(row, "scope")?;
        match (text(row, "list_kind")?.as_str(), scope.is_empty()) {
            (EXCEPTION_LIST_KIND, true) => config.exception_apps.push(app),
            (CATEGORY_LIST_KIND, false) => categories.entry(scope).or_default().push(app),
            _ => {}
        }
    }
    Ok(categories)
}

/// The custom categories that hold at least one site or app.
async fn filled_custom_categories(
    conn: &mut SqliteConnection,
) -> Result<HashSet<String>, RulesError> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT category.id FROM distractions_custom_categories AS category
         WHERE EXISTS (SELECT 1 FROM distractions_host_rules WHERE category_id = category.id)
            OR EXISTS (SELECT 1 FROM distractions_app_list_rules WHERE category_id = category.id)",
    )
    .fetch_all(conn)
    .await
    .map_err(storage("read custom distraction categories"))?;
    Ok(ids.into_iter().collect())
}

/// Checks the categories a usage limit draft names, in order and without repeats.
pub(super) async fn normalize_limit_categories(
    conn: &mut SqliteConnection,
    categories: &[String],
) -> Result<Vec<String>, RulesError> {
    if categories.is_empty() {
        return Ok(Vec::new());
    }
    let custom = filled_custom_categories(conn).await?;
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    for id in categories {
        if !is_built_in_category(id) && !custom.contains(id) {
            return Err(RuleRefusal::InvalidCategory.into());
        }
        if seen.insert(id.as_str()) {
            normalized.push(id.clone());
        }
    }
    if normalized.len() > MAX_LIMIT_CATEGORIES {
        return Err(RuleRefusal::TooLarge.into());
    }
    Ok(normalized)
}

/// The categories each usage limit counts, without those that name nothing on this device yet.
pub(super) async fn read_limit_categories(
    conn: &mut SqliteConnection,
) -> Result<HashMap<String, Vec<String>>, RulesError> {
    let rows = sqlx::query(
        "SELECT limit_id, category_id FROM distractions_usage_limit_categories
         ORDER BY created_at_ms, category_id",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(storage("read usage limit categories"))?;
    let mut categories: HashMap<String, Vec<String>> = HashMap::new();
    if rows.is_empty() {
        return Ok(categories);
    }
    let custom = filled_custom_categories(conn).await?;
    for row in &rows {
        let id = text(row, "category_id")?;
        if is_built_in_category(&id) || (is_rule_id(&id) && custom.contains(&id)) {
            let listed = categories.entry(text(row, "limit_id")?).or_default();
            if listed.len() < MAX_LIMIT_CATEGORIES {
                listed.push(id);
            }
        }
    }
    Ok(categories)
}

/// Replaces the categories a usage limit counts; those it keeps keep their rows.
pub(super) async fn replace_limit_categories(
    conn: &mut SqliteConnection,
    limit_id: &str,
    categories: &[String],
    now_ms: i64,
) -> Result<(), RulesError> {
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT category_id FROM distractions_usage_limit_categories WHERE limit_id = ?",
    )
    .bind(limit_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(storage("read usage limit categories"))?;
    for category in stored.iter().filter(|id| !categories.contains(id)) {
        execute(
            conn,
            "DELETE FROM distractions_usage_limit_categories
             WHERE limit_id = ? AND category_id = ?",
            &[limit_id, category],
            "remove usage limit category",
        )
        .await?;
    }
    for (index, category) in categories.iter().enumerate() {
        let id =
            derived_key(LIMIT_CATEGORY_KEY_PREFIX, &[limit_id, category]).map_err(|error| {
                RulesError::Storage(format!("derive limit category key: {error:?}"))
            })?;
        sqlx::query(
            "INSERT INTO distractions_usage_limit_categories
                 (id, limit_id, category_id, custom_category_id, created_at_ms)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(id.to_string())
        .bind(limit_id)
        .bind(category)
        .bind((!is_built_in_category(category)).then_some(category))
        .bind(now_ms.saturating_add(i64::try_from(index).unwrap_or(i64::MAX)))
        .execute(&mut *conn)
        .await
        .map_err(storage("add usage limit category"))?;
    }
    Ok(())
}

/// Removes a custom category together with the usage limits that counted nothing else.
pub(super) async fn remove_custom_category(
    conn: &mut SqliteConnection,
    id: &str,
) -> Result<(), RulesError> {
    execute(
        conn,
        "DELETE FROM distractions_usage_limits
         WHERE id IN (SELECT limit_id FROM distractions_usage_limit_categories
                      WHERE custom_category_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM distractions_usage_limit_categories AS other
                           WHERE other.limit_id = distractions_usage_limits.id
                             AND other.category_id <> ?1)
           AND NOT EXISTS (SELECT 1 FROM distractions_usage_limit_entries AS entry
                           WHERE entry.limit_id = distractions_usage_limits.id)",
        &[id],
        "remove usage limits of a custom category",
    )
    .await?;
    execute(
        conn,
        "DELETE FROM distractions_custom_categories WHERE id = ?",
        &[id],
        "remove custom distraction category",
    )
    .await
    .map(drop)
}

/// The categories of `ids` that still exist, for a recovered limit whose custom category may be
/// gone.
pub(in crate::config) async fn known_limit_categories(
    conn: &mut SqliteConnection,
    ids: Vec<String>,
) -> Result<Vec<String>, RulesError> {
    let custom = filled_custom_categories(conn).await?;
    Ok(ids
        .into_iter()
        .filter(|id| is_built_in_category(id) || custom.contains(id))
        .collect())
}
