//! Selection and exhausted-rule decisions over persisted native configuration.

use super::*;
use serde::Deserialize;

const MAX_DESKTOP_RULES: usize = 256;
const MAX_RULE_NAMES: usize = 64;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopRule {
    identity: String,
    name: String,
    #[serde(default = "enabled")]
    enabled: bool,
    #[serde(default)]
    match_names: Vec<String>,
}
fn enabled() -> bool {
    true
}

/// Phase selection stays subordinate to the same final persisted-rule authorization.
pub(super) fn phase_rules(
    root: &Value,
    phase: Option<&DistractionsRuntimeState>,
    catalog: &DesktopCatalogIndex,
) -> Result<Vec<DistractionsDesktopAppRuleInput>, String> {
    let rules: Vec<DesktopRule> = match root.pointer("/distractions/desktop/blockedApps") {
        Some(rules) => {
            Vec::deserialize(rules).map_err(|error| format!("invalid desktop rules: {error}"))?
        }
        None => Vec::new(),
    };
    if rules.len() > MAX_DESKTOP_RULES {
        return Err("desktop rule count exceeds its limit".into());
    }
    let mut result = Vec::new();
    for rule in rules {
        if rule.name.len() > 512
            || rule.match_names.len() > MAX_RULE_NAMES
            || rule.match_names.iter().any(|name| name.len() > 512)
        {
            return Err("desktop rule exceeds its text or name limit".into());
        }
        if !rule.enabled {
            continue;
        }
        let identity = DistractionsDesktopRuleIdentity::DesktopApp {
            rule_id: rule.identity,
        };
        if let Ok(authorization) =
            configured_close_authorization(root, phase, None, &identity, catalog)
        {
            result.push(DistractionsDesktopAppRuleInput {
                rule_identity: identity,
                name: rule.name,
                match_names: authorization.match_names().to_vec(),
            });
        }
    }
    result.extend(category_rules(root, phase, catalog)?);
    Ok(result)
}

/// Close rules for the apps of the blocked categories, after the apps listed one by one, whose
/// identity wins when both match a process.
fn category_rules(
    root: &Value,
    phase: Option<&DistractionsRuntimeState>,
    catalog: &DesktopCatalogIndex,
) -> Result<Vec<DistractionsDesktopAppRuleInput>, String> {
    let enforced = root
        .get("distractions")
        .is_some_and(|distractions| desktop_blocker_for_phase(distractions, phase).is_ok());
    if !enforced {
        return Ok(Vec::new());
    }
    Ok(blocked_desktop_apps(root, catalog.apps())?
        .into_iter()
        .map(|app| DistractionsDesktopAppRuleInput {
            rule_identity: DistractionsDesktopRuleIdentity::DesktopApp {
                rule_id: app.identity(),
            },
            name: app.name,
            match_names: app.match_names,
        })
        .collect())
}

fn is_safe_entry(entry: &limits::LimitEntry) -> bool {
    entry
        .desktop_app_name
        .as_deref()
        .is_some_and(|name| !is_protected_desktop_app_name(name))
        && !entry
            .desktop_app_match_names
            .iter()
            .any(|name| is_protected_desktop_app_name(name))
}

/// Close authorization keeps the same trusted names, so these matchers never observe a process the
/// limit could not close.
pub(super) fn usage_rules(
    config: &limits::LimitsConfig,
    catalog: &DesktopCatalogIndex,
) -> Vec<DistractionsDesktopAppRuleInput> {
    if !config.enabled {
        return Vec::new();
    }
    config
        .items
        .iter()
        .filter(|limit| limit.enabled)
        .flat_map(|limit| {
            limit
                .entries
                .iter()
                .filter(|entry| is_safe_entry(entry))
                .filter_map(|entry| {
                    Some(DistractionsDesktopAppRuleInput {
                        match_names: limit_entry_process_names(entry, catalog)?,
                        name: entry.desktop_app_name.clone()?,
                        rule_identity: DistractionsDesktopRuleIdentity::UsageLimit {
                            rule_id: limit.id.clone(),
                            entry_id: entry.id.clone(),
                        },
                    })
                })
        })
        .collect()
}

/// Match configured identities only. Never use a window title or collect unselected applications.
/// An app with a name key in `excepted` counts only where a limit names it.
pub(super) fn foreground_source(
    config: &limits::LimitsConfig,
    status: &DistractionsForegroundDesktopAppStatus,
    excepted: &HashSet<String>,
) -> Option<accounting::UsageSource> {
    if !status.available || !config.enabled {
        return None;
    }
    let observed = foreground_status_match_names(status);
    if observed
        .iter()
        .any(|name| is_protected_desktop_app_name(name))
    {
        return None;
    }
    let is_excepted = observed
        .iter()
        .any(|name| excepted.contains(&app_name_key(name)));
    for limit in &config.items {
        if !limit.enabled {
            continue;
        }
        for entry in &limit.entries {
            if !is_safe_entry(entry) || (is_excepted && entry.from_category) {
                continue;
            }
            let configured = if entry.desktop_app_match_names.is_empty() {
                vec![entry.desktop_app_name.clone()?]
            } else {
                entry.desktop_app_match_names.clone()
            };
            if let Some(name) = configured.into_iter().find(|name| {
                observed
                    .iter()
                    .any(|observed| app_name_key(observed) == app_name_key(name))
            }) {
                return Some(accounting::UsageSource {
                    key: app_name_key(&name),
                    label: entry.desktop_app_name.clone()?,
                });
            }
        }
    }
    None
}

pub(super) fn open_sources(
    matches: &[DistractionsRunningDesktopAppMatch],
) -> Vec<accounting::UsageSource> {
    let mut seen = HashSet::new();
    matches
        .iter()
        .filter_map(|observed| {
            if is_protected_desktop_app_name(&observed.app_name)
                || is_protected_desktop_app_name(&observed.process_name)
            {
                return None;
            }
            let key = app_name_key(&observed.process_name);
            // Process-open mode counts one selected application once, even with several processes.
            if !seen.insert(app_name_key(&observed.app_name)) {
                return None;
            }
            Some(accounting::UsageSource {
                key,
                label: observed.app_name.clone(),
            })
        })
        .collect()
}

pub(super) fn exhausted_rule(
    config: &limits::LimitsConfig,
    totals: &[limits::BudgetTotal],
    source: &accounting::UsageSource,
) -> Option<(DistractionsDesktopRuleIdentity, String)> {
    if !config.enabled {
        return None;
    }
    let sample = limits::UsageSourceDay {
        source_type: "desktop-app".into(),
        source_key: source.key.clone(),
        local_date: String::new(),
        elapsed_seconds: 0,
    };
    for limit in &config.items {
        if !limit.enabled
            || !totals.iter().any(|total| {
                total.limit_id == limit.id
                    && total.exhausted
                    && total.used_seconds >= total.limit_seconds
            })
        {
            continue;
        }
        if let Some(entry) = limit
            .entries
            .iter()
            .find(|entry| is_safe_entry(entry) && limits::matches(entry, &sample))
        {
            return Some((
                DistractionsDesktopRuleIdentity::UsageLimit {
                    rule_id: limit.id.clone(),
                    entry_id: entry.id.clone(),
                },
                limit.name.clone(),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreground_accounting_requires_an_enabled_selected_identity_and_rejects_protected_aliases() {
        let root = serde_json::json!({"distractions": {"limits": {"items": [{"id": "games", "minutesPerDay": 10,
            "entries": [{"id": "game", "desktopAppName": "My game", "desktopAppMatchNames": ["game.exe"]}]}]}}});
        let config = limits::parse_config(&root).unwrap();
        let mut status = foreground_status_from_parts(
            "Game title",
            Some("game.exe".into()),
            Some(42),
            vec!["game.exe".into()],
        );
        let selected = foreground_source(&config, &status, &HashSet::new()).unwrap();
        assert_eq!(selected.key, "game.exe");
        assert_eq!(selected.label, "My game");
        status.match_names.push("bash".into());
        assert!(foreground_source(&config, &status, &HashSet::new()).is_none());
        status = foreground_status_from_parts(
            "Unselected app",
            Some("other.exe".into()),
            Some(43),
            vec![],
        );
        assert!(foreground_source(&config, &status, &HashSet::new()).is_none());
        let mut disabled = config;
        disabled.enabled = false;
        assert!(foreground_source(&disabled, &status, &HashSet::new()).is_none());
    }

    #[test]
    fn a_category_limit_observes_and_exhausts_on_the_apps_of_the_category() {
        let root = serde_json::json!({"distractions": {"limits": {"items": [{"id": "games", "name": "Games",
            "minutesPerDay": 1, "entries": [], "categories": ["gaming"]}]}}});
        let catalog = DesktopCatalogIndex::from_candidates(vec![DistractionsDesktopAppCandidate {
            name: "Tiny Quest".into(),
            source: "Installed app".into(),
            detail: None,
            category: Some("gaming".into()),
            process_names: vec!["tinyquest".into()],
        }]);
        let mut counted = limits::parse_config(&root).unwrap();
        counted.add_installed_apps(catalog.apps());
        let config = counted.clone().with_category_desktop_apps();
        assert!(
            usage_rules(&config, &catalog)
                .iter()
                .any(|rule| rule.match_names == ["tinyquest"])
        );
        let status = foreground_status_from_parts(
            "Level 3",
            Some("tinyquest".into()),
            Some(42),
            vec!["tinyquest".into()],
        );
        let source = foreground_source(&config, &status, &HashSet::new()).unwrap();
        assert_eq!(source.label, "Tiny Quest");
        let budgets = limits::totals(
            &counted,
            &[limits::UsageSourceDay {
                source_type: "desktop-app".into(),
                source_key: source.key.clone(),
                local_date: "2026-10-02".into(),
                elapsed_seconds: 60,
            }],
            "2026-10-02",
        )
        .unwrap()
        .budgets;
        assert_eq!(
            exhausted_rule(&config, &budgets, &source).unwrap().0,
            DistractionsDesktopRuleIdentity::UsageLimit {
                rule_id: "games".into(),
                entry_id: "category:tiny quest".into()
            }
        );
        let excepted = HashSet::from(["tinyquest".to_string()]);
        assert!(foreground_source(&config, &status, &excepted).is_none());
    }

    #[test]
    fn process_open_sources_deduplicate_application_processes_and_exhaustion_selects_exact_entry() {
        let root = serde_json::json!({"distractions": {"limits": {"items": [{"id": "games", "name": "Games", "minutesPerDay": 1,
            "entries": [{"id": "game", "desktopAppName": "Game", "desktopAppMatchNames": ["game"]}]}]}}});
        let config = limits::parse_config(&root).unwrap();
        let observed = DistractionsRunningDesktopAppMatch {
            app_name: "Game".into(),
            process_name: "game".into(),
            process_id: 42,
            process_identity: "exact-process".into(),
            rule_identity: usage_rules(&config, &DesktopCatalogIndex::default())[0]
                .rule_identity
                .clone(),
        };
        let mut another = observed.clone();
        another.process_id = 43;
        let sources = open_sources(&[observed, another]);
        assert_eq!(sources.len(), 1);
        let totals = limits::totals(
            &config,
            &[limits::UsageSourceDay {
                source_type: "desktop-app".into(),
                source_key: "game".into(),
                local_date: "2026-10-02".into(),
                elapsed_seconds: 60,
            }],
            "2026-10-02",
        )
        .unwrap()
        .budgets;
        assert_eq!(
            exhausted_rule(&config, &totals, &sources[0]).unwrap().0,
            DistractionsDesktopRuleIdentity::UsageLimit {
                rule_id: "games".into(),
                entry_id: "game".into()
            }
        );
        assert!(exhausted_rule(&config, &[], &sources[0]).is_none());
    }
}
