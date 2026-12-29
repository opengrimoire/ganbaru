//! Which category a phone or desktop app belongs to, and the category toggles applied to apps.
//!
//! A bundled catalog names the common apps of every built-in category: Android packages, the
//! package prefixes of publishers, words that packages and app names share, and desktop process
//! names. Android marks every Play Store game itself, so a game missing from the catalog still
//! counts as one. Custom categories list their apps by hand. Blocking, usage budgets, and the
//! app lists in Settings all resolve categories here, so an app that uses up a category budget is
//! also an app the exhausted budget closes.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use ganbaru_distractions_authority::website_categories::{CategoryWebsites, normalize_host_rule};
use ganbaru_sync::domains::distractions::{DeviceApp, GAME_APP_KIND};
use serde::Deserialize;
use serde_json::Value;

use crate::config::{AppPlatform, CategoryRule, ListedApp};
use crate::contracts::DistractionsDesktopAppCandidate;
use crate::rules::{
    app_name_key, is_protected_desktop_app_name, normalize_process_match_names,
    trusted_process_match_names,
};

/// Category of the apps that the system or the desktop entry declares to be games.
pub const GAMING_CATEGORY: &str = "gaming";

/// Key beside `distractions` in a rules snapshot that holds the apps of the phones in sync.
pub const PHONE_APPS_KEY: &str = "phoneApps";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    /// Launchers and runtimes that start many apps, so their process name identifies none.
    shared_process_names: HashSet<String>,
    /// Game stores and launchers whose games are recognized on their own. Blocking a category closes
    /// them, but a usage limit leaves them out, so downloading a game uses up no time.
    launcher_names: HashSet<String>,
    /// Steam apps that are programs rather than games, whatever type Steam gives them.
    steam_software_ids: HashSet<u32>,
    /// Packages of the system and the phone maker, which only an exact entry may categorize.
    system_package_prefixes: Vec<String>,
    categories: Vec<CatalogCategory>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogCategory {
    id: String,
    packages: HashSet<String>,
    package_prefixes: Vec<String>,
    /// Words that place an app by its package or name.
    keywords: Vec<String>,
    /// Words that mark an app as something else, such as a blocker or a companion tool.
    keyword_exceptions: Vec<String>,
    desktop_apps: Vec<CatalogDesktopApp>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogDesktopApp {
    name: String,
    match_names: Vec<String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("app_categories/catalog.json"))
            .expect("embedded app categories must be valid JSON")
    })
}

/// Match name of an installed Steam app. Proton gives its windows the same name.
pub fn steam_app_key(app_id: u32) -> String {
    format!("{STEAM_APP_PREFIX}{app_id}")
}

const STEAM_APP_PREFIX: &str = "steam_app_";

/// Prefix of the match name of a game installed from the Epic Games Store.
pub const EPIC_GAME_PREFIX: &str = "epic_app_";

/// Prefix of the match name of a game installed from GOG.
pub const GOG_GAME_PREFIX: &str = "gog_app_";

/// Whether a Steam app is a known program, such as a wallpaper or drawing tool.
pub fn is_steam_software(app_id: u32) -> bool {
    catalog().steam_software_ids.contains(&app_id)
}

/// Whether a process name key stands for a game of a store. It also holds for a game that is not
/// installed here, whose recorded time came from another computer or from before it was removed.
fn is_store_game_key(key: &str) -> bool {
    match key.strip_prefix(STEAM_APP_PREFIX) {
        Some(app_id) => app_id
            .parse()
            .is_ok_and(|app_id| !is_steam_software(app_id)),
        None => key.starts_with(EPIC_GAME_PREFIX) || key.starts_with(GOG_GAME_PREFIX),
    }
}

/// Whether a process name belongs to a launcher whose games are recognized on their own.
fn is_launcher_name(name: &str) -> bool {
    let key = app_name_key(name);
    catalog()
        .launcher_names
        .contains(key.strip_suffix(".exe").unwrap_or(&key))
}

/// The built-in category of an Android app. An exact package decides first, then the prefix of a
/// publisher, then a word in the package or name, and last the kind Android gives the app.
pub fn phone_app_category(package: &str, name: &str, kind: Option<&str>) -> Option<&'static str> {
    let catalog = catalog();
    let package = package.to_ascii_lowercase();
    let find = |covers: &dyn Fn(&CatalogCategory) -> bool| {
        catalog
            .categories
            .iter()
            .find(|category| covers(category))
            .map(|category| category.id.as_str())
    };
    if let Some(id) = find(&|category| category.packages.contains(&package)) {
        return Some(id);
    }
    if let Some(id) = find(&|category| {
        category
            .package_prefixes
            .iter()
            .any(|prefix| package.starts_with(prefix))
    }) {
        return Some(id);
    }
    let is_system = catalog
        .system_package_prefixes
        .iter()
        .any(|prefix| package == *prefix || (prefix.ends_with('.') && package.starts_with(prefix)));
    if is_system {
        return None;
    }
    let name = name.to_lowercase();
    let mentions = |words: &[String]| {
        words
            .iter()
            .any(|word| package.contains(word) || name.contains(word))
    };
    find(&|category| mentions(&category.keywords) && !mentions(&category.keyword_exceptions))
        .or_else(|| (kind == Some(GAME_APP_KIND)).then_some(GAMING_CATEGORY))
}

/// Built-in category of each desktop process name in the catalog.
fn desktop_process_categories() -> &'static HashMap<String, &'static str> {
    static CATEGORIES: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    CATEGORIES.get_or_init(|| {
        catalog()
            .categories
            .iter()
            .flat_map(|category| {
                category.desktop_apps.iter().flat_map(|app| {
                    app.match_names
                        .iter()
                        .chain(std::iter::once(&app.name))
                        .map(|name| (app_name_key(name), category.id.as_str()))
                })
            })
            .collect()
    })
}

/// The built-in category of a desktop app by its name and process names.
pub fn desktop_app_category(name: &str, process_names: &[String]) -> Option<&'static str> {
    let categories = desktop_process_categories();
    std::iter::once(name)
        .chain(
            identifying_process_names(name, process_names)
                .into_iter()
                .map(String::as_str),
        )
        .find_map(|name| categories.get(&app_name_key(name)).copied())
}

/// The process names that identify the app `name`, without launchers that also start other apps.
fn identifying_process_names<'a>(name: &str, process_names: &'a [String]) -> Vec<&'a String> {
    let own = app_name_key(name);
    process_names
        .iter()
        .filter(|process| {
            let key = app_name_key(process);
            key == own || !catalog().shared_process_names.contains(&key)
        })
        .collect()
}

/// A desktop app of a category, with the process names that may be closed for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryDesktopApp {
    pub name: String,
    pub match_names: Vec<String>,
}

impl CategoryDesktopApp {
    const IDENTITY_PREFIX: &str = "category:";

    /// Address of the app in the close rules of a category. The same name always gives the same
    /// identity, so close authorization finds the app again in newly read rules.
    pub fn identity(&self) -> String {
        format!("{}{}", Self::IDENTITY_PREFIX, app_name_key(&self.name))
    }

    /// Whether a close rule stands for an app of a category instead of an app picked by hand.
    pub fn is_identity(identity: &str) -> bool {
        identity.starts_with(Self::IDENTITY_PREFIX)
    }
}

/// The apps a custom category or the exceptions list.
#[derive(Clone, Debug, Default)]
struct ListedMembers {
    packages: HashSet<String>,
    processes: HashSet<String>,
    desktop_apps: Vec<ListedApp>,
}

impl ListedMembers {
    fn from_apps(apps: Vec<ListedApp>) -> Self {
        let mut members = Self::default();
        for app in apps {
            match app.platform {
                AppPlatform::Mobile => {
                    members.packages.insert(app.identity.to_ascii_lowercase());
                }
                AppPlatform::Desktop => {
                    members.processes.extend(
                        normalize_process_match_names(&app.name, app.match_names.clone())
                            .iter()
                            .map(|name| app_name_key(name)),
                    );
                    members.desktop_apps.push(app);
                }
            }
        }
        members
    }
}

/// The members of every category of one vault: its custom categories, the apps no category
/// covers, the apps of its phones, and the desktop apps installed on this computer.
///
/// Membership ignores whether a category is blocked, because a usage limit counts a category
/// either way. Excepted sites and apps belong to no category.
#[derive(Clone, Debug, Default)]
pub struct CategoryMembers {
    websites: CategoryWebsites,
    custom: HashMap<String, ListedMembers>,
    exceptions: ListedMembers,
    phone_apps: Vec<DeviceApp>,
    /// Category of each phone app by package, worked out on first use.
    phone_categories: OnceLock<HashMap<String, Option<&'static str>>>,
    installed: Vec<(&'static str, CategoryDesktopApp)>,
    installed_categories: HashMap<String, &'static str>,
    /// Process names of every installed app by its name key.
    installed_processes: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct StoredCategory {
    id: String,
    #[serde(default)]
    apps: Vec<ListedApp>,
}

/// Reads one optional list of a rules value.
fn read_list<T: serde::de::DeserializeOwned>(value: Option<&Value>) -> Result<Vec<T>, String> {
    value.map_or_else(
        || Ok(Vec::new()),
        |value| {
            Vec::<T>::deserialize(value).map_err(|error| format!("invalid category rules: {error}"))
        },
    )
}

impl CategoryMembers {
    /// Reads the custom categories, exceptions, and phone apps of a rules snapshot.
    pub fn from_root(root: &Value) -> Result<Self, String> {
        Ok(Self {
            websites: CategoryWebsites::from_rules(&root["distractions"]),
            custom: read_list::<StoredCategory>(
                root.pointer("/distractions/customCategoryStacks"),
            )?
            .into_iter()
            .map(|category| (category.id, ListedMembers::from_apps(category.apps)))
            .collect(),
            exceptions: ListedMembers::from_apps(read_list(
                root.pointer("/distractions/exceptionApps"),
            )?),
            phone_apps: read_list(root.get(PHONE_APPS_KEY))?,
            ..Self::default()
        })
    }

    /// Adds the desktop apps installed on this computer, each with the category it was given.
    pub fn add_installed_apps(&mut self, apps: &[DistractionsDesktopAppCandidate]) {
        for app in apps {
            self.installed_processes
                .entry(app_name_key(&app.name))
                .or_default()
                .extend(app.process_names.iter().cloned());
            let Some(category) = app.category.as_deref().and_then(built_in_id) else {
                continue;
            };
            let match_names: Vec<String> = identifying_process_names(&app.name, &app.process_names)
                .into_iter()
                .cloned()
                .collect();
            for name in &match_names {
                self.installed_categories
                    .entry(app_name_key(name))
                    .or_insert(category);
            }
            self.installed.push((
                category,
                CategoryDesktopApp {
                    name: app.name.clone(),
                    match_names,
                },
            ));
        }
    }

    fn phone_categories(&self) -> &HashMap<String, Option<&'static str>> {
        self.phone_categories.get_or_init(|| {
            self.phone_apps
                .iter()
                .map(|app| {
                    (
                        app.package_name.to_ascii_lowercase(),
                        phone_app_category(&app.package_name, &app.name, app.kind.as_deref()),
                    )
                })
                .collect()
        })
    }

    /// The positions in `ids` of the categories that cover a usage source: a host, a package, or
    /// a process name.
    pub fn covering(&self, ids: &[&str], source_type: &str, source_key: &str) -> Vec<usize> {
        let positions = |covers: &dyn Fn(&str) -> bool| {
            ids.iter()
                .enumerate()
                .filter(|(_, id)| covers(id))
                .map(|(position, _)| position)
                .collect()
        };
        match source_type {
            "website" => normalize_host_rule(source_key)
                .map(|host| positions(&|id| self.websites.contains(id, &host)))
                .unwrap_or_default(),
            "mobile-app" => {
                let package = source_key.to_ascii_lowercase();
                if self.exceptions.packages.contains(&package) {
                    return Vec::new();
                }
                // An app that left the phone keeps the usage it already recorded.
                let built_in = self
                    .phone_categories()
                    .get(&package)
                    .copied()
                    .unwrap_or_else(|| phone_app_category(&package, "", None));
                positions(&|id| match self.custom.get(id) {
                    Some(custom) => custom.packages.contains(&package),
                    None => built_in == Some(id),
                })
            }
            "desktop-app" => {
                let process = app_name_key(source_key);
                if self.exceptions.processes.contains(&process) {
                    return Vec::new();
                }
                let built_in = self
                    .installed_categories
                    .get(&process)
                    .or_else(|| desktop_process_categories().get(&process))
                    .copied()
                    .or_else(|| is_store_game_key(&process).then_some(GAMING_CATEGORY))
                    .filter(|_| !is_launcher_name(&process));
                positions(&|id| match self.custom.get(id) {
                    Some(custom) => custom.processes.contains(&process),
                    None => built_in == Some(id),
                })
            }
            _ => Vec::new(),
        }
    }

    /// The Android packages of the category `id`: its installed apps, or the ones a custom
    /// category lists.
    pub fn packages(&self, id: &str) -> Vec<String> {
        let mut packages: Vec<String> = match self.custom.get(id) {
            Some(custom) => custom.packages.iter().cloned().collect(),
            None => self
                .phone_categories()
                .iter()
                .filter(|(_, category)| **category == Some(id))
                .map(|(package, _)| package.clone())
                .collect(),
        };
        packages.retain(|package| !self.exceptions.packages.contains(package));
        packages.sort();
        packages
    }

    /// The desktop apps of the category `id`: the ones installed here and the well-known ones,
    /// which also run without an installed entry, such as games that a store starts.
    ///
    /// A synced rule cannot choose which processes this computer closes, so an app that a custom
    /// category lists only keeps the process names its own name or an installed app vouches for.
    pub fn desktop_apps(&self, id: &str) -> Vec<CategoryDesktopApp> {
        let mut apps: Vec<CategoryDesktopApp> = Vec::new();
        let mut positions = HashMap::new();
        let mut add = |app: CategoryDesktopApp| {
            let key = app_name_key(&app.name);
            if self.exceptions.processes.contains(&key) || is_protected_desktop_app_name(&app.name)
            {
                return;
            }
            let position = *positions.entry(key).or_insert_with(|| {
                apps.push(CategoryDesktopApp {
                    name: app.name,
                    match_names: Vec::new(),
                });
                apps.len() - 1
            });
            let match_names = &mut apps[position].match_names;
            for name in app.match_names {
                if !is_protected_desktop_app_name(&name)
                    && !self.exceptions.processes.contains(&app_name_key(&name))
                    && !match_names.contains(&name)
                {
                    match_names.push(name);
                }
            }
        };
        if let Some(custom) = self.custom.get(id) {
            for app in &custom.desktop_apps {
                let installed = self
                    .installed_processes
                    .get(&app_name_key(&app.name))
                    .map_or(&[][..], Vec::as_slice);
                add(CategoryDesktopApp {
                    name: app.name.clone(),
                    match_names: trusted_process_match_names(
                        &app.name,
                        app.match_names.clone(),
                        installed,
                    ),
                });
            }
        } else {
            for (_, app) in self
                .installed
                .iter()
                .filter(|(category, _)| *category == id)
            {
                add(app.clone());
            }
            for app in catalog()
                .categories
                .iter()
                .filter(|category| category.id == id)
                .flat_map(|category| &category.desktop_apps)
            {
                add(CategoryDesktopApp {
                    name: app.name.clone(),
                    match_names: app.match_names.clone(),
                });
            }
        }
        apps.retain(|app| !app.match_names.is_empty());
        apps
    }

    /// The desktop apps whose time a limit on the category `id` counts. Launchers are left out
    /// unless a custom category lists them.
    pub fn limited_desktop_apps(&self, id: &str) -> Vec<CategoryDesktopApp> {
        let mut apps = self.desktop_apps(id);
        if !self.custom.contains_key(id) {
            for app in &mut apps {
                app.match_names.retain(|name| !is_launcher_name(name));
            }
            apps.retain(|app| !app.match_names.is_empty());
        }
        apps
    }
}

/// The catalog's own copy of a built-in category id.
fn built_in_id(id: &str) -> Option<&'static str> {
    catalog()
        .categories
        .iter()
        .map(|category| category.id.as_str())
        .find(|known| *known == id)
}

/// The categories whose apps are blocked: enabled built-in app categories and enabled custom
/// categories.
pub fn blocked_app_categories(root: &Value) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct CustomToggle {
        id: String,
        #[serde(default)]
        enabled: bool,
    }
    let built_in = read_list::<CategoryRule>(root.pointer("/distractions/blockedAppCategories"))?;
    let custom = read_list::<CustomToggle>(root.pointer("/distractions/customCategoryStacks"))?;
    Ok(built_in
        .into_iter()
        .filter(|category| category.enabled)
        .map(|category| category.id)
        .chain(
            custom
                .into_iter()
                .filter(|category| category.enabled)
                .map(|category| category.id),
        )
        .collect())
}

/// The Android packages the category toggles block, once each and in a stable order.
pub fn blocked_packages(root: &Value) -> Result<Vec<String>, String> {
    let members = CategoryMembers::from_root(root)?;
    let mut seen = HashSet::new();
    Ok(blocked_app_categories(root)?
        .iter()
        .flat_map(|id| members.packages(id))
        .filter(|package| seen.insert(package.clone()))
        .collect())
}

/// Name keys of the desktop apps that no category covers. A process with one of these names stays
/// out of every category, also when a category knows it by another name.
pub fn excepted_desktop_names(root: &Value) -> Result<HashSet<String>, String> {
    Ok(CategoryMembers::from_root(root)?.exceptions.processes)
}

/// The desktop apps the category toggles block, once each.
pub fn blocked_desktop_apps(
    root: &Value,
    installed: &[DistractionsDesktopAppCandidate],
) -> Result<Vec<CategoryDesktopApp>, String> {
    let mut members = CategoryMembers::from_root(root)?;
    members.add_installed_apps(installed);
    let mut seen = HashSet::new();
    Ok(blocked_app_categories(root)?
        .iter()
        .flat_map(|id| members.desktop_apps(id))
        .filter(|app| seen.insert(app_name_key(&app.name)))
        .collect())
}

#[cfg(test)]
mod tests;
