//! Settings commands that read and edit the vault's distraction rules, one rule change each.

use super::handles;
use ganbaru_distractions::config::store::{
    self, CategoryLimitDraft, HostList, LimitDraft, RuleEdit, RuleTarget, SettingsRules,
};
use ganbaru_distractions::config::{DistractionsMode, ListedApp};
use ganbaru_distractions::device_apps::PhoneApp;
use ganbaru_distractions_services::rule_store::{self, RulesEditOutcome};
use tauri::{AppHandle, Runtime};

/// Applies `edit` to the active vault for the composed blockers.
async fn edit<R: Runtime>(app: &AppHandle<R>, edit: RuleEdit) -> Result<RulesEditOutcome, String> {
    rule_store::edit(&crate::vault::access(app)?, handles::try_service(app), edit).await
}

/// Reads the rules of the active vault, with the category that each usage limit belongs to.
#[tauri::command]
pub async fn distractions_rules_load<R: Runtime>(
    app: AppHandle<R>,
) -> Result<SettingsRules, String> {
    let pool = crate::db::connect_vault(&app).await?;
    store::read(&pool)
        .await
        .and_then(|config| SettingsRules::new(&config))
        .map_err(|error| error.to_string())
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

/// Keeps apps out of every category; apps already listed stay as they are.
#[tauri::command]
pub async fn distractions_rules_add_exception_apps<R: Runtime>(
    app: AppHandle<R>,
    apps: Vec<ListedApp>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::AddExceptionApps { apps }).await
}

/// Lists the phone apps that rules and limits can name: the phone's own on Android, and the ones the
/// phones in sync share anywhere else.
#[tauri::command]
pub async fn distractions_device_apps_list<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<PhoneApp>, String> {
    #[cfg(target_os = "android")]
    let apps =
        ganbaru_distractions_services::android::runtime::launchable_apps(handles::service(&app)?)
            .await?;
    #[cfg(not(target_os = "android"))]
    let apps = {
        let pool = crate::db::connect_vault(&app).await?;
        ganbaru_distractions::device_apps::list(&pool).await?
    };
    Ok(apps.into_iter().map(PhoneApp::from).collect())
}

/// Removes a custom category, host, app, or usage limit other than the limit of a category.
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
    apps: Vec<ListedApp>,
) -> Result<RulesEditOutcome, String> {
    edit(
        &app,
        RuleEdit::SaveCustomCategory {
            id,
            name,
            hosts,
            apps,
        },
    )
    .await
}

/// Creates a usage limit, or replaces the name, budget, and ordered entries of one. The
/// limit of a category keeps its name and its own category.
#[tauri::command]
pub async fn distractions_rules_save_usage_limit<R: Runtime>(
    app: AppHandle<R>,
    id: Option<String>,
    draft: LimitDraft,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::SaveUsageLimit { id, draft }).await
}

/// Gives each named category a limit of its own, with a daily time and an optional weekly one,
/// once per vault.
#[tauri::command]
pub async fn distractions_rules_add_category_limits<R: Runtime>(
    app: AppHandle<R>,
    limits: Vec<CategoryLimitDraft>,
    minutes_per_day: i64,
    minutes_per_week: Option<i64>,
) -> Result<RulesEditOutcome, String> {
    edit(
        &app,
        RuleEdit::AddCategoryLimits {
            limits,
            minutes_per_day,
            minutes_per_week,
        },
    )
    .await
}

/// Restores the default rules.
#[tauri::command]
pub async fn distractions_rules_reset<R: Runtime>(
    app: AppHandle<R>,
) -> Result<RulesEditOutcome, String> {
    edit(&app, RuleEdit::Reset).await
}
