//! The vault's distraction rules as the blockers read them, and the publication of rule changes.
//!
//! Rules live in SQLite. Blockers read one assembled snapshot, keep it while they observe and
//! enforce, and check its revision before acting, so an edit from Settings or a sync apply
//! revokes decisions made from older rules.

use super::service::DistractionsService;
use ganbaru_distractions::app_categories::PHONE_APPS_KEY;
use ganbaru_distractions::config::DistractionsConfig;
use ganbaru_distractions::config::store::{self, RuleEdit, RuleRefusal, RulesError};
use ganbaru_sync::domains::distractions::{RULES_TOPIC, is_rule_table};
use ganbaru_sync::manifest::vault::distractions::{DEVICE_APPS, DOMAIN};
use ganbaru_vault::access::VaultAccess;
use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

/// Counts rule changes in this process. Readers capture it before reading the rules.
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Result of a rule edit: the rules after it, or why it was refused without a change.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RulesEditOutcome {
    Saved { config: Box<DistractionsConfig> },
    Refused { reason: RuleRefusal },
}

/// Applies `edit` to the vault and publishes the change to the blockers when it was saved.
pub async fn edit(
    vault: &VaultAccess,
    service: Option<&DistractionsService>,
    edit: RuleEdit,
) -> Result<RulesEditOutcome, String> {
    let pool = vault.connect().await?;
    match store::apply(&pool, &edit, now_epoch_ms()).await {
        Ok(config) => {
            after_rules_changed(service);
            Ok(RulesEditOutcome::Saved {
                config: Box::new(config),
            })
        }
        Err(RulesError::Refused(reason)) => Ok(RulesEditOutcome::Refused { reason }),
        Err(error @ RulesError::Storage(_)) => Err(error.to_string()),
    }
}

fn now_epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Assembled rules of one vault at one revision.
#[derive(Clone)]
pub struct RulesSnapshot {
    /// Rule revision captured before the read.
    pub revision: u64,
    /// Vault the rules were read from.
    pub vault_id: String,
    /// The rules under a `distractions` key, the shape policy and budget readers take, and the
    /// apps of the phones in sync under [`PHONE_APPS_KEY`], which app categories resolve.
    pub root: Value,
}

/// Reads the active vault's rules. The vault must stay active through the read.
pub async fn snapshot(vault: &VaultAccess) -> Result<RulesSnapshot, String> {
    let revision = REVISION.load(Ordering::Acquire);
    let active = vault.connect_active().await?;
    let config = store::read(&active.pool)
        .await
        .map_err(|error| error.to_string())?;
    let phone_apps = ganbaru_distractions::device_apps::list(&active.pool).await?;
    let mut root = config.to_root_value()?;
    root[PHONE_APPS_KEY] =
        serde_json::to_value(phone_apps).map_err(|error| format!("encode phone apps: {error}"))?;
    if !active.is_current() && vault.vault_id()? != active.vault_id {
        return Err("vault changed while reading distraction rules".into());
    }
    Ok(RulesSnapshot {
        revision,
        vault_id: active.vault_id,
        root,
    })
}

/// Whether no rule change was published since `revision` was captured.
pub fn is_current(revision: u64) -> bool {
    REVISION.load(Ordering::Acquire) == revision
}

/// Publishes a committed rule change: revokes snapshots read before it and wakes the blockers,
/// which reread the rules and republish what browser, desktop, and Android enforcement read.
/// Without a composed owner no blocker holds rules yet.
pub fn after_rules_changed(service: Option<&DistractionsService>) {
    revoke_snapshots();
    let Some(service) = service else {
        return;
    };
    #[cfg(desktop)]
    if let Err(error) = super::runtime::commit_configuration(service, || Ok(())) {
        eprintln!("publish distraction rule change: {error}");
    }
    #[cfg(target_os = "android")]
    if let Err(error) = super::android::runtime::commit_configuration(service, || Ok(())) {
        // The publisher's own revision check revokes Guardian rules on its next pass.
        eprintln!("publish distraction rule change: {error}");
        super::android::runtime::wake(service);
    }
    #[cfg(not(any(desktop, target_os = "android")))]
    let _ = service;
}

/// Makes every snapshot read before this call stale.
fn revoke_snapshots() {
    REVISION.fetch_add(1, Ordering::AcqRel);
}

/// The current rule revision, for readers that reuse a snapshot until it changes.
#[cfg(test)]
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

/// Publishes rules a sync pass changed, by apply or recovery restore, through the same path
/// local edits take. `changed` holds the table names and notice topics the pass reported.
pub fn on_sync_changes(service: Option<&DistractionsService>, changed: &[String]) {
    if rules_changed(changed) {
        after_rules_changed(service);
    }
}

/// Whether `changed` names a rule table, an owned table of one, the app lists that categories
/// resolve, or the rules notice topic.
/// Usage totals and block events carry no rules, so applying them republishes nothing.
fn rules_changed(changed: &[String]) -> bool {
    changed
        .iter()
        .any(|name| name == RULES_TOPIC || name == DEVICE_APPS.name || is_rule_table_name(name))
}

fn is_rule_table_name(name: &str) -> bool {
    DOMAIN
        .tables
        .iter()
        .filter(|table| is_rule_table(table.id))
        .any(|table| {
            table.name == name || table.owned_children().any(|(_, owned)| owned.table == name)
        })
}

#[cfg(test)]
mod tests {
    use super::{is_current, revision, revoke_snapshots, rules_changed};

    #[test]
    fn a_published_rule_change_makes_earlier_snapshots_stale() {
        let before = revision();
        revoke_snapshots();
        assert!(!is_current(before));
    }
    use ganbaru_sync::domains::distractions::RULES_TOPIC;
    use ganbaru_sync::manifest::vault::distractions::{
        APP_RULES, BLOCK_EVENTS, BLOCK_RULE_SNAPSHOTS_OWNED, CATEGORY_RULES, CUSTOM_CATEGORIES,
        DEVICE_APPS, HOST_RULES, LIMIT_ENTRIES_OWNED, SETTINGS, USAGE_LIMITS, USAGE_SAMPLES_LOCAL,
        USAGE_TOTALS,
    };

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_remote_rule_apply_or_restore_republishes_the_rules() {
        for table in [
            SETTINGS.name,
            CATEGORY_RULES.name,
            CUSTOM_CATEGORIES.name,
            HOST_RULES.name,
            APP_RULES.name,
            USAGE_LIMITS.name,
            LIMIT_ENTRIES_OWNED,
            DEVICE_APPS.name,
        ] {
            assert!(rules_changed(&names(&[table])), "{table} holds rules");
        }
        assert!(rules_changed(&names(&[USAGE_TOTALS.name, RULES_TOPIC])));
    }

    #[test]
    fn applied_usage_and_block_history_do_not_republish_the_rules() {
        assert!(!rules_changed(&names(&[
            USAGE_TOTALS.name,
            BLOCK_EVENTS.name,
            BLOCK_RULE_SNAPSHOTS_OWNED,
            USAGE_SAMPLES_LOCAL,
            "calendar_events",
        ])));
        assert!(!rules_changed(&[]));
    }
}
