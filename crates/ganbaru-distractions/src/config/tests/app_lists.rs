//! App categories, custom category apps, app exceptions, and the categories of usage limits.

use ganbaru_sync::RecoveryDescendant;
use ganbaru_sync::manifest::vault::distractions::{
    APP_LIST_RULES_TABLE, LIMIT_CATEGORIES_TABLE, app_list_group, limit_category_group,
};

use super::*;
use crate::config::{AppPlatform, ListedApp};

fn phone_app(name: &str, package: &str) -> ListedApp {
    ListedApp {
        platform: AppPlatform::Mobile,
        identity: package.to_string(),
        name: name.to_string(),
        match_names: Vec::new(),
    }
}

fn desktop_app(name: &str) -> ListedApp {
    ListedApp {
        platform: AppPlatform::Desktop,
        identity: String::new(),
        name: name.to_string(),
        match_names: Vec::new(),
    }
}

fn category(id: Option<&str>, hosts: &[&str], apps: Vec<ListedApp>) -> RuleEdit {
    RuleEdit::SaveCustomCategory {
        id: id.map(str::to_string),
        name: "Reading".to_string(),
        hosts: hosts.iter().map(|host| (*host).to_string()).collect(),
        apps,
    }
}

fn category_limit(name: &str, categories: &[&str], entries: Vec<LimitEntryDraft>) -> RuleEdit {
    RuleEdit::SaveUsageLimit {
        id: None,
        draft: LimitDraft {
            name: name.to_string(),
            minutes_per_day: Some(60),
            minutes_per_week: None,
            entries,
            categories: categories.iter().map(|id| (*id).to_string()).collect(),
        },
    }
}

fn identities(apps: &[ListedApp]) -> Vec<&str> {
    apps.iter().map(|app| app.identity.as_str()).collect()
}

#[test]
fn app_categories_toggle_apart_from_website_categories() {
    block_on(async {
        let pool = migrated_pool().await;
        let toggle = |id: &str| RuleEdit::SetEnabled {
            target: RuleTarget::AppCategory { id: id.to_string() },
            enabled: false,
        };
        let config = apply(&pool, &toggle("gaming"), NOW_MS)
            .await
            .expect("turn off gaming apps");
        let enabled = |rules: &[super::super::CategoryRule]| {
            rules
                .iter()
                .find(|rule| rule.id == "gaming")
                .map(|rule| rule.enabled)
        };
        assert_eq!(enabled(&config.blocked_app_categories), Some(false));
        assert_eq!(enabled(&config.blocked_categories), Some(true));
        assert_eq!(
            refusal(apply(&pool, &toggle("unknown"), NOW_MS).await),
            RuleRefusal::InvalidCategory
        );
        let config = apply(&pool, &RuleEdit::Reset, NOW_MS).await.expect("reset");
        assert_eq!(config, DistractionsConfig::default());
    });
}

#[test]
fn a_custom_category_holds_apps_without_sites_and_replaces_them_on_save() {
    block_on(async {
        let pool = migrated_pool().await;
        let apps = vec![
            phone_app("Reader", "com.example.Reader"),
            phone_app("Reader again", "com.example.reader"),
            desktop_app("Foliate"),
        ];
        let config = apply(&pool, &category(None, &[], apps), NOW_MS)
            .await
            .expect("save a category of apps");
        let saved = &config.custom_category_stacks[0];
        assert!(saved.hosts.is_empty());
        assert_eq!(identities(&saved.apps), ["com.example.Reader", "foliate"]);

        let id = saved.id.clone();
        let edit = category(Some(&id), &["example.com"], vec![desktop_app("Calibre")]);
        let config = apply(&pool, &edit, NOW_MS).await.expect("replace apps");
        let saved = &config.custom_category_stacks[0];
        assert_eq!(identities(&saved.apps), ["calibre"]);
        assert_eq!(saved.hosts.len(), 1);

        assert_eq!(
            refusal(apply(&pool, &category(Some(&id), &[], Vec::new()), NOW_MS).await),
            RuleRefusal::InvalidHosts
        );
        let protected = category(Some(&id), &[], vec![desktop_app("Ganbaru")]);
        assert_eq!(
            refusal(apply(&pool, &protected, NOW_MS).await),
            RuleRefusal::ProtectedSource
        );
    });
}

#[test]
fn app_exceptions_are_added_once_and_removed_by_identity() {
    block_on(async {
        let pool = migrated_pool().await;
        let add = RuleEdit::AddExceptionApps {
            apps: vec![
                phone_app("Chat", "com.example.chat"),
                desktop_app("Discord"),
            ],
        };
        apply(&pool, &add, NOW_MS).await.expect("add exceptions");
        let config = apply(&pool, &add, NOW_MS).await.expect("add them again");
        assert_eq!(
            identities(&config.exception_apps),
            ["com.example.chat", "discord"]
        );
        let remove = RuleEdit::Remove(RuleTarget::ExceptionApp {
            platform: AppPlatform::Mobile,
            identity: "com.example.chat".to_string(),
        });
        let config = apply(&pool, &remove, NOW_MS).await.expect("remove one");
        assert_eq!(identities(&config.exception_apps), ["discord"]);
    });
}

#[test]
fn a_limit_counts_categories_with_or_without_sources() {
    block_on(async {
        let pool = migrated_pool().await;
        let edit = category_limit("Fun", &["social-media", "gaming", "gaming"], Vec::new());
        let config = apply(&pool, &edit, NOW_MS).await.expect("save the limit");
        let saved = &config.limits.items[0];
        assert_eq!(saved.categories, ["social-media", "gaming"]);
        assert!(saved.entries.is_empty());

        let RuleEdit::SaveUsageLimit { draft, .. } =
            category_limit("Fun", &["gaming"], vec![entry("site", "example.com", "")])
        else {
            unreachable!("the helper builds a limit edit");
        };
        let edit = RuleEdit::SaveUsageLimit {
            id: Some(saved.id.clone()),
            draft,
        };
        let config = apply(&pool, &edit, NOW_MS).await.expect("edit the limit");
        assert_eq!(config.limits.items[0].categories, ["gaming"]);
        assert_eq!(config.limits.items[0].entries.len(), 1);

        for (edit, expected) in [
            (
                category_limit("Fun", &[], Vec::new()),
                RuleRefusal::InvalidSources,
            ),
            (
                category_limit("Fun", &["gone"], Vec::new()),
                RuleRefusal::InvalidCategory,
            ),
            (
                category_limit(" ", &["gaming"], Vec::new()),
                RuleRefusal::InvalidName,
            ),
        ] {
            assert_eq!(refusal(apply(&pool, &edit, NOW_MS).await), expected);
        }
    });
}

#[test]
fn removing_a_custom_category_removes_only_the_limits_that_counted_nothing_else() {
    block_on(async {
        let pool = migrated_pool().await;
        let save = category(None, &["example.com"], Vec::new());
        let config = apply(&pool, &save, NOW_MS).await.expect("save a category");
        let id = config.custom_category_stacks[0].id.clone();
        for edit in [
            category_limit("Only", &[&id], Vec::new()),
            category_limit("With gaming", &[&id, "gaming"], Vec::new()),
            category_limit(
                "With a site",
                &[&id],
                vec![entry("site", "example.org", "")],
            ),
        ] {
            apply(&pool, &edit, NOW_MS).await.expect("save a limit");
        }
        let remove = RuleEdit::Remove(RuleTarget::CustomCategory { id });
        let config = apply(&pool, &remove, NOW_MS).await.expect("remove it");
        let mut names: Vec<&str> = config
            .limits
            .items
            .iter()
            .map(|limit| limit.name.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, ["With a site", "With gaming"]);
    });
}

#[test]
fn recovery_brings_back_the_apps_of_a_category_and_the_categories_of_a_limit() {
    block_on(async {
        let pool = migrated_pool().await;
        let mut conn = pool.acquire().await.expect("acquire connection");
        let app = RecoveryDescendant {
            table: APP_LIST_RULES_TABLE,
            row_key: "old".to_string(),
            values: vec![
                (
                    app_list_group::RULE,
                    sync_value(
                        ["category", "deleted", "mobile", "com.example.reader"]
                            .map(sync_text)
                            .to_vec(),
                    ),
                ),
                (
                    app_list_group::LABEL,
                    sync_value(["Reader", "[]"].map(sync_text).to_vec()),
                ),
            ],
        };
        let name = vec![(
            custom_category_group::NAME,
            sync_value(vec![sync_text("Reading")]),
        )];
        restore_recovered_category(&mut conn, &name, &[app], NOW_MS)
            .await
            .expect("restore category");

        let counted = |category: &str| RecoveryDescendant {
            table: LIMIT_CATEGORIES_TABLE,
            row_key: category.to_string(),
            values: vec![(
                limit_category_group::RULE,
                sync_value(vec![sync_text("old limit"), sync_text(category)]),
            )],
        };
        let limit = vec![
            (limit_group::NAME, sync_value(vec![sync_text("Fun")])),
            (
                limit_group::BUDGET,
                sync_value(vec![Field::Integer(60), Field::Null]),
            ),
            (
                limit_group::ENTRIES,
                sync_value(vec![Field::Blob(
                    codec::encode(&LIMIT_ENTRIES, &[]).expect("encode entries"),
                )]),
            ),
        ];
        let rows = [counted("gaming"), counted("a removed category")];
        restore_recovered_limit(&mut conn, &limit, &rows, NOW_MS)
            .await
            .expect("restore limit");
        drop(conn);

        let config = read(&pool).await.expect("read rules");
        assert_eq!(
            identities(&config.custom_category_stacks[0].apps),
            ["com.example.reader"]
        );
        assert_eq!(config.limits.items[0].categories, ["gaming"]);
    });
}
