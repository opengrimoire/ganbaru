//! Games that Steam, Epic Games, and GOG installed on this computer, recognized by the folder that
//! their programs run from.
//!
//! A store keeps running to download and update games, so its own time says little about playing.
//! The folder of a game identifies it whatever its program is called, also under Proton, whose
//! programs run inside a shared Wine loader. Every file here belongs to the stores and is read
//! within bounds; a missing or unreadable one only leaves its games out.

use ganbaru_distractions::app_categories::{
    EPIC_GAME_PREFIX, GAMING_CATEGORY, GOG_GAME_PREFIX, is_steam_software, steam_app_key,
};
use ganbaru_distractions::contracts::DistractionsDesktopAppCandidate;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use steam_app_info::SteamAppKind;

mod steam_app_info;
mod vdf;

const MAX_STORE_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_STEAM_LIBRARIES: usize = 64;
const MAX_INSTALLED_GAMES: usize = 4_096;

/// Programs that games start beside themselves, by the start of their file name. They report
/// crashes or guard the game and can outlive it.
const HELPER_PROGRAM_PREFIXES: [&str; 9] = [
    "beservice",
    "bssndrpt",
    "bugsplat",
    "crashhandler",
    "crashpad_handler",
    "crashreport",
    "crashsender",
    "easyanticheat",
    "unitycrashhandler",
];

/// Steam's own compatibility tools, for when Steam has no cached type for them.
const STEAM_TOOL_NAME_PREFIXES: [&str; 3] = ["Proton ", "Steam Linux Runtime", "Steamworks Common"];

#[derive(Debug)]
struct StoreGame {
    name: String,
    /// Name that stands for the game among the names of its processes.
    key: String,
    store: &'static str,
}

/// Where the stores keep their records on this computer.
#[derive(Debug, Default)]
pub struct StoreRoots {
    steam: Vec<PathBuf>,
    heroic: Vec<PathBuf>,
    epic_manifests: Vec<PathBuf>,
}

impl StoreRoots {
    #[cfg(target_os = "linux")]
    fn of_this_computer() -> Self {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Self::default();
        };
        let data_home = std::env::var_os("XDG_DATA_HOME")
            .map_or_else(|| home.join(".local/share"), PathBuf::from);
        Self {
            steam: vec![
                data_home.join("Steam"),
                home.join(".local/share/Steam"),
                home.join(".steam/steam"),
                home.join(".steam/root"),
                home.join(".steam/debian-installation"),
                home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
                home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
                home.join("snap/steam/common/.local/share/Steam"),
            ],
            heroic: vec![
                home.join(".config/heroic"),
                home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
            ],
            epic_manifests: Vec::new(),
        }
    }

    #[cfg(windows)]
    fn of_this_computer() -> Self {
        let folder = |variable: &str, path: &str| {
            std::env::var_os(variable)
                .map(|root| PathBuf::from(root).join(path))
                .into_iter()
                .collect::<Vec<_>>()
        };
        Self {
            steam: folder("ProgramFiles(x86)", "Steam"),
            heroic: folder("APPDATA", "heroic"),
            epic_manifests: folder("PROGRAMDATA", "Epic\\EpicGamesLauncher\\Data\\Manifests"),
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn of_this_computer() -> Self {
        Self::default()
    }
}

/// The installed games of the stores and the folders that identify them.
#[derive(Debug, Default)]
pub struct StoreGames {
    games: Vec<StoreGame>,
    /// Key of each Steam game by the lowercase name of its folder in `steamapps/common`.
    steam_folders: HashMap<String, String>,
    /// Folder and key of each game of the other stores.
    folders: Vec<(String, String)>,
}

impl StoreGames {
    pub fn installed() -> Self {
        Self::from_roots(&StoreRoots::of_this_computer())
    }

    fn from_roots(roots: &StoreRoots) -> Self {
        let mut games = Self::default();
        let mut seen = HashSet::new();
        for root in &roots.steam {
            // Several of the usual places are links to one installation.
            if let Ok(root) = root.canonicalize() {
                if seen.insert(root.clone()) {
                    games.add_steam(&root);
                }
            }
        }
        for root in &roots.heroic {
            games.add_heroic(root);
        }
        for folder in &roots.epic_manifests {
            games.add_epic_manifests(folder);
        }
        games
    }

    /// The games as installed apps, for rules, limits, and the app picker.
    pub fn candidates(&self) -> impl Iterator<Item = DistractionsDesktopAppCandidate> + '_ {
        self.games
            .iter()
            .map(|game| DistractionsDesktopAppCandidate {
                name: game.name.clone(),
                source: game.store.to_owned(),
                detail: None,
                // The title is left out, since an unrelated program can share a short one.
                process_names: vec![game.key.clone()],
                category: Some(GAMING_CATEGORY.to_owned()),
            })
    }

    /// The name of the installed game that the program at `path` belongs to. The path may be a
    /// Windows path, as Proton shows it.
    pub fn key_for_program(&self, path: &str) -> Option<&str> {
        let path = comparable_path(path);
        let (folder, program) = path.rsplit_once('/')?;
        if HELPER_PROGRAM_PREFIXES
            .iter()
            .any(|prefix| program.starts_with(prefix))
        {
            return None;
        }
        // The rest of the path stays valid inside the containers that Steam runs games in, which
        // may show the library at another place. Proton maps drive S to the library.
        let in_steam_library = folder
            .split_once("/steamapps/common/")
            .map(|(_, rest)| rest)
            .or_else(|| folder.strip_prefix("s:/common/"));
        if let Some(rest) = in_steam_library {
            let folder = rest.split('/').next().unwrap_or(rest);
            return self.steam_folders.get(folder).map(String::as_str);
        }
        self.folders
            .iter()
            .find(|(game, _)| {
                folder
                    .strip_prefix(game.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .map(|(_, key)| key.as_str())
    }

    fn add_steam(&mut self, root: &Path) {
        let mut libraries = vec![root.to_path_buf()];
        if let Some(text) = read_text(&root.join("steamapps/libraryfolders.vdf")) {
            libraries.extend(
                vdf::text_values(&text)
                    .into_iter()
                    .filter(|value| value.depth == 2 && value.key.eq_ignore_ascii_case("path"))
                    .map(|value| PathBuf::from(value.value)),
            );
        }
        let mut seen = HashSet::new();
        let mut apps = HashMap::new();
        for library in libraries.into_iter().take(MAX_STEAM_LIBRARIES) {
            let Ok(library) = library.canonicalize() else {
                continue;
            };
            if seen.insert(library.clone()) {
                read_steam_library(&library.join("steamapps"), &mut apps);
            }
        }
        let kinds =
            steam_app_info::app_kinds(&root.join("appcache"), &apps.keys().copied().collect());
        for (id, app) in apps {
            let is_game = !is_steam_software(id)
                && match kinds.get(&id) {
                    Some(kind) => *kind == SteamAppKind::Game,
                    None => !STEAM_TOOL_NAME_PREFIXES
                        .iter()
                        .any(|prefix| app.name.starts_with(prefix)),
                };
            let key = steam_app_key(id);
            if is_game && self.add_game(app.name, key.clone(), "Steam") {
                self.steam_folders.insert(app.folder.to_lowercase(), key);
            }
        }
    }

    /// Reads the Epic Games and GOG games that Heroic Games Launcher installed.
    fn add_heroic(&mut self, root: &Path) {
        #[derive(Deserialize)]
        struct EpicGame {
            title: String,
            install_path: String,
            #[serde(default)]
            is_dlc: bool,
        }
        #[derive(Deserialize)]
        struct GogGames {
            installed: Vec<GogGame>,
        }
        #[derive(Deserialize)]
        struct GogGame {
            #[serde(rename = "appName")]
            id: String,
            install_path: String,
            #[serde(default)]
            is_dlc: bool,
        }
        let epic: HashMap<String, EpicGame> =
            read_json(&root.join("legendaryConfig/legendary/installed.json")).unwrap_or_default();
        for (id, game) in epic.into_iter().filter(|(_, game)| !game.is_dlc) {
            let key = format!("{EPIC_GAME_PREFIX}{id}");
            self.add_folder_game(game.title, key, "Epic Games", &game.install_path);
        }
        let gog: Option<GogGames> = read_json(&root.join("gog_store/installed.json"));
        for game in gog.into_iter().flat_map(|games| games.installed) {
            // GOG's own record has no title, and the folder is named after the game.
            let name = comparable_separators(&game.install_path)
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            if !game.is_dlc {
                let key = format!("{GOG_GAME_PREFIX}{}", game.id);
                self.add_folder_game(name, key, "GOG", &game.install_path);
            }
        }
    }

    /// Reads the records of the Epic Games Launcher, one file per installed item.
    fn add_epic_manifests(&mut self, folder: &Path) {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Manifest {
            app_name: String,
            display_name: String,
            install_location: String,
            #[serde(default)]
            app_categories: Vec<String>,
        }
        for path in files_with_extension(folder, "item") {
            let Some(manifest) = read_json::<Manifest>(&path) else {
                continue;
            };
            // Unreal Engine and its content are installed through the same launcher.
            if manifest.app_categories.iter().any(|name| name == "games") {
                self.add_folder_game(
                    manifest.display_name,
                    format!("{EPIC_GAME_PREFIX}{}", manifest.app_name),
                    "Epic Games",
                    &manifest.install_location,
                );
            }
        }
    }

    fn add_folder_game(&mut self, name: String, key: String, store: &'static str, folder: &str) {
        let folder = comparable_path(folder);
        // The root of a drive or a top folder of Linux would claim unrelated programs.
        let least_depth = if folder.starts_with('/') { 2 } else { 1 };
        if folder.matches('/').count() < least_depth {
            return;
        }
        if self.add_game(name, key.clone(), store) {
            self.folders.push((folder, key));
        }
    }

    fn add_game(&mut self, name: String, key: String, store: &'static str) -> bool {
        if name.trim().is_empty() || self.games.len() >= MAX_INSTALLED_GAMES {
            return false;
        }
        self.games.push(StoreGame { name, key, store });
        true
    }
}

struct SteamApp {
    name: String,
    folder: String,
}

/// Adds the apps whose install records are in one `steamapps` folder.
fn read_steam_library(steamapps: &Path, apps: &mut HashMap<u32, SteamApp>) {
    for path in files_with_extension(steamapps, "acf") {
        let Some(text) = read_text(&path) else {
            continue;
        };
        let values = vdf::text_values(&text);
        let value = |key: &str| {
            values
                .iter()
                .find(|value| value.depth == 1 && value.key.eq_ignore_ascii_case(key))
                .map(|value| value.value.clone())
        };
        let (Some(id), Some(name), Some(folder)) = (
            value("appid").and_then(|id| id.parse().ok()),
            value("name"),
            value("installdir").filter(|folder| !folder.is_empty()),
        ) else {
            continue;
        };
        apps.entry(id).or_insert(SteamApp { name, folder });
    }
}

fn files_with_extension(folder: &Path, extension: &str) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .take(MAX_INSTALLED_GAMES)
        .collect()
}

fn read_text(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_STORE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_STORE_FILE_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&read_text(path)?).ok()
}

fn comparable_separators(path: &str) -> String {
    path.replace('\\', "/")
}

/// One spelling for a path of this computer and the same path as a Wine program sees it, where
/// drive Z is the root of the computer and letter case carries no meaning.
fn comparable_path(path: &str) -> String {
    let path = comparable_separators(path).to_lowercase();
    path.strip_prefix("z:")
        .unwrap_or(&path)
        .trim_end_matches('/')
        .to_owned()
}

#[cfg(test)]
impl StoreGames {
    /// Installed Steam games given as app id, name, and folder.
    pub(crate) fn of_steam(games: &[(u32, &str, &str)]) -> Self {
        let mut installed = Self::default();
        for (id, name, folder) in games {
            let key = steam_app_key(*id);
            installed.add_game((*name).to_owned(), key.clone(), "Steam");
            installed.steam_folders.insert(folder.to_lowercase(), key);
        }
        installed
    }
}

#[cfg(test)]
mod tests;
