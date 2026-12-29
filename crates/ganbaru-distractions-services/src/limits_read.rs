//! Canonical budget reads and native publication for desktop and browser enforcement.

use super::{limits::*, *};
use crate::limits::store::budget_scope;
pub use crate::limits::store::read_source_days;
use serde::Serialize;
use std::sync::LazyLock;

static READ_GATE: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageProjection {
    vault_id: String,
    pub(super) local_date: String,
    week_start_local_date: String,
    updated_at: String,
    pub(super) totals: Vec<BudgetTotal>,
    foreground_status: DistractionsForegroundDesktopAppStatus,
    /// A read bound left some usage out, so totals may be low.
    #[serde(skip)]
    pub(super) truncated: bool,
    /// The enforcement snapshot these totals published, kept to republish after a failed read.
    #[serde(skip)]
    pub(super) limit_state: DistractionsLimitState,
}

#[cfg(test)]
impl UsageProjection {
    /// A projection of `totals` for the runtime's fallback tests.
    pub(super) fn with_totals(local_date: &str, totals: Vec<BudgetTotal>) -> Self {
        Self {
            vault_id: "vault".into(),
            local_date: local_date.into(),
            week_start_local_date: local_date.into(),
            updated_at: String::new(),
            totals,
            foreground_status: unavailable_foreground_desktop_app_status("test"),
            truncated: false,
            limit_state: DistractionsLimitState {
                local_date: local_date.into(),
                week_start_local_date: local_date.into(),
                updated_at: String::new(),
                confirmed_at: None,
                database_path: None,
                configuration_digest: None,
                limits: Vec::new(),
            },
        }
    }
}

/// Republishes the last good totals under the revocation fence, so an invalidated observation
/// cannot restore a snapshot that was cleared.
pub(super) async fn republish_last_good_limit_state(
    service: DistractionsService,
    generation: u64,
    state: DistractionsLimitState,
) -> Result<(), String> {
    let runtime = service.vault().runtime().clone();
    runtime
        .spawn_blocking(move || {
            let path = limit_state_path(service.vault().config_dir())?;
            runtime::publish(&service, generation, || {
                state_files::republish_limit_state(&path, &state, now_utc())
            })
        })
        .await
        .map_err(|error| format!("native usage republication worker: {error}"))?
}

/// Derive exhaustion from the vault's `rules` and usage, never from a frontend total. The
/// publication rechecks that `rules` is still the current revision.
pub(super) async fn derive_usage_projection(
    service: DistractionsService,
    rules: rule_store::RulesSnapshot,
) -> Result<UsageProjection, String> {
    let _guard = READ_GATE
        .try_lock()
        .map_err(|_| "native usage read is already running")?;
    let publication_token = runtime::publication_token(&service)?;
    let access = service.vault().clone();
    let vault_id = access.vault_id()?;
    let database_path = service.database_path()?;
    if rules.vault_id != vault_id {
        return Err("native usage vault changed before its rules were read".into());
    }
    let rules_revision = rules.revision;
    let (config_root, config, local_date, checked_at) = access
        .runtime()
        .spawn_blocking(move || {
            let root = rules.root;
            let mut config = parse_config(&root)?;
            if config.counts_categories() {
                config.add_installed_apps(crate::catalog::desktop_catalog_index().apps());
            }
            let zone = ganbaru_civil_time::system_zone()?;
            let checked_at = now_utc();
            let local_date =
                ganbaru_civil_time::local_date_key(checked_at.timestamp_millis(), &zone)?;
            Ok::<_, String>((root, config, local_date, checked_at))
        })
        .await
        .map_err(|error| format!("native usage configuration worker: {error}"))??;
    let week = week_start(&local_date)?;
    let device_id = access.device_id()?;
    // Without budgets there is nothing to total. Spooled samples stay bounded and drain on the
    // first read after a budget exists, on exit, or before a vault snapshot.
    let window = if config.items.is_empty() {
        UsageWindow::default()
    } else {
        let _write_permit = access.write_fence().acquire_managed_write()?;
        if access.vault_id()? != vault_id || service.database_path()? != database_path {
            return Err("native usage vault changed before its read".into());
        }
        let pool = access.connect().await?;
        crate::usage_totals::drain_and_flush(
            access.config_dir(),
            &pool,
            &vault_id,
            &device_id,
            false,
        )
        .await?;
        let mut tx = pool
            .begin()
            .await
            .map_err(|error| format!("begin native usage snapshot: {error}"))?;
        let scope = budget_scope(&mut tx, &config, &device_id, &week, &local_date).await?;
        let window = read_source_days(&mut tx, &device_id, &week, &local_date, &scope).await?;
        tx.commit()
            .await
            .map_err(|error| format!("finish native usage snapshot: {error}"))?;
        window
    };
    let publisher = service.clone();
    access
        .runtime()
        .spawn_blocking(move || {
            let UsageTotals {
                budgets: totals,
                truncated: matching_truncated,
            } = totals(&config, &window.sources, &local_date)?;
            let truncated = window.truncated || matching_truncated;
            if publisher.vault().vault_id()? != vault_id
                || publisher.database_path()? != database_path
                || !rule_store::is_current(rules_revision)
            {
                return Err("native usage context changed during the read".into());
            }
            let current_date = ganbaru_civil_time::local_date_key(
                now_epoch_ms(),
                &ganbaru_civil_time::system_zone()?,
            )?;
            if current_date != local_date {
                return Err("native usage date changed during the read".into());
            }
            let updated_at = checked_at.to_rfc3339_opts(SecondsFormat::Millis, true);
            let state = DistractionsLimitState {
                local_date: local_date.clone(),
                week_start_local_date: week.clone(),
                updated_at: updated_at.clone(),
                confirmed_at: None,
                database_path: Some(
                    database_path
                        .to_str()
                        .ok_or("usage database path is not UTF-8")?
                        .to_owned(),
                ),
                configuration_digest: Some(configuration_digest(&config_root)?),
                // Disabled rules remain visible in settings, but never enter the enforcement file.
                limits: totals
                    .iter()
                    .filter(|total| {
                        config.enabled
                            && config
                                .items
                                .iter()
                                .any(|limit| limit.id == total.limit_id && limit.enabled)
                    })
                    .map(|total| DistractionsLimitStateItem {
                        id: total.limit_id.clone(),
                        period: total.period.to_owned(),
                        window_start_local_date: total.window_start_local_date.clone(),
                        window_end_local_date: total.window_end_local_date.clone(),
                        used_seconds: total.used_seconds,
                        limit_seconds: total.limit_seconds,
                        remaining_seconds: total.remaining_seconds,
                        exhausted: total.exhausted,
                    })
                    .collect(),
            };
            state_files::validate_limit_state(&state)?;
            let json = serde_json::to_string(&state).map_err(|error| error.to_string())?;
            let foreground_status = runtime::foreground_projection(&publisher);
            runtime::publish(&publisher, publication_token, || {
                state_files::write_text_file_atomically(
                    &limit_state_path(publisher.vault().config_dir())?,
                    &json,
                )?;
                Ok(UsageProjection {
                    vault_id,
                    local_date,
                    week_start_local_date: week,
                    updated_at,
                    totals,
                    foreground_status,
                    truncated,
                    limit_state: state,
                })
            })
        })
        .await
        .map_err(|error| format!("native usage publication worker: {error}"))?
}
