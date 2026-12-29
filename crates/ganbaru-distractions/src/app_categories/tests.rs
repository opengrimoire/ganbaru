use super::*;
use serde_json::json;

fn installed(
    name: &str,
    category: &str,
    process_names: &[&str],
) -> DistractionsDesktopAppCandidate {
    DistractionsDesktopAppCandidate {
        name: name.into(),
        source: "Linux".into(),
        detail: None,
        process_names: process_names.iter().map(ToString::to_string).collect(),
        category: Some(category.into()),
    }
}

fn root() -> Value {
    json!({
        "distractions": {
            "blockedAppCategories": [
                { "id": "social-media", "enabled": true },
                { "id": "gaming", "enabled": true },
                { "id": "news", "enabled": false }
            ],
            "customCategoryStacks": [
                {
                    "id": "custom-reading",
                    "name": "Reading",
                    "enabled": false,
                    "hosts": [{ "host": "novels.example", "enabled": true }],
                    "apps": [
                        { "platform": "mobile", "identity": "com.example.novels", "name": "Novels", "matchNames": [] },
                        { "platform": "desktop", "identity": "foliate", "name": "Foliate", "matchNames": ["foliate", "important-tool"] }
                    ]
                }
            ],
            "exceptionApps": [
                { "platform": "mobile", "identity": "org.lichess.mobileV2", "name": "Lichess", "matchNames": [] },
                { "platform": "desktop", "identity": "steam", "name": "Steam", "matchNames": ["steam"] }
            ]
        },
        "phoneApps": [
            { "name": "Instagram", "packageName": "com.instagram.android" },
            { "name": "Unknown Quest", "packageName": "com.example.quest", "kind": "game" },
            { "name": "Lichess", "packageName": "org.lichess.mobileV2", "kind": "game" },
            { "name": "BBC News", "packageName": "bbc.mobile.news.ww" },
            { "name": "Calculator", "packageName": "com.example.calculator" }
        ]
    })
}

#[test]
fn catalog_categories_are_the_website_categories_and_list_each_app_once() {
    let ids: Vec<&str> = catalog()
        .categories
        .iter()
        .map(|category| category.id.as_str())
        .collect();
    let websites: Vec<&str> =
        ganbaru_distractions_authority::website_categories::website_categories()
            .iter()
            .map(|category| category.id.as_str())
            .collect();
    assert_eq!(ids, websites);
    let mut packages = HashSet::new();
    let mut processes = HashSet::new();
    for category in &catalog().categories {
        for package in &category.packages {
            assert!(packages.insert(package), "{package} is listed twice");
            assert_eq!(package, &package.to_ascii_lowercase());
        }
        for app in &category.desktop_apps {
            assert!(!app.match_names.is_empty(), "{} matches nothing", app.name);
            for name in &app.match_names {
                assert!(processes.insert(name), "{name} is listed twice");
                assert_eq!(name, &app_name_key(name));
                assert!(!is_protected_desktop_app_name(name), "{name} is protected");
            }
        }
        for word in category.keywords.iter().chain(&category.keyword_exceptions) {
            assert_eq!(word, &word.to_lowercase());
        }
    }
}

#[test]
fn common_phone_apps_land_in_the_category_people_expect() {
    for (package, name, category) in [
        ("com.instagram.android", "Instagram", "social-media"),
        ("com.zhiliaoapp.musically", "TikTok", "social-media"),
        ("com.google.android.youtube", "YouTube", "streaming"),
        ("com.netflix.mediaclient", "Netflix", "streaming"),
        ("com.supercell.clashroyale", "Clash Royale", "gaming"),
        ("com.roblox.client", "Roblox", "gaming"),
        ("com.mojang.minecraftpe", "Minecraft", "gaming"),
        ("com.dts.freefireth", "Free Fire", "gaming"),
        ("com.epicgames.fortnite", "Fortnite", "gaming"),
        ("com.chess", "Chess", "gaming"),
        ("org.lichess.mobileV2", "Lichess", "gaming"),
        ("com.tinder", "Tinder", "dating"),
        (
            "com.amazon.mShop.android.shopping",
            "Amazon Shopping",
            "shopping",
        ),
    ] {
        assert_eq!(
            phone_app_category(package, name, None),
            Some(category),
            "{name}"
        );
    }
}

#[test]
fn unknown_apps_need_the_game_mark_and_system_apps_need_an_exact_entry() {
    assert_eq!(phone_app_category("com.example.quest", "Quest", None), None);
    assert_eq!(
        phone_app_category("com.example.quest", "Quest", Some(GAME_APP_KIND)),
        Some(GAMING_CATEGORY)
    );
    assert_eq!(
        phone_app_category(
            "com.samsung.android.game.gametools",
            "Casino",
            Some(GAME_APP_KIND)
        ),
        None
    );
    for (package, name) in [
        ("com.whatsapp", "WhatsApp"),
        ("com.android.chrome", "Chrome"),
        ("com.google.android.apps.maps", "Maps"),
        ("com.spotify.music", "Spotify"),
        ("com.android.vending", "Google Play Store"),
    ] {
        assert_eq!(phone_app_category(package, name, None), None, "{name}");
    }
}

#[test]
fn a_shared_launcher_does_not_give_an_app_its_category() {
    let names = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        desktop_app_category("Steam", &names(&["steam"])),
        Some("gaming")
    );
    assert_eq!(
        desktop_app_category("Notes Tool", &names(&["steam", "java"])),
        None
    );
    assert_eq!(
        desktop_app_category("Prism Launcher", &names(&["prismlauncher"])),
        Some("gaming")
    );
}

#[test]
fn blocked_packages_follow_the_toggles_and_leave_exceptions_out() {
    let mut root = root();
    assert_eq!(
        blocked_packages(&root).unwrap(),
        ["com.instagram.android", "com.example.quest"]
    );
    root["distractions"]["customCategoryStacks"][0]["enabled"] = json!(true);
    root["distractions"]["blockedAppCategories"][0]["enabled"] = json!(false);
    assert_eq!(
        blocked_packages(&root).unwrap(),
        ["com.example.quest", "com.example.novels"]
    );
}

#[test]
fn blocked_desktop_apps_join_installed_and_known_apps_without_exceptions() {
    let apps = blocked_desktop_apps(
        &root(),
        &[
            installed("Steam", "gaming", &["steam"]),
            installed("Tiny Farm", "gaming", &["env", "tinyfarm"]),
        ],
    )
    .unwrap();
    let find = |name: &str| apps.iter().find(|app| app.name == name);
    assert_eq!(find("Steam"), None);
    assert!(
        apps.iter()
            .all(|app| !app.match_names.contains(&"steam".to_string()))
    );
    assert_eq!(find("Tiny Farm").unwrap().match_names, ["tinyfarm"]);
    assert_eq!(find("Tiny Farm").unwrap().identity(), "category:tiny farm");
    assert!(find("Minecraft").is_some());
}

#[test]
fn a_custom_category_only_closes_process_names_this_computer_vouches_for() {
    let mut members = CategoryMembers::from_root(&root()).unwrap();
    assert_eq!(
        members.desktop_apps("custom-reading")[0].match_names,
        ["Foliate"]
    );
    members.add_installed_apps(&[DistractionsDesktopAppCandidate {
        category: None,
        ..installed("Foliate", "", &["com.github.johnfactotum.foliate"])
    }]);
    assert!(
        !members.desktop_apps("custom-reading")[0]
            .match_names
            .contains(&"important-tool".to_string())
    );
}

#[test]
fn categories_cover_usage_even_while_they_are_not_blocked() {
    let members = CategoryMembers::from_root(&root()).unwrap();
    let ids = ["news", "custom-reading", "gaming", "social-media"];
    let covering = |kind, key| members.covering(&ids, kind, key);
    assert_eq!(covering("mobile-app", "bbc.mobile.news.ww"), [0]);
    assert_eq!(covering("mobile-app", "com.example.novels"), [1]);
    assert_eq!(covering("website", "www.novels.example"), [1]);
    assert_eq!(covering("website", "www.instagram.com"), [3]);
    assert_eq!(covering("mobile-app", "com.example.quest"), [2]);
    assert_eq!(covering("desktop-app", "Foliate"), [1]);
    assert_eq!(covering("desktop-app", "minecraft-launcher"), [2]);
    assert!(covering("mobile-app", "org.lichess.mobilev2").is_empty());
    assert!(covering("desktop-app", "steam").is_empty());
    assert!(covering("mobile-app", "com.example.calculator").is_empty());
}
