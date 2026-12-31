//! The app lists phones share, so rules and limits for phone apps can be written on any device.
//!
//! Each phone writes one row holding its launchable apps, and writes it only when the list
//! changed. Readers merge the lists of every phone in sync into one, because a mobile rule names
//! a package and applies on every phone that has it.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use ganbaru_sync::domains::distractions::{
    DeviceApp, GAME_APP_KIND, MAX_APP_NAME_CHARS, MAX_DEVICE_APPS, MAX_DEVICE_APPS_JSON_CHARS,
    parse_device_apps,
};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::app_categories::phone_app_category;
use crate::config::{normalize_name, normalize_package};

/// Shortest time between two listings that a return to the app asks for.
pub const RELIST_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Wait before a failed publication is tried again.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(60);

/// When a phone lists its apps again. The first pass in each vault is always due, which covers
/// app start, a vault that just joined sync, and a vault switch.
#[derive(Debug, Default)]
pub struct PublishSchedule {
    published: Option<Published>,
    requested: bool,
    retry_at: Option<Instant>,
}

/// The last publication that succeeded.
#[derive(Debug)]
struct Published {
    vault_id: String,
    at: Instant,
}

impl PublishSchedule {
    /// Asks for a new listing, since apps may have changed while the app was away.
    pub fn request(&mut self) {
        self.requested = true;
    }

    /// Whether the apps should be listed and published to `vault_id` at `now`.
    pub fn is_due(&self, vault_id: &str, now: Instant) -> bool {
        if self.retry_at.is_some_and(|retry_at| now < retry_at) {
            return false;
        }
        match &self.published {
            Some(published) if published.vault_id == vault_id => {
                self.requested && now.duration_since(published.at) >= RELIST_INTERVAL
            }
            _ => true,
        }
    }

    /// Records a publication to `vault_id` that started at `now`.
    pub fn succeeded(&mut self, vault_id: &str, now: Instant) {
        *self = Self {
            published: Some(Published {
                vault_id: vault_id.to_string(),
                at: now,
            }),
            ..Self::default()
        };
    }

    /// Delays the next attempt after a failure at `now`.
    pub fn failed(&mut self, now: Instant) {
        self.retry_at = Some(now + RETRY_INTERVAL);
    }
}

/// A phone app as pickers and category screens show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneApp {
    /// App name shown on the phone.
    pub name: String,
    /// Android package name.
    pub package_name: String,
    /// The built-in app category that covers the app.
    pub category: Option<&'static str>,
}

impl From<DeviceApp> for PhoneApp {
    fn from(app: DeviceApp) -> Self {
        let category = phone_app_category(&app.package_name, &app.name, app.kind.as_deref());
        Self {
            name: app.name,
            package_name: app.package_name,
            category,
        }
    }
}

/// The apps as a phone stores them: normalized, one per package, and ordered by package so the
/// same apps always give the same text. Apps past the bounds are left out.
fn encode(apps: &[DeviceApp]) -> Result<Option<String>, String> {
    let mut seen = HashSet::new();
    let mut apps: Vec<DeviceApp> = apps
        .iter()
        .filter_map(|app| {
            Some(DeviceApp {
                name: normalize_name(&app.name, MAX_APP_NAME_CHARS)?,
                package_name: normalize_package(&app.package_name)?,
                kind: app.kind.clone().filter(|kind| kind == GAME_APP_KIND),
            })
        })
        .filter(|app| seen.insert(app.package_name.to_ascii_lowercase()))
        .take(MAX_DEVICE_APPS)
        .collect();
    let mut bytes = 2;
    let mut fitting = 0;
    for app in &apps {
        let text = serde_json::to_string(app).map_err(|error| format!("encode app: {error}"))?;
        bytes += text.len() + 1;
        if bytes > MAX_DEVICE_APPS_JSON_CHARS {
            break;
        }
        fitting += 1;
    }
    apps.truncate(fitting);
    if apps.is_empty() {
        return Ok(None);
    }
    apps.sort_by(|left, right| left.package_name.cmp(&right.package_name));
    serde_json::to_string(&apps)
        .map(Some)
        .map_err(|error| format!("encode app list: {error}"))
}

/// Stores `apps` as the list of `device_id` and returns whether the stored list changed. An empty
/// list is not stored: every phone has apps, so an empty one means Android withheld them.
pub async fn publish(
    pool: &SqlitePool,
    device_id: &str,
    apps: &[DeviceApp],
) -> Result<bool, String> {
    let Some(apps_json) = encode(apps)? else {
        return Ok(false);
    };
    let result = sqlx::query(
        "INSERT INTO distractions_device_apps (device_id, apps_json) VALUES (?, ?)
         ON CONFLICT (device_id) DO UPDATE SET apps_json = excluded.apps_json
         WHERE excluded.apps_json IS NOT apps_json",
    )
    .bind(device_id)
    .bind(apps_json)
    .execute(pool)
    .await
    .map_err(|error| format!("store phone app list: {error}"))?;
    Ok(result.rows_affected() > 0)
}

/// The apps of every phone in sync, one per package and ordered by name. The list of a phone
/// removed from sync is left out, and so is a list that cannot be read.
pub async fn list(pool: &SqlitePool) -> Result<Vec<DeviceApp>, String> {
    let lists: Vec<String> = sqlx::query_scalar(
        "SELECT a.apps_json FROM distractions_device_apps a
         WHERE NOT EXISTS (SELECT 1 FROM sync_devices d
                           WHERE d.device_id = a.device_id AND d.removed_revision IS NOT NULL)
            OR EXISTS (SELECT 1 FROM sync_devices d
                       WHERE d.device_id = a.device_id AND d.removed_revision IS NULL)
         ORDER BY a.device_id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| format!("read phone app lists: {error}"))?;
    let mut seen = HashSet::new();
    let mut apps: Vec<DeviceApp> = lists
        .iter()
        .filter_map(|json| parse_device_apps(json))
        .flatten()
        .filter(|app| seen.insert(app.package_name.to_ascii_lowercase()))
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.package_name.clone()));
    Ok(apps)
}

#[cfg(test)]
mod tests;
