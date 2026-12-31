use super::super::catalog::store_games::StoreGames;
use super::super::processes::{observe_linux_process, scan_blocked_desktop_app_matches};
use super::*;
use std::{
    fs,
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
};

const COMMON: &str = "/home/ana/.local/share/Steam/steamapps/common";
const WINE_LOADER: &str =
    "/home/ana/.local/share/Steam/steamapps/common/Proton 9.0/files/bin/wine64-preloader";

/// A `/proc` tree in a temporary folder, removed when dropped.
struct ProcTree(PathBuf);

impl ProcTree {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ganbaru-process-scan-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn process(&self, id: u32, executable: &str, command: &str, folder: &str) -> PathBuf {
        let path = self.0.join(id.to_string());
        fs::create_dir_all(&path).unwrap();
        let user = fs::metadata(&path).unwrap().uid();
        fs::write(
            path.join("status"),
            format!("Name:\tx\nUid:\t{user}\t{user}\t{user}\t{user}\n"),
        )
        .unwrap();
        fs::write(
            path.join("stat"),
            format!("{id} (x) S 1 {id} {id} 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 4242\n"),
        )
        .unwrap();
        let name = command.rsplit(['/', '\\']).next().unwrap();
        fs::write(path.join("comm"), format!("{name}\n")).unwrap();
        fs::write(path.join("cmdline"), format!("{command}\0-fullscreen\0")).unwrap();
        symlink(executable, path.join("exe")).unwrap();
        symlink(folder, path.join("cwd")).unwrap();
        path
    }
}

impl Drop for ProcTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn games() -> StoreGames {
    StoreGames::of_steam(&[
        (10, "Hollow Cave", "Hollow Cave"),
        (20, "Far Isles", "FarIsles"),
    ])
}

fn rule(identity: &str, name: &str) -> DistractionsDesktopAppRuleInput {
    DistractionsDesktopAppRuleInput {
        name: identity.to_string(),
        match_names: vec![name.to_string()],
        rule_identity: DistractionsDesktopRuleIdentity::DesktopApp {
            rule_id: identity.to_string(),
        },
    }
}

fn scan(root: &Path, excepted: &[&str]) -> Vec<(u32, String)> {
    let excepted = excepted.iter().map(ToString::to_string).collect();
    let mut found = scan_blocked_desktop_app_matches(
        root,
        1,
        vec![
            rule("category:hollow cave", "steam_app_10"),
            rule("category:far isles", "steam_app_20"),
            rule("picked", "isles-server"),
        ],
        &excepted,
        &games(),
        |_| None,
        || false,
    )
    .into_iter()
    .map(|found| (found.process_id, found.process_name))
    .collect::<Vec<_>>();
    found.sort();
    found
}

#[test]
fn games_are_recognized_by_the_program_they_run() {
    let tree = ProcTree::new("programs");
    let key = |id, executable: &str, command: &str, folder: &str| {
        let path = tree.process(id, executable, command, folder);
        let names = observe_linux_process(&path, id, &games())
            .unwrap()
            .match_names;
        names
            .into_iter()
            .find(|name| name.starts_with("steam_app_"))
    };
    let native = format!("{COMMON}/Hollow Cave/bin/cave.x86_64");
    let first = Some("steam_app_10".to_string());

    assert_eq!(key(11, &native, "./cave.x86_64", "/"), first);
    assert_eq!(key(12, &format!("{native} (deleted)"), "cave", "/"), first);
    assert_eq!(
        key(13, WINE_LOADER, "S:\\common\\Hollow Cave\\cave.exe", "/"),
        first
    );
    assert_eq!(
        key(
            14,
            WINE_LOADER,
            "bin\\cave.exe",
            &format!("{COMMON}/Hollow Cave")
        ),
        first
    );
    assert_eq!(
        key(15, WINE_LOADER, "C:\\windows\\system32\\services.exe", "/"),
        None
    );
    // A program that only works in the folder of a game, such as a shell, is not the game.
    assert_eq!(
        key(
            16,
            "/usr/bin/bash",
            "bash",
            &format!("{COMMON}/Hollow Cave")
        ),
        None
    );
    assert_eq!(
        key(
            17,
            "/home/ana/.local/share/Steam/ubuntu12_32/steam",
            "steam",
            "/"
        ),
        None
    );
}

#[test]
fn installed_games_do_not_change_the_identity_of_a_process() {
    let tree = ProcTree::new("identity");
    let path = tree.process(21, &format!("{COMMON}/FarIsles/isles"), "isles", "/");
    let identity = |games: &StoreGames| {
        observe_linux_process(&path, 21, games)
            .unwrap()
            .process_identity
    };
    assert_eq!(identity(&games()), identity(&StoreGames::of_steam(&[])));
}

#[test]
fn an_excepted_process_matches_only_the_rules_that_name_it() {
    let tree = ProcTree::new("exceptions");
    tree.process(31, &format!("{COMMON}/Hollow Cave/cave"), "cave", "/");
    tree.process(32, &format!("{COMMON}/FarIsles/isles"), "isles", "/");
    tree.process(
        33,
        &format!("{COMMON}/FarIsles/isles-server"),
        "isles-server",
        "/",
    );

    let ids = |excepted: &[&str]| {
        scan(&tree.0, excepted)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&[]), [31, 32, 33]);
    assert_eq!(ids(&["cave"]), [32, 33]);
    assert_eq!(ids(&["steam_app_20"]), [31, 33]);
}
