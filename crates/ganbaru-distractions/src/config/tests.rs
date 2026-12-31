use ganbaru_sync::RecoveryDescendant;
use ganbaru_sync::codec::{self, OwnedRow};
use ganbaru_sync::manifest::vault::distractions::{
    HOST_RULES_TABLE, LIMIT_ENTRIES, USAGE_LIMITS_TABLE, custom_category_group, host_group,
    limit_group,
};
use ganbaru_sync_contracts::{Field, Value};
use serde_json::json;
use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;
use std::collections::BTreeMap;

use super::recovery::{restore_recovered_category, restore_recovered_limit};
use super::store::{
    CategoryLimitDraft, HostList, LimitDraft, LimitEntryDraft, RuleEdit, RuleRefusal, RuleTarget,
    RulesError, SettingsRules, apply, limit_owner_categories, read,
};
use super::{
    DistractionsConfig, MAX_CATEGORY_NAME_CHARS, MAX_GUARDIAN_USAGE_LIMITS, MAX_HOST_CHARS,
    MAX_LIMIT_ENTRIES, MAX_MOBILE_APP_RULES, MAX_USAGE_LIMITS, normalize_app_name,
    normalize_match_names, normalize_name, normalize_package, parse_host, parse_hosts,
};
use crate::test_support::block_on;

mod app_lists;

const NOW_MS: i64 = 1_700_000_000_000;

async fn migrated_pool() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("open in-memory database");
    ganbaru_db::test_support::apply_migrated_template(&pool)
        .await
        .expect("apply migrations");
    pool
}

fn entry(id: &str, website_host: &str, desktop_app_name: &str) -> LimitEntryDraft {
    LimitEntryDraft {
        id: id.to_string(),
        name: String::new(),
        color: None,
        website_host: website_host.to_string(),
        mobile_app_name: String::new(),
        mobile_app_package: String::new(),
        desktop_app_name: desktop_app_name.to_string(),
        desktop_app_match_names: Vec::new(),
    }
}

fn limit(name: &str, entries: Vec<LimitEntryDraft>) -> RuleEdit {
    RuleEdit::SaveUsageLimit {
        id: None,
        draft: LimitDraft {
            name: name.to_string(),
            minutes_per_day: Some(30),
            minutes_per_week: None,
            entries,
            categories: Vec::new(),
        },
    }
}

fn refusal(result: Result<DistractionsConfig, RulesError>) -> RuleRefusal {
    match result {
        Err(RulesError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn fresh_vault_assembles_the_settings_defaults() {
    block_on(async {
        let pool = migrated_pool().await;
        let config = read(&pool).await.expect("read rules");
        assert_eq!(config, DistractionsConfig::default());
        let categories = [
            "social-media",
            "streaming",
            "news",
            "sports",
            "nsfw",
            "gambling",
            "gaming",
            "shopping",
            "dating",
            "trading",
        ]
        .map(|id| json!({ "id": id, "enabled": id != "news" }));
        let switches = json!({
            "enabled": true,
            "blockDuringFocus": true,
            "blockDuringShortBreaks": true,
            "blockDuringLongBreaks": true,
            "pauseDuringFocusPause": true,
            "blockedApps": [],
        });
        assert_eq!(
            serde_json::to_value(&config).expect("encode rules"),
            json!({
                "mode": "blacklist",
                "enabled": true,
                "blockDuringFocus": true,
                "blockDuringShortBreaks": true,
                "blockDuringLongBreaks": true,
                "pauseDuringFocusPause": true,
                "blockedCategories": categories.clone(),
                "blockedAppCategories": categories,
                "exceptionApps": [],
                "customCategoryStacks": [],
                "blockedHosts": [],
                "exceptionHosts": [],
                "allowedHosts": [],
                "mobile": switches,
                "desktop": switches,
                "limits": { "enabled": true, "items": [] },
            })
        );
    });
}

#[test]
fn edits_round_trip_and_reset_restores_defaults() {
    block_on(async {
        let pool = migrated_pool().await;
        apply(
            &pool,
            &RuleEdit::SetEnabled {
                target: RuleTarget::Category {
                    id: "news".to_string(),
                },
                enabled: true,
            },
            NOW_MS,
        )
        .await
        .expect("enable news");
        let config = apply(
            &pool,
            &RuleEdit::AddHosts {
                list: HostList::Blocked,
                hosts: vec!["*.Example.COM.".to_string(), "example.com".to_string()],
            },
            NOW_MS,
        )
        .await
        .expect("block host");
        assert!(config.blocked_categories.iter().all(|rule| rule.enabled));
        assert_eq!(config.blocked_hosts.len(), 1);
        assert_eq!(config.blocked_hosts[0].host, "example.com");

        let config = apply(
            &pool,
            &RuleEdit::SaveCustomCategory {
                id: None,
                name: "  Games   and fun ".to_string(),
                hosts: vec!["play.example.com".to_string()],
                apps: Vec::new(),
            },
            NOW_MS,
        )
        .await
        .expect("add custom category");
        assert_eq!(config.custom_category_stacks[0].name, "Games and fun");
        let duplicate = apply(
            &pool,
            &RuleEdit::SaveCustomCategory {
                id: None,
                name: "games AND fun".to_string(),
                hosts: vec!["other.example.com".to_string()],
                apps: Vec::new(),
            },
            NOW_MS,
        )
        .await;
        assert_eq!(refusal(duplicate), RuleRefusal::DuplicateName);

        let config = apply(&pool, &RuleEdit::Reset, NOW_MS)
            .await
            .expect("reset rules");
        assert_eq!(config, DistractionsConfig::default());
    });
}

#[test]
fn removing_and_adding_a_host_again_writes_the_same_row() {
    block_on(async {
        let pool = migrated_pool().await;
        let add = RuleEdit::AddHosts {
            list: HostList::Exception,
            hosts: vec!["docs.example.com".to_string()],
        };
        let target = RuleTarget::Host {
            list: HostList::Exception,
            host: "docs.example.com".to_string(),
        };
        let id_of = |pool: SqlitePool| async move {
            sqlx::query_scalar::<_, String>("SELECT id FROM distractions_host_rules")
                .fetch_one(&pool)
                .await
                .expect("read host rule id")
        };
        apply(&pool, &add, NOW_MS).await.expect("add host");
        let first = id_of(pool.clone()).await;
        apply(&pool, &RuleEdit::Remove(target), NOW_MS)
            .await
            .expect("remove host");
        let config = apply(&pool, &add, NOW_MS + 1)
            .await
            .expect("add host again");
        assert_eq!(config.exception_hosts.len(), 1);
        assert_eq!(id_of(pool).await, first);
    });
}

#[test]
fn rule_writers_refuse_what_blockers_cannot_enforce() {
    block_on(async {
        let pool = migrated_pool().await;
        let protected = apply(
            &pool,
            &RuleEdit::AddDesktopApp {
                name: "Ganbaru".to_string(),
                match_names: Vec::new(),
            },
            NOW_MS,
        )
        .await;
        assert_eq!(refusal(protected), RuleRefusal::ProtectedSource);

        let long_host = format!("{}.com", "a.".repeat(MAX_HOST_CHARS / 2));
        let invalid_host = apply(
            &pool,
            &RuleEdit::AddHosts {
                list: HostList::Blocked,
                hosts: vec![long_host],
            },
            NOW_MS,
        )
        .await;
        assert_eq!(refusal(invalid_host), RuleRefusal::InvalidHosts);

        let mut no_budget = limit("", vec![entry("e1", "example.com", "")]);
        if let RuleEdit::SaveUsageLimit { draft, .. } = &mut no_budget {
            draft.minutes_per_day = None;
        }
        assert_eq!(
            refusal(apply(&pool, &no_budget, NOW_MS).await),
            RuleRefusal::InvalidBudget
        );
        let shared_source = limit(
            "Video",
            vec![
                entry("e1", "video.example.com", ""),
                entry("e2", "VIDEO.example.com", ""),
            ],
        );
        assert_eq!(
            refusal(apply(&pool, &shared_source, NOW_MS).await),
            RuleRefusal::DuplicateSource
        );
        let unnamed = limit(
            "",
            vec![
                entry("e1", "a.example.com", ""),
                entry("e2", "b.example.com", ""),
            ],
        );
        assert_eq!(
            refusal(apply(&pool, &unnamed, NOW_MS).await),
            RuleRefusal::InvalidName
        );

        let config = read(&pool).await.expect("read rules");
        assert_eq!(config, DistractionsConfig::default());
    });
}

#[test]
fn usage_limit_entries_stay_within_one_replicated_value() {
    block_on(async {
        let pool = migrated_pool().await;
        let long_name = "N".repeat(80);
        let entries = |count: usize| {
            (0..count)
                .map(|index| LimitEntryDraft {
                    name: long_name.clone(),
                    desktop_app_match_names: (0..16)
                        .map(|name| format!("{index}-{name}-{long_name}"))
                        .collect(),
                    ..entry(&format!("entry-{index}"), "", &format!("App {index}"))
                })
                .collect::<Vec<_>>()
        };
        let oversized = apply(&pool, &limit("Apps", entries(400)), NOW_MS).await;
        assert_eq!(refusal(oversized), RuleRefusal::TooLarge);

        let config = apply(&pool, &limit("Apps", entries(40)), NOW_MS)
            .await
            .expect("save limit");
        let saved = &config.limits.items[0];
        assert_eq!(saved.entries.len(), 40);
        assert_eq!(saved.entries[3].id, "entry-3");
        let id = saved.id.clone();

        let config = apply(
            &pool,
            &RuleEdit::Remove(RuleTarget::UsageLimit { id }),
            NOW_MS,
        )
        .await
        .expect("remove limit");
        assert!(config.limits.items.is_empty());
        let orphans: i64 =
            sqlx::query_scalar("SELECT count(*) FROM distractions_usage_limit_entries")
                .fetch_one(&pool)
                .await
                .expect("count entries");
        assert_eq!(orphans, 0);
    });
}

#[test]
fn assembly_skips_rows_another_device_left_incomplete() {
    block_on(async {
        let pool = migrated_pool().await;
        sqlx::query(
            "INSERT INTO distractions_usage_limits (id, created_at_ms, name, minutes_per_day)
             VALUES ('lonely', 1, 'Lonely', 30);
             INSERT INTO distractions_custom_categories (id, created_at_ms, name)
             VALUES ('empty', 1, 'Empty');
             INSERT INTO distractions_category_rules (id, enabled) VALUES ('retired', 1);",
        )
        .execute(&pool)
        .await
        .expect("insert partial rows");
        let config = read(&pool).await.expect("read rules");
        assert_eq!(config, DistractionsConfig::default());
    });
}

fn sync_value(fields: Vec<Field>) -> Value {
    Value::new(fields).expect("valid sync value")
}

fn sync_text(text: &str) -> Field {
    Field::Text(text.to_string())
}

fn recovered_host(host: &str, created_at_ms: i64) -> RecoveryDescendant {
    RecoveryDescendant {
        table: HOST_RULES_TABLE,
        row_key: format!("old:{host}"),
        values: vec![
            (
                host_group::RULE,
                sync_value(vec![
                    sync_text("category"),
                    sync_text("deleted"),
                    sync_text(host),
                ]),
            ),
            (
                host_group::CREATED,
                sync_value(vec![Field::Integer(created_at_ms)]),
            ),
        ],
    }
}

#[test]
fn recovery_restores_a_category_under_a_free_name_and_a_limit_with_its_entries() {
    block_on(async {
        let pool = migrated_pool().await;
        let edit = RuleEdit::SaveCustomCategory {
            id: None,
            name: "Social".to_string(),
            hosts: vec!["example.org".to_string()],
            apps: Vec::new(),
        };
        apply(&pool, &edit, NOW_MS).await.expect("save category");
        let mut conn = pool.acquire().await.expect("acquire connection");

        let category = vec![
            (
                custom_category_group::NAME,
                sync_value(vec![sync_text("social")]),
            ),
            (
                custom_category_group::ENABLED,
                sync_value(vec![Field::Integer(0)]),
            ),
        ];
        let hosts = vec![
            recovered_host("b.example", 20),
            recovered_host("a.example", 10),
        ];
        let category_id = restore_recovered_category(&mut conn, &category, &hosts, NOW_MS)
            .await
            .expect("restore category");

        let entries = vec![OwnedRow::flat(vec![
            sync_text("entry"),
            Field::Null,
            Field::Integer(3),
            sync_text("video.example"),
            Field::Null,
            Field::Null,
            sync_text("Player"),
            sync_text(r#"["player"]"#),
        ])];
        let limit = vec![
            (limit_group::NAME, sync_value(vec![sync_text("Video")])),
            (
                limit_group::BUDGET,
                sync_value(vec![Field::Integer(45), Field::Null]),
            ),
            (
                limit_group::ENTRIES,
                sync_value(vec![Field::Blob(
                    codec::encode(&LIMIT_ENTRIES, &entries).expect("encode entries"),
                )]),
            ),
        ];
        let limit_id = restore_recovered_limit(&mut conn, &limit, &[], NOW_MS)
            .await
            .expect("restore limit");
        drop(conn);

        let config = read(&pool).await.expect("read rules");
        let restored = config
            .custom_category_stacks
            .iter()
            .find(|stack| stack.id == category_id)
            .expect("restored category");
        assert_eq!(restored.name, "social 2");
        assert!(!restored.enabled);
        let restored_hosts: Vec<&str> = restored
            .hosts
            .iter()
            .map(|rule| rule.host.as_str())
            .collect();
        assert_eq!(restored_hosts, vec!["a.example", "b.example"]);

        let [restored_limit] = config.limits.items.as_slice() else {
            panic!("expected one limit, got {:?}", config.limits.items);
        };
        assert_eq!(restored_limit.id, limit_id);
        assert_eq!(restored_limit.name, "Video");
        assert!(restored_limit.enabled);
        assert_eq!(restored_limit.minutes_per_day, Some(45));
        assert_eq!(restored_limit.minutes_per_week, None);
        let [entry] = restored_limit.entries.as_slice() else {
            panic!("expected one entry, got {:?}", restored_limit.entries);
        };
        assert_eq!(entry.website_host.as_deref(), Some("video.example"));
        assert_eq!(entry.desktop_app_name.as_deref(), Some("Player"));
        assert_eq!(entry.desktop_app_match_names, vec!["Player"]);
        assert_eq!(entry.color, Some(3));
    });
}

async fn insert_desktop_rule(pool: &SqlitePool, identity: &str, name: &str, match_names: &str) {
    sqlx::query(
        "INSERT INTO distractions_app_rules
             (id, platform, identity, display_name, match_names_json, enabled, created_at_ms)
         VALUES (?, 'desktop', ?, ?, ?, 1, ?)",
    )
    .bind(format!("rule-{identity}"))
    .bind(identity)
    .bind(name)
    .bind(match_names)
    .bind(NOW_MS)
    .execute(pool)
    .await
    .expect("insert desktop rule");
}

/// Switches the database in or out of the state apply runs in, past the local value checks.
async fn set_applying(pool: &SqlitePool, applying: bool) {
    sqlx::query("UPDATE sync_apply_state SET applying = ? WHERE singleton = 1")
        .bind(applying)
        .execute(pool)
        .await
        .expect("set applying");
}

async fn insert_replicated_limit(pool: &SqlitePool, id: &str, name: &str, enabled: bool) {
    sqlx::query(
        "INSERT INTO distractions_usage_limits (id, created_at_ms, name, enabled, minutes_per_day)
         VALUES (?, ?, ?, ?, 30)",
    )
    .bind(id)
    .bind(NOW_MS)
    .bind(name)
    .bind(enabled)
    .execute(pool)
    .await
    .expect("insert usage limit");
}

/// Sources of a replicated limit entry row.
#[derive(Clone, Copy, Default)]
struct ReplicatedSources<'a> {
    website_host: Option<&'a str>,
    mobile_app_name: Option<&'a str>,
    mobile_app_package: Option<&'a str>,
    desktop_app_name: Option<&'a str>,
    match_names: Option<&'a str>,
}

async fn insert_replicated_entry(
    pool: &SqlitePool,
    limit_id: &str,
    ordinal: i64,
    id: &str,
    sources: ReplicatedSources<'_>,
) {
    sqlx::query(
        "INSERT INTO distractions_usage_limit_entries
             (limit_id, ordinal, id, website_host, mobile_app_name, mobile_app_package,
              desktop_app_name, desktop_app_match_names_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(limit_id)
    .bind(ordinal)
    .bind(id)
    .bind(sources.website_host)
    .bind(sources.mobile_app_name)
    .bind(sources.mobile_app_package)
    .bind(sources.desktop_app_name)
    .bind(sources.match_names.unwrap_or("[]"))
    .execute(pool)
    .await
    .expect("insert usage limit entry");
}

#[test]
fn read_entries_always_pass_parse_config() {
    block_on(async {
        let pool = migrated_pool().await;
        let valid = ReplicatedSources {
            website_host: Some("video.example.com"),
            ..ReplicatedSources::default()
        };
        let blank_host = ReplicatedSources {
            website_host: Some(" "),
            ..ReplicatedSources::default()
        };
        let blank_match_name = ReplicatedSources {
            desktop_app_name: Some("Steam"),
            match_names: Some(r#"[""]"#),
            ..ReplicatedSources::default()
        };
        let invalid_package = ReplicatedSources {
            mobile_app_name: Some("Video"),
            mobile_app_package: Some("not a package"),
            ..ReplicatedSources::default()
        };
        set_applying(&pool, true).await;
        for (id, enabled) in [("disabled-limit", false), ("enabled-limit", true)] {
            insert_replicated_limit(&pool, id, "Video", enabled).await;
            insert_replicated_entry(&pool, id, 0, "blank-host", blank_host).await;
            insert_replicated_entry(&pool, id, 1, "blank-match", blank_match_name).await;
            insert_replicated_entry(&pool, id, 2, "bad-package", invalid_package).await;
            insert_replicated_entry(&pool, id, 3, "valid", valid).await;
        }
        insert_replicated_limit(&pool, "only-blank", "Video", true).await;
        insert_replicated_entry(&pool, "only-blank", 0, "blank-host", blank_host).await;
        let long_name = format!("{}Video", " ".repeat(600));
        insert_replicated_limit(&pool, "long-name", &long_name, true).await;
        insert_replicated_entry(&pool, "long-name", 0, "valid", valid).await;
        set_applying(&pool, false).await;

        let config = read(&pool).await.expect("read rules");
        let root = config.to_root_value().expect("encode rules");
        let parsed = crate::limits::parse_config(&root);
        assert!(
            parsed.is_ok(),
            "one row failed the whole configuration: {parsed:?}"
        );
        let limits = parsed.unwrap().items;
        let kept: Vec<(&str, bool, Vec<&str>)> = limits
            .iter()
            .map(|limit| {
                let entries = limit.entries.iter().map(|entry| entry.id.as_str());
                (limit.id.as_str(), limit.enabled, entries.collect())
            })
            .collect();
        assert_eq!(
            kept,
            [
                ("disabled-limit", false, vec!["valid"]),
                ("enabled-limit", true, vec!["valid"]),
            ]
        );
    });
}

#[test]
fn hidden_limit_rows_leave_the_limit_cap_free() {
    block_on(async {
        let pool = migrated_pool().await;
        let website = ReplicatedSources {
            website_host: Some("video.example.com"),
            ..ReplicatedSources::default()
        };
        set_applying(&pool, true).await;
        for index in 0..MAX_USAGE_LIMITS {
            insert_replicated_limit(&pool, &format!("hidden-{index}"), "Hidden", true).await;
        }
        insert_replicated_limit(&pool, "misnamed-entries", "Hidden", true).await;
        for ordinal in 0..MAX_LIMIT_ENTRIES {
            let ordinal = i64::try_from(ordinal).expect("ordinal fits");
            let id = format!("-hidden-{ordinal}");
            insert_replicated_entry(&pool, "misnamed-entries", ordinal, &id, website).await;
        }
        set_applying(&pool, false).await;
        let hidden = read(&pool).await.expect("read rules");
        assert!(hidden.limits.items.is_empty());

        let config = apply(
            &pool,
            &limit("Video", vec![entry("video", "video.example.com", "")]),
            NOW_MS,
        )
        .await
        .expect("hidden rows leave room for a new limit");
        let saved: Vec<&str> = config
            .limits
            .items
            .iter()
            .map(|limit| limit.name.as_str())
            .collect();
        assert_eq!(saved, ["Video"]);
    });
}

async fn insert_mobile_rule(pool: &SqlitePool, package: &str, enabled: bool) {
    sqlx::query(
        "INSERT INTO distractions_app_rules
             (id, platform, identity, display_name, enabled, created_at_ms)
         VALUES (?, 'mobile', ?, 'App', ?, ?)",
    )
    .bind(format!("rule-{package}"))
    .bind(package)
    .bind(enabled)
    .bind(NOW_MS)
    .execute(pool)
    .await
    .expect("insert mobile rule");
}

fn add_mobile_app(package: &str) -> RuleEdit {
    RuleEdit::AddMobileApp {
        name: "App".into(),
        package_name: package.into(),
    }
}

#[test]
fn mobile_app_rules_refuse_past_the_guardian_cap() {
    block_on(async {
        let pool = migrated_pool().await;
        set_applying(&pool, true).await;
        for index in 0..MAX_MOBILE_APP_RULES - 1 {
            insert_mobile_rule(&pool, &format!("com.cap.app{index}"), index % 2 == 0).await;
        }
        insert_mobile_rule(&pool, "not a package", true).await;
        set_applying(&pool, false).await;

        apply(&pool, &add_mobile_app("com.cap.last"), NOW_MS)
            .await
            .expect("an invalid synced row leaves its slot free");
        let full = apply(&pool, &add_mobile_app("com.cap.surplus"), NOW_MS).await;
        assert_eq!(refusal(full), RuleRefusal::TooLarge);
        apply(&pool, &add_mobile_app("COM.CAP.APP0"), NOW_MS)
            .await
            .expect("a package already blocked stays a no-op at the cap");
        let config = read(&pool).await.expect("read rules");
        assert!(
            config
                .mobile
                .blocked_apps
                .iter()
                .all(|rule| rule.package_name != "com.cap.surplus")
        );
    });
}

fn mobile_entry(id: &str, package: &str) -> LimitEntryDraft {
    LimitEntryDraft {
        mobile_app_name: "App".to_string(),
        mobile_app_package: package.to_string(),
        ..entry(id, "", "")
    }
}

fn save_limit(id: &str, entries: Vec<LimitEntryDraft>) -> RuleEdit {
    let RuleEdit::SaveUsageLimit { draft, .. } = limit("Apps", entries) else {
        unreachable!("limit builds a save edit");
    };
    RuleEdit::SaveUsageLimit {
        id: Some(id.to_string()),
        draft,
    }
}

async fn insert_package_limit(pool: &SqlitePool, id: &str, packages: usize) {
    insert_replicated_limit(pool, id, "Apps", true).await;
    for index in 0..packages {
        let package = format!("com.{id}.app{index}");
        let sources = ReplicatedSources {
            mobile_app_name: Some("App"),
            mobile_app_package: Some(&package),
            ..ReplicatedSources::default()
        };
        let ordinal = i64::try_from(index).expect("ordinal fits");
        insert_replicated_entry(pool, id, ordinal, &format!("{id}-{index}"), sources).await;
    }
}

#[test]
fn usage_limits_refuse_android_packages_past_the_guardian_limit_cap() {
    block_on(async {
        let pool = migrated_pool().await;
        set_applying(&pool, true).await;
        for index in 0..MAX_GUARDIAN_USAGE_LIMITS {
            insert_package_limit(&pool, &format!("packaged{index}"), 1).await;
        }
        set_applying(&pool, false).await;

        let surplus = limit("Surplus", vec![mobile_entry("surplus", "com.cap.surplus")]);
        assert_eq!(
            refusal(apply(&pool, &surplus, NOW_MS).await),
            RuleRefusal::TooLarge
        );
        let website = limit("Video", vec![entry("video", "video.example.com", "")]);
        let config = apply(&pool, &website, NOW_MS)
            .await
            .expect("a limit without Android packages is not published to Guardian");
        let video = config
            .limits
            .items
            .iter()
            .find(|limit| limit.name == "Video")
            .expect("saved website limit")
            .id
            .clone();
        let widened = save_limit(
            &video,
            vec![
                entry("video", "video.example.com", ""),
                mobile_entry("video-app", "com.cap.video"),
            ],
        );
        assert_eq!(
            refusal(apply(&pool, &widened, NOW_MS).await),
            RuleRefusal::TooLarge
        );
        let edited = save_limit(
            "packaged0",
            vec![
                mobile_entry("packaged0-0", "com.packaged0.app0"),
                mobile_entry("packaged0-1", "com.packaged0.extra"),
            ],
        );
        apply(&pool, &edited, NOW_MS)
            .await
            .expect("a published limit stays editable at the cap");
    });
}

#[test]
fn usage_limits_refuse_android_packages_past_the_guardian_package_cap() {
    block_on(async {
        let pool = migrated_pool().await;
        let packages = |count: usize| -> Vec<LimitEntryDraft> {
            (0..count)
                .map(|index| mobile_entry(&format!("entry{index}"), &format!("com.cap.app{index}")))
                .collect()
        };
        let oversized = limit("Apps", packages(MAX_MOBILE_APP_RULES + 1));
        assert_eq!(
            refusal(apply(&pool, &oversized, NOW_MS).await),
            RuleRefusal::TooLarge
        );
        apply(
            &pool,
            &limit("Apps", packages(MAX_MOBILE_APP_RULES)),
            NOW_MS,
        )
        .await
        .expect("a limit at the package cap saves");

        set_applying(&pool, true).await;
        insert_package_limit(&pool, "synced", MAX_MOBILE_APP_RULES + 1).await;
        set_applying(&pool, false).await;
        let stored = |count: usize| -> Vec<LimitEntryDraft> {
            (0..count)
                .map(|index| {
                    mobile_entry(
                        &format!("synced-{index}"),
                        &format!("com.synced.app{index}"),
                    )
                })
                .collect()
        };
        apply(
            &pool,
            &save_limit("synced", stored(MAX_MOBILE_APP_RULES + 1)),
            NOW_MS,
        )
        .await
        .expect("a synced limit over the package cap stays editable");
        let mut grown = stored(MAX_MOBILE_APP_RULES + 1);
        grown.push(mobile_entry("synced-new", "com.synced.new"));
        assert_eq!(
            refusal(apply(&pool, &save_limit("synced", grown), NOW_MS).await),
            RuleRefusal::TooLarge
        );
        apply(
            &pool,
            &save_limit("synced", stored(MAX_MOBILE_APP_RULES)),
            NOW_MS,
        )
        .await
        .expect("removing packages from a synced limit over the cap saves");
        let removed = RuleEdit::Remove(RuleTarget::UsageLimit {
            id: "synced".to_string(),
        });
        apply(&pool, &removed, NOW_MS)
            .await
            .expect("a synced limit over the package cap stays removable");
    });
}

async fn desktop_rule_enabled(pool: &SqlitePool, identity: &str) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT enabled FROM distractions_app_rules
         WHERE platform = 'desktop' AND identity = ?",
    )
    .bind(identity)
    .fetch_optional(pool)
    .await
    .expect("read desktop rule")
}

/// The identity the assembled configuration reports for a rule, as Settings sends it back.
async fn desktop_target(pool: &SqlitePool, name: &str) -> RuleTarget {
    let config = read(pool).await.expect("read rules");
    let rule = config
        .desktop
        .blocked_apps
        .iter()
        .find(|rule| rule.name == name)
        .expect("assembled desktop rule");
    RuleTarget::DesktopApp {
        identity: rule.identity.clone(),
    }
}

#[test]
fn desktop_rule_with_divergent_identity_can_be_removed_and_toggled() {
    block_on(async {
        let pool = migrated_pool().await;
        insert_desktop_rule(&pool, "a", "b", "[]").await;
        let target = desktop_target(&pool, "b").await;

        apply(
            &pool,
            &RuleEdit::SetEnabled {
                target: target.clone(),
                enabled: false,
            },
            NOW_MS,
        )
        .await
        .expect("toggle rule");
        assert_eq!(desktop_rule_enabled(&pool, "a").await, Some(0));

        apply(&pool, &RuleEdit::Remove(target), NOW_MS)
            .await
            .expect("remove rule");
        assert_eq!(desktop_rule_enabled(&pool, "a").await, None);
    });
}

#[test]
fn added_desktop_rule_reports_the_derived_identity() {
    block_on(async {
        let pool = migrated_pool().await;
        let config = apply(
            &pool,
            &RuleEdit::AddDesktopApp {
                name: "Steam".to_string(),
                match_names: Vec::new(),
            },
            NOW_MS,
        )
        .await
        .expect("add rule");
        assert_eq!(config.desktop.blocked_apps[0].identity, "steam");
        assert_eq!(config.desktop.blocked_apps[0].name, "Steam");
    });
}

#[test]
fn protected_names_refuse_an_enable_but_never_a_disable() {
    block_on(async {
        let pool = migrated_pool().await;
        insert_desktop_rule(&pool, "bash", "Steam", "[]").await;
        insert_desktop_rule(&pool, "steam-a", "tmux", "[]").await;
        insert_desktop_rule(&pool, "steam-b", "Steam B", r#"["bash", "steam"]"#).await;

        for identity in ["bash", "steam-a", "steam-b"] {
            let toggle = |enabled| RuleEdit::SetEnabled {
                target: RuleTarget::DesktopApp {
                    identity: identity.to_string(),
                },
                enabled,
            };
            apply(&pool, &toggle(false), NOW_MS)
                .await
                .expect("disable rule");
            assert_eq!(desktop_rule_enabled(&pool, identity).await, Some(0));

            apply(&pool, &toggle(true), NOW_MS)
                .await
                .expect("refused enable changes nothing");
            assert_eq!(desktop_rule_enabled(&pool, identity).await, Some(0));
        }
    });
}

#[test]
fn desktop_rules_sharing_a_display_name_stay_separately_addressable() {
    block_on(async {
        let pool = migrated_pool().await;
        insert_desktop_rule(&pool, "first", "Steam", "[]").await;
        insert_desktop_rule(&pool, "second", "Steam", "[]").await;

        apply(
            &pool,
            &RuleEdit::Remove(RuleTarget::DesktopApp {
                identity: "first".to_string(),
            }),
            NOW_MS,
        )
        .await
        .expect("remove one rule");
        assert_eq!(desktop_rule_enabled(&pool, "first").await, None);
        assert_eq!(desktop_rule_enabled(&pool, "second").await, Some(1));
    });
}

#[test]
fn typed_hosts_and_copied_addresses_give_the_host_a_rule_stores() {
    for (typed, host) in [
        ("https://WWW.Reddit.com/r/all?x=1", "www.reddit.com"),
        ("reddit.com/r/all", "reddit.com"),
        ("*.youtube.com", "youtube.com"),
        ("https://*.youtube.com/watch", "youtube.com"),
        ("HTTP://Example.com:8080/path", "example.com"),
        ("example.com:3000", "example.com"),
        ("example.com.", "example.com"),
        ("example.com?q=1", "example.com"),
        ("example.com#part", "example.com"),
        ("  example.com  ", "example.com"),
        ("localhost", "localhost"),
        ("http://localhost:5173/", "localhost"),
        ("192.168.1.10", "192.168.1.10"),
        ("256.1.1.1", "256.1.1.1"),
        ("m\u{fc}nchen.de", "xn--mnchen-3ya.de"),
        ("https://m\u{fc}nchen.de/stadt", "xn--mnchen-3ya.de"),
    ] {
        assert_eq!(parse_host(typed).as_deref(), Some(host), "{typed}");
    }
    for typed in [
        "",
        "   ",
        "*",
        "*.",
        "https://",
        "https://user@example.com",
        "someone@example.com",
        "reddit",
        "foo bar.com",
        "-bad.example.com",
        "under_score.example.com",
        "[::1]",
    ] {
        assert_eq!(parse_host(typed), None, "{typed}");
    }
}

#[test]
fn typed_host_lists_keep_distinct_hosts_in_first_seen_order_and_skip_the_rest() {
    let texts = [
        "reddit.com, https://reddit.com/r/all\nnews.ycombinator.com".to_string(),
        "*;nope; example.com\tREDDIT.com".to_string(),
    ];
    assert_eq!(
        parse_hosts(&texts),
        ["reddit.com", "news.ycombinator.com", "example.com"]
    );
    assert!(parse_hosts(&[" ,; ".to_string()]).is_empty());
}

#[test]
fn typed_names_and_packages_are_trimmed_and_checked() {
    assert_eq!(
        normalize_app_name("  Visual   Studio Code  ").as_deref(),
        Some("Visual Studio Code")
    );
    assert_eq!(normalize_app_name("   "), None);
    assert_eq!(
        normalize_name("  Research   traps  ", MAX_CATEGORY_NAME_CHARS).as_deref(),
        Some("Research traps")
    );
    assert_eq!(
        normalize_name(
            &"a".repeat(MAX_CATEGORY_NAME_CHARS + 5),
            MAX_CATEGORY_NAME_CHARS
        )
        .map(|name| name.len()),
        Some(MAX_CATEGORY_NAME_CHARS)
    );
    assert_eq!(
        normalize_package("  com.example.video_app  ").as_deref(),
        Some("com.example.video_app")
    );
    for refused in ["YouTube", "1com.example.video", "com.example-video"] {
        assert_eq!(normalize_package(refused), None, "{refused}");
    }
    assert_eq!(normalize_match_names("FreeTube", &[]), ["FreeTube"]);
    assert_eq!(
        normalize_match_names(
            "Steam",
            &[
                " steam ".to_string(),
                "tmux".to_string(),
                "steamwebhelper".to_string()
            ]
        ),
        ["Steam", "steamwebhelper"]
    );
}

#[test]
fn adding_typed_hosts_stores_the_valid_ones_and_keeps_the_lists_apart() {
    block_on(async {
        let pool = migrated_pool().await;
        let add = |list, text: &str| RuleEdit::AddHosts {
            list,
            hosts: vec![text.to_string()],
        };
        apply(
            &pool,
            &add(HostList::Exception, "music.youtube.com"),
            NOW_MS,
        )
        .await
        .expect("add an exception");
        let config = apply(
            &pool,
            &add(HostList::Allowed, "https://github.com/explore, *"),
            NOW_MS,
        )
        .await
        .expect("add an allowed host");
        assert!(config.blocked_hosts.is_empty());
        assert_eq!(config.exception_hosts[0].host, "music.youtube.com");
        assert_eq!(config.allowed_hosts.len(), 1);
        assert_eq!(config.allowed_hosts[0].host, "github.com");
        assert_eq!(
            refusal(apply(&pool, &add(HostList::Blocked, "*, reddit"), NOW_MS).await),
            RuleRefusal::InvalidHosts
        );
    });
}

#[test]
fn custom_categories_store_the_typed_name_and_hosts_normalized() {
    block_on(async {
        let pool = migrated_pool().await;
        let save = |id: Option<&str>, name: &str, hosts: &[&str]| RuleEdit::SaveCustomCategory {
            id: id.map(str::to_string),
            name: name.to_string(),
            hosts: hosts.iter().map(|host| (*host).to_string()).collect(),
            apps: Vec::new(),
        };
        let hosts = [
            "news.ycombinator.com",
            "https://reddit.com/r/programming",
            "*",
        ];
        let config = apply(&pool, &save(None, "  \u{c1}rea   lenta  ", &hosts), NOW_MS)
            .await
            .expect("save a category");
        let category = &config.custom_category_stacks[0];
        assert_eq!(category.name, "\u{c1}rea lenta");
        let mut saved: Vec<&str> = category
            .hosts
            .iter()
            .map(|rule| rule.host.as_str())
            .collect();
        saved.sort_unstable();
        assert_eq!(saved, ["news.ycombinator.com", "reddit.com"]);

        for (edit, expected) in [
            (
                save(None, "\u{e1}rea lenta", &["example.com"]),
                RuleRefusal::DuplicateName,
            ),
            (save(None, "  ", &["*"]), RuleRefusal::InvalidName),
            (save(None, "Other", &["*"]), RuleRefusal::InvalidHosts),
            (
                save(Some("gone"), "Other", &["example.com"]),
                RuleRefusal::Missing,
            ),
        ] {
            assert_eq!(refusal(apply(&pool, &edit, NOW_MS).await), expected);
        }
        apply(
            &pool,
            &save(Some(&category.id), "\u{e1}rea lenta", &hosts),
            NOW_MS,
        )
        .await
        .expect("a category can change the letter case of its own name");
    });
}

#[test]
fn usage_limits_store_typed_sources_normalized() {
    block_on(async {
        let pool = migrated_pool().await;
        let mut main = entry("youtube-main", "https://youtube.com/watch?v=1", "FreeTube");
        main.name = "  YouTube main  ".to_string();
        main.mobile_app_name = "YouTube".to_string();
        main.mobile_app_package = "com.google.android.youtube".to_string();
        let config = apply(&pool, &limit("  YouTube  ", vec![main]), NOW_MS)
            .await
            .expect("save a limit");
        let saved = &config.limits.items[0];
        assert_eq!(saved.name, "YouTube");
        assert_eq!(saved.minutes_per_day, Some(30));
        let source = &saved.entries[0];
        assert_eq!(source.name.as_deref(), Some("YouTube main"));
        assert_eq!(source.website_host.as_deref(), Some("youtube.com"));
        assert_eq!(
            source.mobile_app_package.as_deref(),
            Some("com.google.android.youtube")
        );
        assert_eq!(source.desktop_app_match_names, ["FreeTube"]);

        let two = |name: &str, second: &str| {
            limit(
                name,
                vec![entry("e1", "youtube.com", ""), entry("e2", second, "")],
            )
        };
        let mut zero_minutes = limit("Bad", vec![entry("e1", "youtube.com", "")]);
        if let RuleEdit::SaveUsageLimit { draft, .. } = &mut zero_minutes {
            draft.minutes_per_day = Some(0);
        }
        for (edit, expected) in [
            (zero_minutes, RuleRefusal::InvalidMinutes),
            (two("   ", "reddit.com"), RuleRefusal::InvalidName),
            (
                two("Same", "https://youtube.com/watch?v=1"),
                RuleRefusal::DuplicateSource,
            ),
            (
                limit("Protected", vec![entry("e1", "", "Terminal")]),
                RuleRefusal::ProtectedSource,
            ),
        ] {
            assert_eq!(refusal(apply(&pool, &edit, NOW_MS).await), expected);
        }
    });
}

#[test]
fn assembly_skips_replicated_mobile_rules_that_blockers_cannot_enforce() {
    block_on(async {
        let pool = migrated_pool().await;
        set_applying(&pool, true).await;
        insert_mobile_rule(&pool, "COM.google.android.youtube", true).await;
        insert_mobile_rule(&pool, "YouTube", true).await;
        insert_mobile_rule(&pool, "com.google.android.youtube", false).await;
        set_applying(&pool, false).await;
        let config = read(&pool).await.expect("read rules");
        assert_eq!(config.mobile.blocked_apps.len(), 1);
        assert_eq!(
            config.mobile.blocked_apps[0].package_name,
            "COM.google.android.youtube"
        );
    });
}

fn category_limits(categories: &[&str], minutes_per_day: i64) -> RuleEdit {
    category_limits_with_week(categories, minutes_per_day, Some(420))
}

fn category_limits_with_week(
    categories: &[&str],
    minutes_per_day: i64,
    minutes_per_week: Option<i64>,
) -> RuleEdit {
    RuleEdit::AddCategoryLimits {
        limits: categories
            .iter()
            .map(|category| CategoryLimitDraft {
                category: (*category).to_string(),
                name: format!("Limit of {category}"),
            })
            .collect(),
        minutes_per_day,
        minutes_per_week,
    }
}

#[test]
fn category_limits_are_added_once_and_keep_what_the_person_changed() {
    block_on(async {
        let pool = migrated_pool().await;
        let edit = category_limits(&["gaming", "news", "gaming", "no-such-category"], 60);
        let config = apply(&pool, &edit, NOW_MS).await.expect("add the limits");
        let limits = &config.limits.items;
        assert_eq!(limits.len(), 2);
        for (limit, category) in limits.iter().zip(["gaming", "news"]) {
            assert!(limit.enabled);
            assert_eq!(limit.name, format!("Limit of {category}"));
            assert_eq!(limit.minutes_per_day, Some(60));
            assert_eq!(limit.minutes_per_week, Some(420));
            assert!(limit.entries.is_empty());
            assert_eq!(limit.categories, [category]);
        }

        let gaming = limits[0].id.clone();
        apply(
            &pool,
            &RuleEdit::SetEnabled {
                target: RuleTarget::UsageLimit { id: gaming.clone() },
                enabled: false,
            },
            NOW_MS,
        )
        .await
        .expect("switch a limit off");
        let news = RuleEdit::SaveUsageLimit {
            id: Some(limits[1].id.clone()),
            draft: LimitDraft {
                name: "News".to_string(),
                minutes_per_day: Some(15),
                minutes_per_week: None,
                entries: Vec::new(),
                categories: vec!["news".to_string()],
            },
        };
        apply(&pool, &news, NOW_MS).await.expect("edit a limit");

        let again = apply(&pool, &edit, NOW_MS)
            .await
            .expect("add the limits again");
        assert_eq!(again.limits.items.len(), 2);
        assert!(!again.limits.items[0].enabled);
        assert_eq!(again.limits.items[1].minutes_per_day, Some(15));

        // A limit whose removal sync published does not come back.
        sqlx::query("DELETE FROM distractions_usage_limits WHERE id = ?")
            .bind(&gaming)
            .execute(&pool)
            .await
            .expect("remove a limit");
        sqlx::raw_sql(
            "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms) VALUES (zeroblob(16), 'vault', 0)",
        )
        .execute(&pool)
        .await
        .expect("insert a space");
        sqlx::query(
            "INSERT INTO sync_rows (table_id, row_key, space_id, state)
             VALUES (?1, ?2, zeroblob(16), 'tombstoned')",
        )
        .bind(i64::from(USAGE_LIMITS_TABLE.0))
        .bind(&gaming)
        .execute(&pool)
        .await
        .expect("publish the removal");
        let removed = apply(&pool, &edit, NOW_MS)
            .await
            .expect("add the limits a third time");
        assert_eq!(removed.limits.items.len(), 1);
        assert_eq!(removed.limits.items[0].categories, ["news"]);
    });
}

#[test]
fn category_limits_skip_a_category_that_another_limit_counts_alone() {
    block_on(async {
        let pool = migrated_pool().await;
        let own = RuleEdit::SaveUsageLimit {
            id: None,
            draft: LimitDraft {
                name: "Games".to_string(),
                minutes_per_day: Some(20),
                minutes_per_week: None,
                entries: Vec::new(),
                categories: vec!["gaming".to_string()],
            },
        };
        apply(&pool, &own, NOW_MS).await.expect("save an own limit");
        let config = apply(&pool, &category_limits(&["gaming"], 60), NOW_MS)
            .await
            .expect("add the limits");
        assert_eq!(config.limits.items.len(), 1);
        assert_eq!(config.limits.items[0].minutes_per_day, Some(20));

        for edit in [
            category_limits(&["news"], 0),
            category_limits_with_week(&["news"], 60, Some(10_081)),
        ] {
            assert_eq!(
                refusal(apply(&pool, &edit, NOW_MS).await),
                RuleRefusal::InvalidMinutes
            );
        }
        let daily_only = category_limits_with_week(&["news"], 60, None);
        let config = apply(&pool, &daily_only, NOW_MS)
            .await
            .expect("add a limit without a weekly time");
        assert_eq!(config.limits.items[1].minutes_per_week, None);
    });
}

/// What Settings reads as `ownerCategory` of each limit, in stored order.
fn owner_categories(config: &DistractionsConfig) -> Vec<serde_json::Value> {
    let rules = serde_json::to_value(SettingsRules::new(config).expect("project the rules"))
        .expect("encode the rules");
    rules["limits"]["items"]
        .as_array()
        .expect("limits")
        .iter()
        .map(|limit| {
            limit
                .get("ownerCategory")
                .expect("the field is always present")
                .clone()
        })
        .collect()
}

#[test]
fn settings_see_which_category_a_limit_belongs_to() {
    block_on(async {
        let pool = migrated_pool().await;
        let add = category_limits(&["gaming"], 60);
        apply(&pool, &add, NOW_MS).await.expect("add the limit");
        // A limit made by hand can count one category alone and still belong to none.
        let by_hand = RuleEdit::SaveUsageLimit {
            id: None,
            draft: LimitDraft {
                name: "News".to_string(),
                minutes_per_day: Some(20),
                minutes_per_week: None,
                entries: Vec::new(),
                categories: vec!["news".to_string()],
            },
        };
        let config = apply(&pool, &by_hand, NOW_MS + 1)
            .await
            .expect("save a limit");
        assert_eq!(owner_categories(&config), [json!("gaming"), json!(null)]);

        // Everything else is the configuration, and the blockers read it without the field.
        let mut rules = serde_json::to_value(SettingsRules::new(&config).unwrap()).unwrap();
        for limit in rules["limits"]["items"].as_array_mut().unwrap() {
            limit.as_object_mut().unwrap().remove("ownerCategory");
        }
        assert_eq!(rules, config.to_root_value().unwrap()["distractions"]);

        // The browser host gets the same answer beside the rules, by limit id.
        let owners = limit_owner_categories(&rules).expect("name the owners");
        let gaming = config.limits.items[0].id.clone();
        assert_eq!(owners, BTreeMap::from([(gaming, "gaming".to_string())]));
    });
}

#[test]
fn the_limit_of_a_category_cannot_be_removed() {
    block_on(async {
        let pool = migrated_pool().await;
        apply(
            &pool,
            &limit("Video", vec![entry("site", "example.com", "")]),
            NOW_MS,
        )
        .await
        .expect("save a limit");
        let config = apply(&pool, &category_limits(&["gaming"], 60), NOW_MS + 1)
            .await
            .expect("add the limit");
        assert_eq!(owner_categories(&config), [json!(null), json!("gaming")]);
        let remove = |position: usize| {
            RuleEdit::Remove(RuleTarget::UsageLimit {
                id: config.limits.items[position].id.clone(),
            })
        };
        assert_eq!(
            refusal(apply(&pool, &remove(1), NOW_MS).await),
            RuleRefusal::InvalidTarget
        );
        let left = apply(&pool, &remove(0), NOW_MS)
            .await
            .expect("remove the limit made by hand");
        assert_eq!(left.limits.items, config.limits.items[1..]);
    });
}

#[test]
fn a_save_keeps_the_name_and_own_category_of_the_limit_of_a_category() {
    block_on(async {
        let pool = migrated_pool().await;
        let config = apply(&pool, &category_limits(&["gaming"], 60), NOW_MS)
            .await
            .expect("add the limit");
        let id = config.limits.items[0].id.clone();
        let save = |name: &str, entries, categories: &[&str]| RuleEdit::SaveUsageLimit {
            id: Some(id.clone()),
            draft: LimitDraft {
                name: name.to_string(),
                minutes_per_day: None,
                minutes_per_week: Some(90),
                entries,
                categories: categories.iter().map(ToString::to_string).collect(),
            },
        };
        let edit = save("Renamed", vec![entry("site", "example.com", "")], &["news"]);
        let config = apply(&pool, &edit, NOW_MS + 1)
            .await
            .expect("save the limit");
        let saved = &config.limits.items[0];
        assert_eq!(saved.name, "Limit of gaming");
        assert_eq!(saved.minutes_per_day, None);
        assert_eq!(saved.minutes_per_week, Some(90));
        assert_eq!(
            saved.entries[0].website_host.as_deref(),
            Some("example.com")
        );
        assert_eq!(saved.categories, ["gaming", "news"]);
        assert_eq!(owner_categories(&config), [json!("gaming")]);

        let config = apply(&pool, &save("", Vec::new(), &[]), NOW_MS + 2)
            .await
            .expect("save the limit without a name or a source");
        let saved = &config.limits.items[0];
        assert_eq!(saved.name, "Limit of gaming");
        assert!(saved.entries.is_empty());
        assert_eq!(saved.categories, ["gaming"]);
    });
}

#[test]
fn a_limit_whose_category_is_gone_is_an_ordinary_one() {
    block_on(async {
        let pool = migrated_pool().await;
        let category = RuleEdit::SaveCustomCategory {
            id: None,
            name: "Reading".to_string(),
            hosts: vec!["example.com".to_string()],
            apps: Vec::new(),
        };
        let config = apply(&pool, &category, NOW_MS)
            .await
            .expect("save a category");
        let category = config.custom_category_stacks[0].id.clone();
        let config = apply(&pool, &category_limits(&[&category], 60), NOW_MS)
            .await
            .expect("add the limit");
        assert_eq!(owner_categories(&config), [json!(category)]);
        let id = config.limits.items[0].id.clone();
        let save = |name: &str, categories: Vec<String>| RuleEdit::SaveUsageLimit {
            id: Some(id.clone()),
            draft: LimitDraft {
                name: name.to_string(),
                minutes_per_day: Some(30),
                minutes_per_week: None,
                entries: Vec::new(),
                categories,
            },
        };
        apply(&pool, &save("", vec!["news".to_string()]), NOW_MS)
            .await
            .expect("count another category too");

        let gone = RuleEdit::Remove(RuleTarget::CustomCategory { id: category });
        let config = apply(&pool, &gone, NOW_MS)
            .await
            .expect("remove the category");
        assert_eq!(config.limits.items[0].categories, ["news"]);
        assert_eq!(owner_categories(&config), [json!(null)]);
        let config = apply(&pool, &save("Articles", vec!["news".to_string()]), NOW_MS)
            .await
            .expect("rename the limit");
        assert_eq!(config.limits.items[0].name, "Articles");
        let remove = RuleEdit::Remove(RuleTarget::UsageLimit { id: id.clone() });
        let config = apply(&pool, &remove, NOW_MS)
            .await
            .expect("remove the limit");
        assert!(config.limits.items.is_empty());
    });
}
