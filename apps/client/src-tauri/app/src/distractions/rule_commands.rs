//! Settings commands that read and edit the vault's distraction rules, one rule change each.

use super::handles;
use ganbaru_distractions::config::store::{self, HostList, LimitDraft, RuleEdit, RuleTarget};
use ganbaru_distractions::config::{DistractionsConfig, DistractionsMode};
use ganbaru_distractions_services::rule_store::{self, RulesEditOutcome};
use ganbaru_sync::domains::distractions::DeviceApp;
use tauri::{AppHandle, Runtime};

/// Applies `edit` to the active vault for the composed blockers.
async fn edit<R: Runtime>(app: &AppHandle<R>, edit: RuleEdit) -> Result<RulesEditOutcome, String> {
    rule_store::edit(&crate::vault::access(app)?, handles::try_service(app), edit).await
}

/// Reads the rules of the active vault.
#[tauri::command]
pub async fn distractions_rules_load<R: Runtime>(
    app: AppHandle<R>,
) -> Result<DistractionsConfig, String> {
    let pool = crate::db::connect_vault(&app).await?;
    store::read(&pool).await.map_err(|error| error.to_string())
}

/// Switches between blocking listed sites and allowing only listed sites.
#[tauri::command]
pub async fn distractions_rules_set_mode<R: Runtime>(
    app: AppHandle<R>,
    mode: DistractionsMode,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::SetMode(mode)).await
}

/// Turns one setting or rule on or off.
#[tauri::command]
pub async fn distractions_rules_set_enabled<R: Runtime>(
    app: AppHandle<R>,
    target: RuleTarget,
    enabled: bool,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::SetEnabled { target, enabled }).await
}

/// Lists the hosts that typed or pasted text names, for a form that shows them before it saves.
#[tauri::command]
pub async fn distractions_hosts_parse(text: String) -> Vec<String> {
    ganbaru_distractions::config::parse_hosts(&[text])
}

/// Adds the hosts that each typed or pasted text names to the blocked, exception, or allowed list.
#[tauri::command]
pub async fn distractions_rules_add_hosts<R: Runtime>(
    app: AppHandle<R>,
    list: HostList,
    hosts: Vec<String>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::AddHosts { list, hosts }).await
}

/// Blocks a desktop app by name and process match names.
#[tauri::command]
pub async fn distractions_rules_add_desktop_app<R: Runtime>(
    app: AppHandle<R>,
    name: String,
    match_names: Vec<String>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::AddDesktopApp { name, match_names }).await
}

/// Blocks an Android app by package name.
#[tauri::command]
pub async fn distractions_rules_add_mobile_app<R: Runtime>(
    app: AppHandle<R>,
    name: String,
    package_name: String,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::AddMobileApp { name, package_name }).await
}

/// Lists the apps of the phones in sync, which rules and limits written on any device can name.
#[tauri::command]
pub async fn distractions_device_apps_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<DeviceApp>, String> {
    let pool = crate::db::connect_vault(&app).await?;
    ganbaru_distractions::device_apps::list(&pool).await
}

/// Removes a custom category, host, app, or usage limit.
#[tauri::command]
pub async fn distractions_rules_remove<R: Runtime>(
    app: AppHandle<R>,
    target: RuleTarget,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::Remove(target)).await
}

/// Creates a custom category, or renames one and replaces its hosts.
#[tauri::command]
pub async fn distractions_rules_save_custom_category<R: Runtime>(
    app: AppHandle<R>,
    id: Option<String>,
    name: String,
    hosts: Vec<String>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::SaveCustomCategory { id, name, hosts }).await
}

/// Creates a usage limit, or replaces the name, budget, and ordered entries of one.
#[tauri::command]
pub async fn distractions_rules_save_usage_limit<R: Runtime>(
    app: AppHandle<R>,
    id: Option<String>,
    draft: LimitDraft,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::SaveUsageLimit { id, draft }).await
}

/// Restores the default rules.
#[tauri::command]
pub async fn distractions_rules_reset<R: Runtime>(
    app: AppHandle<R>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::Reset).await
}
