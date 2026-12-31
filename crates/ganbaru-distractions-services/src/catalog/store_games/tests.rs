use super::steam_app_info::{SteamAppKind, app_kinds};
use super::*;
use std::fs;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("ganbaru-games-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn write_steam_app(&self, library: &str, id: u32, name: &str, folder: &str) {
        self.write(
            &format!("{library}/steamapps/appmanifest_{id}.acf"),
            format!(
                "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\
                 \"installdir\"\t\t\"{folder}\"\n\t\"UserConfig\"\n\t{{\n\t\t\"name\"\t\t\"x\"\n\t}}\n}}\n"
            ),
        );
    }

    fn steam_games(&self) -> StoreGames {
        StoreGames::from_roots(&StoreRoots {
            steam: vec![self.0.join("steam"), self.0.join("steam/../steam")],
            ..StoreRoots::default()
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(games: &StoreGames) -> Vec<String> {
    let mut names = games.candidates().map(|app| app.name).collect::<Vec<_>>();
    names.sort();
    names
}

/// The document of one app: `appinfo { appid, extended { type }, common { name, type } }`, with
/// keys as positions in [`KEYS`].
const KEYS: &[u8] = b"appinfo\0appid\0extended\0common\0name\0type\0";

fn app_document(kind: &str) -> Vec<u8> {
    let mut data = Vec::new();
    let mut put = |kind: u8, key: u32, value: &[u8]| {
        data.push(kind);
        data.extend(key.to_le_bytes());
        data.extend(value);
    };
    put(0, 0, b"");
    put(2, 1, &7u32.to_le_bytes());
    put(0, 2, b"");
    put(1, 5, b"extra\0");
    put(7, 1, &7u64.to_le_bytes());
    data.push(8);
    let mut put = |kind: u8, key: u32, value: &[u8]| {
        data.push(kind);
        data.extend(key.to_le_bytes());
        data.extend(value);
    };
    put(0, 3, b"");
    put(1, 4, b"Some name\0");
    put(1, 5, format!("{kind}\0").as_bytes());
    data.extend([8, 8, 8]);
    data
}

fn single_app_info(apps: &[(u32, &str)]) -> Vec<u8> {
    let mut records = Vec::new();
    for (id, kind) in apps {
        let document = app_document(kind);
        records.extend(id.to_le_bytes());
        records.extend((60 + document.len() as u32).to_le_bytes());
        records.extend([0; 60]);
        records.extend(document);
    }
    records.extend([0; 4]);
    let mut file = 0x0756_4429u32.to_le_bytes().to_vec();
    file.extend(1u32.to_le_bytes());
    file.extend((16 + records.len() as u64).to_le_bytes());
    file.extend(records);
    file.extend(6u32.to_le_bytes());
    file.extend(KEYS);
    file
}

fn shard(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut index = Vec::new();
    for (id, kind) in entries {
        let mut rest = vec![0; 37];
        rest.extend(kind.to_le_bytes());
        // The rest of an entry has a variable length.
        rest.extend(vec![0; 25 + (*id as usize % 7)]);
        index.extend(id.to_le_bytes());
        index.extend([0; 8]);
        index.extend((rest.len() as u32).to_le_bytes());
        index.extend(rest);
    }
    let mut file = 0x0756_442au32.to_le_bytes().to_vec();
    for field in [
        1,
        0,
        256,
        entries.len() as u32,
        index.len() as u32,
        0,
        0,
        0,
        0,
        0,
    ] {
        file.extend(field.to_le_bytes());
    }
    file.extend(index);
    file
}

#[test]
fn steam_games_of_every_library_are_found_without_tools_and_programs() {
    let folder = Folder::new("libraries");
    let second = folder.0.join("second");
    folder.write(
        "steam/steamapps/libraryfolders.vdf",
        format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\"{}\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"10\"\t\"5\"\n\t\t}}\n\t}}\n\t\
             \"1\"\n\t{{\n\t\t\"path\"\t\"{}\"\n\t}}\n}}\n",
            folder.0.join("steam").display(),
            second.display()
        ),
    );
    folder.write_steam_app("steam", 10, "Hollow Cave", "Hollow Cave");
    folder.write_steam_app("steam", 11, "Cave Soundtrack", "Cave Soundtrack");
    folder.write_steam_app("steam", 12, "Unknown Quest", "Unknown Quest");
    folder.write_steam_app("steam", 2_805_730, "Proton 9.0", "Proton 9.0 (Beta)");
    // Steam gives this wallpaper program a type of its own choice.
    folder.write_steam_app("steam", 431_960, "Wallpaper Engine", "wallpaper_engine");
    folder.write_steam_app("second", 13, "Far Demo", "Far Demo");
    folder.write(
        "steam/appcache/appinfo.vdf",
        single_app_info(&[
            (10, "game"),
            (99, "Game"),
            (11, "Music"),
            (431_960, "Game"),
            (13, "Demo"),
        ]),
    );

    let games = folder.steam_games();

    assert_eq!(names(&games), ["Far Demo", "Hollow Cave", "Unknown Quest"]);
    let app = games
        .candidates()
        .find(|app| app.name == "Hollow Cave")
        .unwrap();
    assert_eq!(app.category.as_deref(), Some("gaming"));
    assert_eq!(app.process_names, ["steam_app_10"]);
}

#[test]
fn app_types_are_read_from_both_cache_formats_and_damage_leaves_them_unknown() {
    let folder = Folder::new("types");
    let ids = HashSet::from([570, 228_980, 1_245_620]);
    let kinds = || app_kinds(&folder.0, &ids);
    assert!(kinds().is_empty());

    let single = single_app_info(&[(570, "Game"), (228_980, "Tool")]);
    folder.write("appinfo.vdf", &single);
    let expected = HashMap::from([(570, SteamAppKind::Game), (228_980, SteamAppKind::Other)]);
    assert_eq!(kinds(), expected);
    for length in 0..single.len() {
        folder.write("appinfo.vdf", &single[..length]);
        kinds();
    }

    for id in &ids {
        let kind = match id {
            570 => 1,
            228_980 => 4,
            _ => 8,
        };
        let mut mixed = *id;
        mixed ^= mixed >> 16;
        mixed = mixed.wrapping_mul(0x85eb_ca6b);
        mixed ^= mixed >> 13;
        mixed = mixed.wrapping_mul(0xc2b2_ae35);
        mixed ^= mixed >> 16;
        let file = shard(&[(1, 1), (*id, kind), (3, 1)]);
        folder.write(&format!("appinfo/appinfo_{:02x}.vdf", mixed & 0xff), &file);
    }
    let read = kinds();
    assert_eq!(read.get(&570), Some(&SteamAppKind::Game));
    assert_eq!(read.get(&228_980), Some(&SteamAppKind::Other));
    assert_eq!(read.get(&1_245_620), Some(&SteamAppKind::Game));
}

#[test]
fn a_program_belongs_to_the_game_whose_folder_it_runs_from() {
    let mut games =
        StoreGames::of_steam(&[(730, "Counter-Strike 2", "Counter-Strike Global Offensive")]);
    games.add_folder_game(
        "Far Isles".into(),
        "epic_app_isles".into(),
        "Epic Games",
        "/home/ana/Games/Heroic/FarIsles/",
    );
    games.add_folder_game(
        "Drive".into(),
        "epic_app_drive".into(),
        "Epic Games",
        "D:\\Drive",
    );
    games.add_folder_game(
        "Root".into(),
        "epic_app_root".into(),
        "Epic Games",
        "/games",
    );
    let key = |path: &str| games.key_for_program(path);

    let steam = Some("steam_app_730");
    let common = "/mnt/games/SteamLibrary/steamapps/common";
    assert_eq!(
        key(&format!(
            "{common}/Counter-Strike Global Offensive/game/bin/linuxsteamrt64/cs2"
        )),
        steam
    );
    assert_eq!(
        key("S:\\common\\Counter-Strike Global Offensive\\cs2.exe"),
        steam
    );
    assert_eq!(
        key("Z:\\mnt\\SteamApps\\Common\\counter-strike global offensive\\cs2.exe"),
        steam
    );
    assert_eq!(
        key(&format!(
            "{common}/SteamLinuxRuntime_sniper/pressure-vessel/bin/pv-adverb"
        )),
        None
    );
    assert_eq!(
        key(&format!(
            "{common}/Counter-Strike Global Offensive/UnityCrashHandler64.exe"
        )),
        None
    );
    assert_eq!(key("/home/ana/.local/share/Steam/ubuntu12_32/steam"), None);

    assert_eq!(
        key("Z:\\home\\ana\\Games\\Heroic\\FarIsles\\isles.exe"),
        Some("epic_app_isles")
    );
    assert_eq!(key("/home/ana/Games/Heroic/FarIsles 2/isles"), None);
    assert_eq!(key("D:\\Drive\\drive.exe"), Some("epic_app_drive"));
    assert_eq!(key("/games/other/tool"), None);
    assert_eq!(key("C:\\windows\\system32\\services.exe"), None);
    assert_eq!(key("cs2"), None);
}

#[test]
fn epic_and_gog_games_are_found_through_their_launchers() {
    let folder = Folder::new("launchers");
    folder.write(
        "heroic/legendaryConfig/legendary/installed.json",
        r#"{"Isles": {"title": "Far Isles", "install_path": "/home/ana/Games/FarIsles", "is_dlc": false, "version": "1"},
            "IslesMap": {"title": "Map pack", "install_path": "/home/ana/Games/FarIsles", "is_dlc": true}}"#,
    );
    folder.write(
        "heroic/gog_store/installed.json",
        r#"{"installed": [{"appName": "1207", "install_path": "/home/ana/Games/Old Keep", "platform": "windows"}]}"#,
    );
    folder.write(
        "manifests/A1.item",
        "{\"AppName\": \"Fort\", \"DisplayName\": \"Fort Night\", \"InstallLocation\": \"D:\\\\Epic\\\\Fort\", \
          \"AppCategories\": [\"public\", \"games\", \"applications\"]}",
    );
    folder.write(
        "manifests/A2.item",
        r#"{"AppName": "UE_5.7", "DisplayName": "Unreal Engine", "InstallLocation": "D:\\Epic\\UE_5.7", "AppCategories": ["public", "engines"]}"#,
    );
    folder.write("manifests/broken.item", "{");

    let games = StoreGames::from_roots(&StoreRoots {
        heroic: vec![folder.0.join("heroic"), folder.0.join("absent")],
        epic_manifests: vec![folder.0.join("manifests")],
        ..StoreRoots::default()
    });

    assert_eq!(names(&games), ["Far Isles", "Fort Night", "Old Keep"]);
    assert_eq!(
        games.key_for_program("/home/ana/Games/Old Keep/keep.exe"),
        Some("gog_app_1207")
    );
    assert_eq!(
        games.key_for_program("d:\\epic\\fort\\fort.exe"),
        Some("epic_app_Fort")
    );
    assert_eq!(games.key_for_program("d:\\epic\\ue_5.7\\editor.exe"), None);
}

#[test]
fn text_values_keep_their_depth_and_escapes() {
    let values = vdf::text_values(
        "// note\n\"a\" { \"path\" \"D:\\\\Games\\\"x\" \"b\" { \"path\" \"deep\" } } \"open",
    );
    assert_eq!(
        values
            .iter()
            .map(|value| (value.depth, value.key.as_str(), value.value.as_str()))
            .collect::<Vec<_>>(),
        [(1, "path", "D:\\Games\"x"), (2, "path", "deep")]
    );
}
