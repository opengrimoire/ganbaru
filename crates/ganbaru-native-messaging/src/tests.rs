use super::{
    config::{DistractionsConfig, DistractionsMode, UsageLimitsConfig},
    events::{block_event_context, spool_block_event},
    page_state::{AppState, BlockCause, PageState, SessionState, page_state_at},
    rules::{HostDecision, decide_url, host_from_url, host_matches_rule},
    snapshot::{
        InactiveReason, LimitStateItem, RuntimeStatus, StateSnapshot, runtime_status_at,
        should_enforce,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_distractions_authority::{
    ActivePhase, BlockingPhase, DistractionsRuntimeState, PauseReason, PhaseBlockingSettings,
    RuntimeAuthority,
};
use sqlx::Row;

fn config() -> DistractionsConfig {
    DistractionsConfig {
        mode: DistractionsMode::Blacklist,
        enabled: true,
        blocking: PhaseBlockingSettings::default(),
        blocked_category_ids: Vec::new(),
        custom_category_stacks: Vec::new(),
        blocked_hosts: vec!["reddit.com".to_string(), "youtube.com".to_string()],
        exception_hosts: vec!["music.youtube.com".to_string()],
        allowed_hosts: vec!["github.com".to_string()],
        limits: UsageLimitsConfig {
            enabled: true,
            items: Vec::new(),
        },
        limit_configuration_digest: Some("native-test-digest".into()),
    }
}

fn active_authority(phase: BlockingPhase, pause_reason: Option<PauseReason>) -> RuntimeAuthority {
    RuntimeAuthority::Active(ActivePhase {
        phase,
        pause_reason,
        run_id: "run-1".to_string(),
        occurrence_id: None,
        remaining_seconds: 60,
        total_seconds: 1500,
    })
}

fn status_for(phase: BlockingPhase, pause_reason: Option<PauseReason>) -> RuntimeStatus {
    RuntimeStatus {
        authority: active_authority(phase, pause_reason),
        remaining_seconds: Some(60),
        reason: None,
    }
}

fn runtime_for_phase(
    phase: BlockingPhase,
    pause_reason: Option<PauseReason>,
) -> DistractionsRuntimeState {
    runtime_for_phase_updated_at(
        phase,
        pause_reason,
        super::now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}

fn runtime_for_phase_updated_at(
    phase: BlockingPhase,
    pause_reason: Option<PauseReason>,
    updated_at: String,
) -> DistractionsRuntimeState {
    DistractionsRuntimeState {
        authority: active_authority(phase, pause_reason),
        updated_at,
        valid_until_ms: i64::MAX,
    }
}

#[test]
fn maps_block_event_metadata() {
    let updated = "2026-05-26T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let mut snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: Some(runtime_for_phase_updated_at(
            BlockingPhase::Focus,
            None,
            updated.to_rfc3339(),
        )),
    };
    let checked_at = updated + chrono::Duration::seconds(1);
    assert_eq!(
        block_event_context(&snapshot, checked_at).0.as_deref(),
        Some("focus")
    );
    snapshot.runtime.as_mut().unwrap().authority =
        active_authority(BlockingPhase::Focus, Some(PauseReason::Idle));
    assert_eq!(
        block_event_context(&snapshot, checked_at).0.as_deref(),
        Some("idle_pause")
    );
    assert_eq!(
        HostDecision::DailyLimit("YouTube".into()).event_decision(),
        "limit_exhausted"
    );
    assert_eq!(
        HostDecision::CustomCategory("Research traps".into()).rule_kind(),
        Some("custom_category")
    );
    assert_eq!(
        HostDecision::BlockedHost("youtube.com".into()).rule_kind(),
        Some("domain")
    );
}

#[test]
fn decision_reasons_preserve_wire_labels_and_typed_event_metadata() {
    let cases = [
        (HostDecision::Allowed, false, None, None),
        (
            HostDecision::SafetyAllowlist,
            false,
            Some("browser safety allowlist"),
            None,
        ),
        (
            HostDecision::WhitelistedHost("example.com".into()),
            false,
            Some("whitelist: example.com"),
            None,
        ),
        (
            HostDecision::ExceptionHost("example.com".into()),
            false,
            Some("exception: example.com"),
            None,
        ),
        (
            HostDecision::OutsideWhitelist,
            true,
            Some("not in whitelist"),
            Some("domain"),
        ),
        (
            HostDecision::BlockedHost("example.com".into()),
            true,
            Some("blocked host: example.com"),
            Some("domain"),
        ),
        (
            HostDecision::CustomCategory("daily limit: Research".into()),
            true,
            Some("custom stack: daily limit: Research"),
            Some("custom_category"),
        ),
        (
            HostDecision::BuiltInCategory("Social media".into()),
            true,
            Some("category: Social media"),
            Some("category"),
        ),
        (
            HostDecision::DailyLimit("category: Videos".into()),
            true,
            Some("daily limit: category: Videos"),
            Some("usage_limit"),
        ),
        (
            HostDecision::WeeklyLimit("Videos".into()),
            true,
            Some("weekly limit: Videos"),
            Some("usage_limit"),
        ),
    ];
    for (decision, blocked, label, kind) in cases {
        assert_eq!(decision.is_blocked(), blocked);
        assert_eq!(decision.matched_rule_name().as_deref(), label);
        assert_eq!(decision.rule_kind(), kind);
        let is_limit = matches!(
            decision,
            HostDecision::DailyLimit(_) | HostDecision::WeeklyLimit(_)
        );
        assert_eq!(
            decision.event_decision(),
            if is_limit {
                "limit_exhausted"
            } else {
                "blocked"
            }
        );
        assert_eq!(
            decision.blocker_mode(&DistractionsMode::Blacklist),
            if is_limit { "limit" } else { "blacklist" }
        );
        assert_eq!(
            decision.blocker_mode(&DistractionsMode::Whitelist),
            if is_limit { "limit" } else { "whitelist" }
        );
    }
}

#[test]
fn runtime_state_files_fail_closed_unless_well_formed() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-runtime-file-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("distractions-state.json");
    let current = serde_json::json!({
        "authority": {
            "status": "active",
            "phase": "focus",
            "pauseReason": null,
            "runId": "run-1",
            "occurrenceId": null,
            "remainingSeconds": 60,
            "totalSeconds": 1500
        },
        "updatedAt": "2026-05-28T12:00:00Z",
        "validUntilMs": 1_000
    });
    std::fs::write(&path, current.to_string()).unwrap();
    assert!(super::snapshot::read_runtime_state(&path).is_some());

    let mut malformed = Vec::new();
    for field in [
        "pauseReason",
        "runId",
        "occurrenceId",
        "remainingSeconds",
        "totalSeconds",
    ] {
        let mut missing = current.clone();
        missing["authority"].as_object_mut().unwrap().remove(field);
        malformed.push(missing);
    }
    let mut missing_validity = current.clone();
    missing_validity
        .as_object_mut()
        .unwrap()
        .remove("validUntilMs");
    malformed.push(missing_validity);
    let mut unknown_reason = current.clone();
    unknown_reason["authority"]["pauseReason"] = serde_json::json!("network");
    malformed.push(unknown_reason);
    malformed.push(serde_json::json!({
        "active": true,
        "paused": true,
        "pauseReason": null,
        "activeRunId": "run-1",
        "phase": "focus",
        "remainingSeconds": 60,
        "updatedAt": "2026-05-28T12:00:00Z"
    }));
    for contents in malformed {
        std::fs::write(&path, contents.to_string()).unwrap();
        assert!(
            super::snapshot::read_runtime_state(&path).is_none(),
            "{contents} must read as no runtime authority"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn block_events_are_spooled_without_opening_the_vault_or_keeping_full_urls() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-block-event-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let config_dir = root.join("config");
    let vault_path = root.join("vault");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::create_dir_all(&vault_path).unwrap();
    std::fs::write(vault_path.join("vault.json"), r#"{"vaultId":"vault-test"}"#).unwrap();
    std::fs::write(
        config_dir.join("app-state.json"),
        r#"{"deviceId":"desktop-test","activeVaultPath":null}"#,
    )
    .unwrap();
    let snapshot = StateSnapshot {
        config_dir: Some(config_dir.clone()),
        vault_path: Some(vault_path.clone()),
        config: config(),
        runtime: Some(runtime_for_phase(BlockingPhase::Focus, None)),
        limit_state: None,
    };
    let blocked = HostDecision::BlockedHost("youtube.com".into());

    assert!(
        spool_block_event(
            &snapshot,
            "2026-06-10T10:00:00.000Z",
            "https://youtube.com/watch",
            &blocked,
        )
        .is_err()
    );
    spool_block_event(
        &snapshot,
        "2026-06-10T10:00:00.000Z",
        "youtube.com",
        &blocked,
    )
    .unwrap();

    let vault_entries: Vec<_> = std::fs::read_dir(&vault_path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        vault_entries,
        ["vault.json"],
        "the host never opens the vault"
    );
    super::block_on(async {
        let spool_url = format!(
            "sqlite:{}",
            config_dir
                .join("distractions-device-spool.sqlite")
                .to_string_lossy()
        );
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&spool_url)
            .await
            .unwrap();
        let rows = sqlx::query(
            "SELECT vault_id, device_id, run_id, source_key, decision, phase, rule_kind,
                    blocker_mode
             FROM pending_block_events",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 1, "a refused URL leaves nothing behind");
        let text = |column: &str| rows[0].try_get::<String, _>(column).unwrap();
        assert_eq!(text("vault_id"), "vault-test");
        assert_eq!(text("device_id"), "desktop-test");
        assert_eq!(text("run_id"), "run-1");
        assert_eq!(text("source_key"), "youtube.com");
        assert_eq!(text("decision"), "blocked");
        assert_eq!(text("phase"), "focus");
        assert_eq!(text("rule_kind"), "domain");
        assert_eq!(text("blocker_mode"), "blacklist");
        pool.close().await;
    });
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn usage_samples_are_spooled_outside_the_vault_until_the_app_acknowledges_them() {
    let vault_path = std::env::temp_dir().join(format!(
        "ganbaru-native-usage-sample-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&vault_path);
    std::fs::create_dir_all(&vault_path).unwrap();
    let config_path = vault_path.join("device-state");
    std::fs::create_dir_all(&config_path).unwrap();
    std::fs::write(vault_path.join("vault.json"), r#"{"vaultId":"vault-test"}"#).unwrap();
    std::fs::write(
        config_path.join("app-state.json"),
        r#"{"deviceId":"desktop-test","activeVaultPath":null}"#,
    )
    .unwrap();
    let db_path = vault_path.join("ganbaru.sqlite");
    std::fs::File::create(&db_path).unwrap();
    let sample = || super::UsageSample {
        id: "sample-1".to_string(),
        source_type: "website".to_string(),
        source_key: "example.com".to_string(),
        display_name: Some("Example".to_string()),
        started_at_ms: 1_700_000_000_000,
        elapsed_seconds: 30,
        local_date: "2026-06-10".to_string(),
        created_at_ms: 1_700_000_030_000,
    };

    assert!(super::record_usage_sample(None, Some(&vault_path), sample()).is_err());
    super::record_usage_sample(Some(&config_path), Some(&vault_path), sample()).unwrap();

    super::block_on(async {
        let spool_url = format!(
            "sqlite:{}",
            config_path
                .join("distractions-device-spool.sqlite")
                .to_string_lossy()
        );
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&spool_url)
            .await
            .unwrap();
        let row =
            sqlx::query("SELECT vault_id, device_id, elapsed_seconds FROM pending_usage_samples")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(row.try_get::<String, _>("vault_id").unwrap(), "vault-test");
        assert_eq!(
            row.try_get::<String, _>("device_id").unwrap(),
            "desktop-test"
        );
        assert_eq!(row.try_get::<i64, _>("elapsed_seconds").unwrap(), 30);
        pool.close().await;
    });
    let _ = std::fs::remove_dir_all(&vault_path);
}

#[test]
fn retried_browser_usage_keeps_the_same_device_sample_id() {
    let request = super::NativeRequest {
        message_type: "record_usage".to_string(),
        url: None,
        host: None,
        log_event: None,
        source_type: Some("website".to_string()),
        source_key: Some("example.com".to_string()),
        display_name: Some("Example".to_string()),
        elapsed_seconds: Some(30),
        started_at_ms: Some(1_700_000_000_000),
        local_date: Some("2026-06-10".to_string()),
    };
    let first = super::normalize_usage_sample(&request).unwrap();
    let retry = super::normalize_usage_sample(&request).unwrap();
    assert_eq!(first.id, retry.id);
}

#[test]
fn active_runtime_state_remains_fresh_inside_heartbeat_window() {
    let snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        runtime: Some(runtime_for_phase_updated_at(
            BlockingPhase::Focus,
            None,
            "2026-05-26T00:00:00.000Z".to_string(),
        )),
        limit_state: None,
    };
    let checked_at = DateTime::parse_from_rfc3339("2026-05-26T00:00:44.000Z")
        .unwrap()
        .with_timezone(&Utc);

    let status = runtime_status_at(&snapshot, checked_at);

    assert_eq!(
        status.active_phase().map(|active| active.phase),
        Some(BlockingPhase::Focus)
    );
    assert_eq!(status.remaining_seconds, Some(16));
    assert!(status.reason.is_none());
}

#[test]
fn active_runtime_state_fails_open_after_missed_heartbeat() {
    let snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        runtime: Some(runtime_for_phase_updated_at(
            BlockingPhase::Focus,
            None,
            "2026-05-26T00:00:00.000Z".to_string(),
        )),
        limit_state: None,
    };
    let checked_at = DateTime::parse_from_rfc3339("2026-05-26T00:00:46.000Z")
        .unwrap()
        .with_timezone(&Utc);

    let status = runtime_status_at(&snapshot, checked_at);

    assert_eq!(status.authority, RuntimeAuthority::Inactive {});
    assert_eq!(status.remaining_seconds, None);
    assert_eq!(status.reason, Some(InactiveReason::Stale));
}

#[test]
fn fresh_heartbeat_cannot_extend_accepted_phase_or_owner_validity() {
    let updated = "2026-05-26T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let mut snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: Some(runtime_for_phase_updated_at(
            BlockingPhase::Focus,
            None,
            updated.to_rfc3339(),
        )),
    };
    let is_active = |snapshot: &StateSnapshot, offset: chrono::Duration| {
        runtime_status_at(snapshot, updated + offset)
            .active_phase()
            .is_some()
    };
    snapshot.runtime.as_mut().unwrap().valid_until_ms = updated.timestamp_millis() + 500;
    assert!(is_active(&snapshot, chrono::Duration::milliseconds(499)));
    let expired = runtime_status_at(&snapshot, updated + chrono::Duration::milliseconds(500));
    assert_eq!(expired.authority, RuntimeAuthority::Inactive {});
    assert_eq!(expired.reason, Some(InactiveReason::ValidityExpired));
    snapshot.runtime.as_mut().unwrap().authority =
        active_authority(BlockingPhase::Focus, Some(PauseReason::Manual));
    assert!(!is_active(&snapshot, chrono::Duration::milliseconds(500)));
    let runtime = snapshot.runtime.as_mut().unwrap();
    runtime.valid_until_ms = i64::MAX;
    runtime.authority = RuntimeAuthority::Active(ActivePhase {
        phase: BlockingPhase::Focus,
        pause_reason: None,
        run_id: "run-1".to_string(),
        occurrence_id: None,
        remaining_seconds: 1,
        total_seconds: 1500,
    });
    assert!(is_active(&snapshot, chrono::Duration::milliseconds(999)));
    assert!(!is_active(&snapshot, chrono::Duration::seconds(1)));
}

#[test]
fn extracts_host_from_url() {
    assert_eq!(
        host_from_url("https://old.reddit.com/r/all?x=1").as_deref(),
        Some("old.reddit.com")
    );
}

#[test]
fn matches_subdomains_only_on_boundaries() {
    assert!(host_matches_rule("old.reddit.com", "reddit.com"));
    assert!(!host_matches_rule("badreddit.com", "reddit.com"));
}

#[test]
fn reads_enabled_host_rules() {
    let value = serde_json::json!([
        { "host": "Reddit.com", "enabled": true },
        { "host": "youtube.com", "enabled": false },
        { "host": "Docs.GitHub.com", "enabled": true },
        { "host": "reddit.com", "enabled": true }
    ]);
    assert_eq!(
        super::config::read_host_array(Some(&value)),
        vec!["reddit.com".to_string(), "docs.github.com".to_string()]
    );
}

#[test]
fn reads_only_enabled_built_in_categories() {
    let value = serde_json::json!([
        { "id": "social-media", "enabled": true },
        { "id": "streaming", "enabled": false },
        { "id": "news", "enabled": true },
        { "id": "unknown", "enabled": true }
    ]);
    assert_eq!(
        super::config::read_category_array(Some(&value)),
        vec!["social-media".to_string(), "news".to_string()]
    );
}

#[test]
fn reads_default_built_in_categories_without_news() {
    let categories = super::config::read_category_array(None);
    assert!(!categories.contains(&"news".to_string()));
    assert!(categories.contains(&"social-media".to_string()));
    assert!(categories.contains(&"streaming".to_string()));
}

#[test]
fn reads_enabled_custom_category_stacks() {
    let value = serde_json::json!([
        {
            "id": "research-traps",
            "name": "  Research traps  ",
            "enabled": true,
            "hosts": [
                { "host": "news.ycombinator.com", "enabled": true },
                { "host": "reddit.com", "enabled": false }
            ]
        },
        {
            "id": "disabled",
            "name": "Disabled",
            "enabled": false,
            "hosts": [{ "host": "example.com", "enabled": true }]
        }
    ]);
    let stacks = super::config::read_custom_category_stacks(Some(&value));
    assert_eq!(stacks.len(), 1);
    assert_eq!(stacks[0].id, "research-traps");
    assert_eq!(stacks[0].name, "Research traps");
    assert_eq!(stacks[0].hosts, vec!["news.ycombinator.com".to_string()]);
}

#[test]
fn predecessor_string_rule_entries_are_not_loaded() {
    let hosts = serde_json::json!(["reddit.com"]);
    let categories = serde_json::json!(["social-media"]);
    let stack = serde_json::json!({
        "id": "old-stack",
        "name": "Old stack",
        "hosts": ["example.com"]
    });

    assert!(super::config::read_host_array(Some(&hosts)).is_empty());
    assert!(super::config::read_category_array(Some(&categories)).is_empty());
    assert!(super::config::read_custom_category_stack(&stack).is_none());
}

#[test]
fn distractions_mode_and_rule_enabled_flags_are_explicit() {
    assert!(super::config::read_mode(&serde_json::json!({})).is_none());
    assert!(super::config::read_host_rule(&serde_json::json!({ "host": "example.com" })).is_none());
    assert!(
        super::config::read_custom_category_stack(&serde_json::json!({
            "id": "stack",
            "name": "Stack",
            "hosts": [{ "host": "example.com", "enabled": true }]
        }))
        .is_none()
    );
}

#[test]
fn lets_exceptions_override_blocked_parent_domains() {
    let decision = decide_url("music.youtube.com", None, &config());
    assert!(!decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("exception: music.youtube.com")
    );
}

#[test]
fn blocks_matching_parent_domain() {
    let decision = decide_url("old.reddit.com", None, &config());
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("blocked host: reddit.com")
    );
}

#[test]
fn blocks_exhausted_daily_website_limits_without_active_pomodoro_rules() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.limits.items = vec![super::config::UsageLimit {
        id: "youtube".to_string(),
        name: "YouTube".to_string(),
        enabled: true,
        minutes_per_day: Some(10),
        minutes_per_week: None,
        entries: vec![super::config::UsageLimitEntry {
            id: "youtube-website".to_string(),
            name: None,
            website_host: Some("youtube.com".to_string()),
            mobile_app_name: None,
            desktop_app_name: None,
        }],
    }];
    let mut limit_state = super::snapshot::LimitState {
        local_date: "2026-05-28".to_string(),
        week_start_local_date: "2026-05-25".to_string(),
        updated_at: super::now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        database_path: "/tmp/ganbaru-vault/ganbaru.sqlite".to_string(),
        configuration_digest: Some("native-test-digest".into()),
        limits: vec![super::snapshot::LimitStateItem {
            id: "youtube".to_string(),
            period: "day".to_string(),
            window_start_local_date: "2026-05-28".to_string(),
            window_end_local_date: "2026-05-28".to_string(),
            used_seconds: 600,
            limit_seconds: 600,
            remaining_seconds: 0,
            exhausted: true,
        }],
    };

    let decision = super::rules::decide_url_with_limits(
        "music.youtube.com",
        None,
        &config,
        Some(&limit_state),
        false,
    );

    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("daily limit: YouTube")
    );
    let mut increased_budget = config.clone();
    increased_budget.limits.items[0].minutes_per_day = Some(20);
    assert!(
        !super::rules::decide_url_with_limits(
            "music.youtube.com",
            None,
            &increased_budget,
            Some(&limit_state),
            false
        )
        .is_blocked()
    );
    limit_state.configuration_digest = Some("obsolete-configuration".into());
    assert!(
        !super::rules::decide_url_with_limits(
            "music.youtube.com",
            None,
            &config,
            Some(&limit_state),
            false
        )
        .is_blocked()
    );
    limit_state.configuration_digest = None;
    assert!(
        !super::rules::decide_url_with_limits(
            "music.youtube.com",
            None,
            &config,
            Some(&limit_state),
            false
        )
        .is_blocked()
    );
}

#[test]
fn active_focus_rules_win_over_limit_blocks() {
    let mut config = config();
    config.limits.items = vec![super::config::UsageLimit {
        id: "reddit".to_string(),
        name: "Reddit limit".to_string(),
        enabled: true,
        minutes_per_day: Some(10),
        minutes_per_week: None,
        entries: vec![super::config::UsageLimitEntry {
            id: "reddit-website".to_string(),
            name: None,
            website_host: Some("reddit.com".to_string()),
            mobile_app_name: None,
            desktop_app_name: None,
        }],
    }];
    let limit_state = super::snapshot::LimitState {
        local_date: "2026-05-28".to_string(),
        week_start_local_date: "2026-05-25".to_string(),
        updated_at: super::now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        database_path: "/tmp/ganbaru-vault/ganbaru.sqlite".to_string(),
        configuration_digest: Some("native-test-digest".into()),
        limits: vec![super::snapshot::LimitStateItem {
            id: "reddit".to_string(),
            period: "day".to_string(),
            window_start_local_date: "2026-05-28".to_string(),
            window_end_local_date: "2026-05-28".to_string(),
            used_seconds: 600,
            limit_seconds: 600,
            remaining_seconds: 0,
            exhausted: true,
        }],
    };

    let decision = super::rules::decide_url_with_limits(
        "old.reddit.com",
        None,
        &config,
        Some(&limit_state),
        true,
    );

    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("blocked host: reddit.com")
    );
}

#[test]
fn limit_state_requires_the_current_on_disk_shape() {
    let current = serde_json::json!({
        "localDate": "2026-05-28",
        "weekStartLocalDate": "2026-05-25",
        "updatedAt": "2026-05-28T12:00:00Z",
        "configurationDigest": "native-test-digest",
        "databasePath": "/tmp/ganbaru-vault/ganbaru.sqlite",
        "limits": [{
            "id": "reddit",
            "period": "day",
            "windowStartLocalDate": "2026-05-28",
            "windowEndLocalDate": "2026-05-28",
            "usedSeconds": 60,
            "limitSeconds": 600,
            "remainingSeconds": 540,
            "exhausted": false
        }]
    });
    assert!(serde_json::from_value::<super::snapshot::LimitState>(current.clone()).is_ok());

    for field in ["weekStartLocalDate", "databasePath", "configurationDigest"] {
        let mut missing = current.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<super::snapshot::LimitState>(missing).is_err());
    }
    for field in ["period", "windowStartLocalDate", "windowEndLocalDate"] {
        let mut missing = current.clone();
        missing["limits"][0].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<super::snapshot::LimitState>(missing).is_err());
    }
}

#[test]
fn blocks_enabled_built_in_categories() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.blocked_category_ids = vec!["social-media".to_string()];
    let decision = decide_url("old.reddit.com", None, &config);
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("category: Social media")
    );
}

#[test]
fn blocks_streaming_category_keyword_matches_in_domains() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.blocked_category_ids = vec!["streaming".to_string()];
    let decision = decide_url(
        "watch-anime.example",
        Some("https://watch-anime.example/episode/1"),
        &config,
    );
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("category: Streaming")
    );
}

#[test]
fn blocks_built_in_category_keyword_matches_in_domains() {
    let cases = [
        (
            "local-news.example",
            "https://local-news.example/story",
            "news",
            "category: News",
        ),
        (
            "livescore.example",
            "https://livescore.example/game",
            "sports",
            "category: Sports",
        ),
        (
            "online-casino.example",
            "https://online-casino.example/table",
            "gambling",
            "category: Gambling",
        ),
        (
            "mini-game.example",
            "https://mini-game.example/play",
            "gaming",
            "category: Gaming",
        ),
        (
            "shopee.example",
            "https://shopee.example/deals",
            "shopping",
            "category: Shopping",
        ),
        (
            "best-hookup.example",
            "https://best-hookup.example/profile",
            "dating",
            "category: Dating",
        ),
        (
            "crypto-watch.example",
            "https://crypto-watch.example/chart",
            "trading",
            "category: Trading",
        ),
    ];
    for (host, url, category_id, matched_rule_name) in cases {
        let mut config = config();
        config.blocked_hosts.clear();
        config.blocked_category_ids = vec![category_id.to_string()];
        let decision = decide_url(host, Some(url), &config);
        assert!(decision.is_blocked());
        assert_eq!(
            decision.matched_rule_name().as_deref(),
            Some(matched_rule_name)
        );
    }
}

#[test]
fn blocks_nsfw_category_keyword_matches_in_domains() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.blocked_category_ids = vec!["nsfw".to_string()];
    let decision = decide_url(
        "example-porn-site.test",
        Some("https://example-porn-site.test/watch"),
        &config,
    );
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("category: NSFW")
    );
}

#[test]
fn blocks_nsfw_category_keyword_matches_in_reddit_subreddits() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.blocked_category_ids = vec!["nsfw".to_string()];
    let decision = decide_url(
        "old.reddit.com",
        Some("https://old.reddit.com/r/gwstories/comments/123/title"),
        &config,
    );
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("category: NSFW")
    );
}

#[test]
fn leaves_harmless_lookalikes_of_category_keywords_open() {
    let cases = [
        ("betterhelp.com", "/", "gambling"),
        ("planningpoker.com", "/", "gambling"),
        ("analytics.google.com", "/", "nsfw"),
        ("javascript.info", "/", "nsfw"),
        ("www.xxxlutz.de", "/", "nsfw"),
        ("www.dickinson.edu", "/", "nsfw"),
        ("reddit.com", "/r/dataanalysis/", "nsfw"),
        ("www.pygame.org", "/", "gaming"),
        ("console.aws.amazon.com", "/", "shopping"),
    ];
    for (host, path, category_id) in cases {
        let mut config = config();
        config.blocked_hosts.clear();
        config.blocked_category_ids = vec![category_id.to_string()];
        let decision = decide_url(host, Some(&format!("https://{host}{path}")), &config);
        assert_eq!(decision.matched_rule_name(), None, "{host}{path}");
        assert!(!decision.is_blocked(), "{host}{path}");
    }
}

#[test]
fn blocks_category_domain_endings_and_whole_subreddit_names() {
    let cases = [
        ("betano.bet.br", "/", "gambling"),
        ("example.sex", "/", "nsfw"),
        ("jav.guru", "/", "nsfw"),
        ("reddit.com", "/r/anal/", "nsfw"),
        ("reddit.com", "/r/unixporn/", "nsfw"),
        ("adult-videos.example", "/", "nsfw"),
        ("gamedev-games.example", "/", "gaming"),
    ];
    for (host, path, category_id) in cases {
        let mut config = config();
        config.blocked_hosts.clear();
        config.blocked_category_ids = vec![category_id.to_string()];
        let decision = decide_url(host, Some(&format!("https://{host}{path}")), &config);
        assert!(decision.is_blocked(), "{host}{path}");
    }
}

#[test]
fn ignores_reddit_post_titles_for_nsfw_category_keyword_matching() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.blocked_category_ids = vec!["nsfw".to_string()];
    let decision = decide_url(
        "reddit.com",
        Some("https://reddit.com/r/productivity/comments/123/nsfw_post_title"),
        &config,
    );
    assert!(!decision.is_blocked());
    assert_eq!(decision.matched_rule_name(), None);
}

#[test]
fn blocks_enabled_custom_category_stacks() {
    let mut config = config();
    config.blocked_hosts.clear();
    config.custom_category_stacks = vec![super::config::CustomCategoryStack {
        id: "research-traps".to_string(),
        name: "Research traps".to_string(),
        hosts: vec!["news.ycombinator.com".to_string()],
    }];
    let decision = decide_url("news.ycombinator.com", None, &config);
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("custom stack: Research traps")
    );
}

#[test]
fn enforces_short_and_long_break_settings_independently() {
    let mut config = config();
    config.blocking.block_during_short_breaks = true;
    config.blocking.block_during_long_breaks = false;

    assert!(should_enforce(
        &config,
        &status_for(BlockingPhase::ShortBreak, None)
    ));
    assert!(!should_enforce(
        &config,
        &status_for(BlockingPhase::LongBreak, None)
    ));
}

#[test]
fn enforces_focus_independently_from_break_toggles() {
    let mut config = config();
    config.blocking.block_during_focus = false;
    config.blocking.block_during_short_breaks = true;

    assert!(!should_enforce(
        &config,
        &status_for(BlockingPhase::Focus, None)
    ));
    assert!(should_enforce(
        &config,
        &status_for(BlockingPhase::ShortBreak, None)
    ));
}

#[test]
fn skips_paused_focus_when_pause_setting_enabled() {
    let paused = status_for(BlockingPhase::Focus, Some(PauseReason::Manual));

    assert!(!should_enforce(&config(), &paused));
}

#[test]
fn keeps_enforcing_idle_paused_focus() {
    let paused = status_for(BlockingPhase::Focus, Some(PauseReason::Idle));

    assert!(should_enforce(&config(), &paused));
}

#[test]
fn keeps_enforcing_suspend_paused_focus() {
    let paused = status_for(BlockingPhase::Focus, Some(PauseReason::Suspend));

    assert!(should_enforce(&config(), &paused));
}

#[test]
fn paused_runtime_with_an_unknown_reason_reads_as_no_authority() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-pause-reason-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("distractions-state.json");
    let paused = serde_json::json!({
        "authority": {
            "status": "active",
            "phase": "focus",
            "pauseReason": "paused",
            "runId": "run-1",
            "occurrenceId": null,
            "remainingSeconds": 60,
            "totalSeconds": 1500
        },
        "updatedAt": super::now_utc().to_rfc3339(),
        "validUntilMs": i64::MAX
    });
    std::fs::write(&path, paused.to_string()).unwrap();
    let snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        runtime: super::snapshot::read_runtime_state(&path),
        limit_state: None,
    };

    assert!(snapshot.runtime.is_none());
    assert!(!should_enforce(
        &snapshot.config,
        &runtime_status_at(&snapshot, super::now_utc())
    ));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn enforces_paused_focus_when_pause_setting_disabled() {
    let mut config = config();
    config.blocking.pause_during_focus_pause = false;
    let paused = status_for(BlockingPhase::Focus, Some(PauseReason::Manual));

    assert!(should_enforce(&config, &paused));
}

#[test]
fn disabled_rules_never_enforce_an_active_phase() {
    let mut config = config();
    config.enabled = false;

    assert!(!should_enforce(
        &config,
        &status_for(BlockingPhase::Focus, None)
    ));
}

#[test]
fn blocks_hosts_outside_whitelist_mode() {
    let mut config = config();
    config.mode = DistractionsMode::Whitelist;
    let decision = decide_url("reddit.com", None, &config);
    assert!(decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("not in whitelist")
    );
}

#[test]
fn allows_hosts_inside_whitelist_mode() {
    let mut config = config();
    config.mode = DistractionsMode::Whitelist;
    let decision = decide_url("docs.github.com", None, &config);
    assert!(!decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("whitelist: github.com")
    );
}

#[test]
fn rules_fingerprint_changes_when_mode_or_rules_change() {
    let mut changed_config = config();
    let base = super::rules::rules_fingerprint(&changed_config, None);

    changed_config.mode = DistractionsMode::Whitelist;
    assert_ne!(super::rules::rules_fingerprint(&changed_config, None), base);

    changed_config.mode = DistractionsMode::Blacklist;
    changed_config
        .blocked_hosts
        .push("news.ycombinator.com".to_string());
    assert_ne!(super::rules::rules_fingerprint(&changed_config, None), base);

    let mut category_config = config();
    category_config
        .blocked_category_ids
        .push("news".to_string());
    assert_ne!(
        super::rules::rules_fingerprint(&category_config, None),
        base
    );
}

#[test]
fn block_events_leave_no_device_local_browsing_log() {
    let config_path = std::env::temp_dir().join(format!(
        "ganbaru-native-block-log-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&config_path);
    std::fs::create_dir_all(&config_path).unwrap();
    let snapshot = StateSnapshot {
        config_dir: Some(config_path.clone()),
        vault_path: None,
        config: config(),
        runtime: Some(runtime_for_phase(BlockingPhase::Focus, None)),
        limit_state: None,
    };

    super::log_block_event(
        &snapshot,
        "youtube.com",
        &HostDecision::BlockedHost("youtube.com".into()),
    );

    let entries = std::fs::read_dir(&config_path).unwrap().count();
    assert_eq!(entries, 0);
    let _ = std::fs::remove_dir_all(&config_path);
}

#[cfg(unix)]
#[test]
fn host_created_configuration_directories_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-private-dir-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let status_path = root.join("config").join("status.json");

    super::write_text_file_atomically(&status_path, "{}").unwrap();

    for directory in [root.as_path(), status_path.parent().unwrap()] {
        let mode = std::fs::metadata(directory).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", directory.display());
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn published_rules_apply_only_to_the_vault_they_were_read_from() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-rules-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let rules_path = root.join("distractions-rules.json");
    let vault = root.join("vault");
    let rules = serde_json::json!({
        "vaultPath": vault,
        "distractions": {
            "mode": "whitelist",
            "blockedHosts": [{ "host": "example.com", "enabled": true }],
            "limits": { "enabled": true, "items": [] },
        },
    });
    std::fs::write(&rules_path, rules.to_string()).unwrap();

    let read = super::config::read_rules(&rules_path, &vault).expect("rules of the vault");
    assert!(matches!(read.mode, DistractionsMode::Whitelist));
    assert_eq!(read.blocked_hosts, vec!["example.com"]);
    assert!(read.limit_configuration_digest.is_some());
    assert!(super::config::read_rules(&rules_path, &root.join("other")).is_none());

    let defaults = super::config::default_config();
    assert!(!defaults.blocked_category_ids.is_empty());
    assert!(!defaults.blocked_category_ids.iter().any(|id| id == "news"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn block_events_record_only_the_current_runtime_phase_and_run() {
    let updated = "2026-05-26T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let mut snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: Some(runtime_for_phase_updated_at(
            BlockingPhase::Focus,
            None,
            updated.to_rfc3339(),
        )),
    };
    assert_eq!(
        block_event_context(&snapshot, updated + chrono::Duration::seconds(10)),
        (Some("focus".to_string()), Some("run-1".to_string()))
    );
    assert_eq!(
        block_event_context(&snapshot, updated + chrono::Duration::seconds(46)),
        (None, None),
        "a stale runtime file must not stamp its run on a later block"
    );
    snapshot.runtime.as_mut().unwrap().authority = RuntimeAuthority::Inactive {};
    assert_eq!(
        block_event_context(&snapshot, updated + chrono::Duration::seconds(10)),
        (None, None),
        "an inactive runtime records no phase or run"
    );
}

fn page_snapshot(phase: Option<(BlockingPhase, Option<PauseReason>)>) -> StateSnapshot {
    let updated_at = "2026-05-28T12:00:00.000Z".to_string();
    let runtime = match phase {
        Some((phase, pause_reason)) => {
            runtime_for_phase_updated_at(phase, pause_reason, updated_at)
        }
        None => DistractionsRuntimeState {
            authority: RuntimeAuthority::Inactive {},
            updated_at,
            valid_until_ms: i64::MAX,
        },
    };
    StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: Some(runtime),
    }
}

fn page_state_after(snapshot: &StateSnapshot, host: Option<&str>, elapsed_ms: i64) -> PageState {
    let written_at = "2026-05-28T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
    page_state_at(
        snapshot,
        host,
        None,
        written_at + chrono::Duration::milliseconds(elapsed_ms),
    )
}

#[test]
fn page_state_counts_a_running_phase_down_and_holds_a_paused_one() {
    let running = page_snapshot(Some((BlockingPhase::Focus, None)));
    let state = page_state_after(&running, Some("reddit.com"), 1_500);
    assert_eq!(state.app, AppState::Session);
    assert_eq!(
        state.session,
        Some(SessionState {
            phase: BlockingPhase::Focus,
            paused: false,
            remaining_ms: 58_500,
            total_ms: 1_500_000,
        })
    );
    assert_eq!(state.site.unwrap().blocked_by, Some(BlockCause::Rules));

    let paused = page_snapshot(Some((BlockingPhase::Focus, Some(PauseReason::Manual))));
    let state = page_state_after(&paused, Some("reddit.com"), 1_500);
    let session = state.session.unwrap();
    assert!(session.paused);
    assert_eq!(session.remaining_ms, 60_000);
    let site = state.site.unwrap();
    assert_eq!(site.blocked_by, None);
    assert_eq!(site.blocked_phases, BlockingPhase::ALL);
}

#[test]
fn page_state_tells_a_closed_app_from_an_idle_one_and_a_phase_change() {
    let mut snapshot = page_snapshot(None);
    assert_eq!(page_state_after(&snapshot, None, 0).app, AppState::Idle);
    assert_eq!(
        page_state_after(&snapshot, None, 76_000).app,
        AppState::Closed
    );
    snapshot.runtime = None;
    assert_eq!(page_state_after(&snapshot, None, 0).app, AppState::Closed);

    let mut ended = page_snapshot(Some((BlockingPhase::Focus, None)));
    if let Some(RuntimeAuthority::Active(active)) =
        ended.runtime.as_mut().map(|runtime| &mut runtime.authority)
    {
        active.remaining_seconds = 1;
    }
    let state = page_state_after(&ended, None, 2_000);
    assert_eq!(state.app, AppState::Changing);
    assert_eq!(state.session, None);

    let mut expired_idle = page_snapshot(None);
    if let Some(runtime) = expired_idle.runtime.as_mut() {
        runtime.valid_until_ms = 0;
    }
    assert_eq!(page_state_after(&expired_idle, None, 0).app, AppState::Idle);
}

#[test]
fn page_state_names_the_phases_that_block_a_site_before_a_session_starts() {
    let mut snapshot = page_snapshot(None);
    snapshot.config.blocking.block_during_short_breaks = false;
    snapshot.config.blocking.block_during_long_breaks = false;
    let site = page_state_after(&snapshot, Some("reddit.com"), 0)
        .site
        .unwrap();
    assert_eq!(site.blocked_by, None);
    assert_eq!(site.blocked_phases, [BlockingPhase::Focus]);
    let open = page_state_after(&snapshot, Some("github.com"), 0)
        .site
        .unwrap();
    assert!(open.blocked_phases.is_empty());
    assert_eq!(page_state_after(&snapshot, None, 0).site, None);
}

#[test]
fn page_state_keeps_showing_the_session_while_blocking_is_turned_off() {
    let mut snapshot = page_snapshot(Some((BlockingPhase::Focus, None)));
    snapshot.config.enabled = false;
    let state = page_state_after(&snapshot, Some("reddit.com"), 0);
    assert!(!state.blocking_enabled);
    assert_eq!(state.app, AppState::Session);
    let site = state.site.unwrap();
    assert_eq!(site.blocked_by, None);
    assert!(site.blocked_phases.is_empty());
}

#[test]
fn page_state_shows_the_site_limit_with_the_least_time_left() {
    let total = |period: &str, used_seconds: i64, limit_seconds: i64| LimitStateItem {
        id: "youtube".into(),
        period: period.into(),
        window_start_local_date: "2026-05-28".into(),
        window_end_local_date: "2026-05-28".into(),
        used_seconds,
        limit_seconds,
        remaining_seconds: (limit_seconds - used_seconds).max(0),
        exhausted: used_seconds >= limit_seconds,
    };
    let mut snapshot = page_snapshot(None);
    snapshot.config.limits.items = vec![super::config::UsageLimit {
        id: "youtube".into(),
        name: "YouTube".into(),
        enabled: true,
        minutes_per_day: Some(10),
        minutes_per_week: Some(60),
        entries: vec![super::config::UsageLimitEntry {
            id: "youtube-website".into(),
            name: None,
            website_host: Some("youtube.com".into()),
            mobile_app_name: None,
            desktop_app_name: None,
        }],
    }];
    let limit_state = |limits| super::snapshot::LimitState {
        local_date: "2026-05-28".into(),
        week_start_local_date: "2026-05-25".into(),
        updated_at: "2026-05-28T12:00:00Z".into(),
        database_path: "/tmp/ganbaru-vault/ganbaru.sqlite".into(),
        configuration_digest: Some("native-test-digest".into()),
        limits,
    };
    snapshot.limit_state = Some(limit_state(vec![
        total("day", 120, 600),
        total("week", 3_400, 3_600),
    ]));
    let site = page_state_after(&snapshot, Some("youtube.com"), 0)
        .site
        .unwrap();
    assert_eq!(site.blocked_by, None);
    let limit = site.limit.unwrap();
    assert_eq!(
        (
            limit.period.as_str(),
            limit.used_seconds,
            limit.limit_seconds
        ),
        ("week", 3_400, 3_600)
    );
    let other = page_state_after(&snapshot, Some("github.com"), 0)
        .site
        .unwrap();
    assert_eq!(other.limit, None);

    snapshot.limit_state = Some(limit_state(vec![total("day", 600, 600)]));
    let site = page_state_after(&snapshot, Some("youtube.com"), 0)
        .site
        .unwrap();
    assert_eq!(site.blocked_by, Some(BlockCause::Limit));
}

#[test]
fn page_state_answers_with_the_wire_names_the_popup_reads() {
    let snapshot = page_snapshot(Some((BlockingPhase::ShortBreak, None)));
    let state = page_state_after(&snapshot, Some("reddit.com"), 0);
    assert_eq!(
        serde_json::to_value(&state).unwrap(),
        serde_json::json!({
            "app": "session",
            "blockingEnabled": true,
            "session": {
                "phase": "short_break",
                "paused": false,
                "remainingMs": 60_000,
                "totalMs": 1_500_000
            },
            "site": {
                "host": "reddit.com",
                "blockedBy": "rules",
                "blockedPhases": ["focus", "short_break", "long_break"],
                "limit": null
            }
        })
    );
}
