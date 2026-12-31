use super::{
    config::{DistractionsConfig, DistractionsMode, UsageLimitsConfig},
    events::{block_event_context, spool_block_event},
    popup_state::{AppState, PopupState, SessionState, popup_state_at},
    rules::{BlockSource, ExhaustedLimit, HostDecision, decide_url, host_from_url},
    snapshot::{InactiveReason, RuntimeStatus, StateSnapshot, runtime_status_at, should_enforce},
};
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_distractions_authority::website_categories::{CategoryWebsites, host_matches_rule};
use ganbaru_distractions_authority::{
    ActivePhase, BlockingPhase, DistractionsRuntimeState, PauseReason, PhaseBlockingSettings,
    PhaseClock, RuntimeAuthority,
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
        category_websites: CategoryWebsites::default(),
        limit_configuration_digest: Some("native-test-digest".into()),
    }
}

/// An exhausted limit named `name` that belongs to no category.
fn exhausted(name: &str) -> ExhaustedLimit {
    ExhaustedLimit {
        name: name.to_string(),
        owner_category: None,
        limit_seconds: 600,
        window_end_local_date: "2026-05-28".to_string(),
    }
}

/// Epoch milliseconds of an RFC 3339 instant.
fn epoch_ms(instant: &str) -> i64 {
    instant.parse::<DateTime<Utc>>().unwrap().timestamp_millis()
}

/// A phase with a minute left, counted from now while it runs.
fn active_authority(phase: BlockingPhase, pause_reason: Option<PauseReason>) -> RuntimeAuthority {
    RuntimeAuthority::Active(ActivePhase {
        phase,
        clock: match pause_reason {
            None => PhaseClock::Running {
                ends_at_ms: super::now_utc().timestamp_millis() + 60_000,
            },
            Some(reason) => PhaseClock::Paused {
                reason,
                remaining_ms: 60_000,
            },
        },
        run_id: "run-1".to_string(),
        occurrence_id: None,
        total_ms: 1_500_000,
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
    let mut authority = active_authority(phase, pause_reason);
    if let RuntimeAuthority::Active(ActivePhase {
        clock: PhaseClock::Running { ends_at_ms },
        ..
    }) = &mut authority
    {
        *ends_at_ms = epoch_ms(&updated_at) + 60_000;
    }
    DistractionsRuntimeState {
        authority,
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
        HostDecision::DailyLimit(exhausted("YouTube")).event_decision(),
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
            HostDecision::BuiltInCategory {
                id: "social-media".into(),
                label: "Social media".into(),
            },
            true,
            Some("category: Social media"),
            Some("category"),
        ),
        (
            HostDecision::DailyLimit(exhausted("category: Videos")),
            true,
            Some("daily limit: category: Videos"),
            Some("usage_limit"),
        ),
        (
            HostDecision::WeeklyLimit(exhausted("Videos")),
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
            "clock": { "status": "running", "endsAtMs": 60_000 },
            "runId": "run-1",
            "occurrenceId": null,
            "totalMs": 1_500_000
        },
        "updatedAt": "2026-05-28T12:00:00Z",
        "validUntilMs": 1_000
    });
    std::fs::write(&path, current.to_string()).unwrap();
    assert!(super::snapshot::read_runtime_state(&path).is_some());

    let mut malformed = Vec::new();
    for field in ["clock", "runId", "occurrenceId", "totalMs"] {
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
    unknown_reason["authority"]["clock"] =
        serde_json::json!({ "status": "paused", "reason": "network", "remainingMs": 60_000 });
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
        youtube_access: None,
        spotify_access: None,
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
        clock: PhaseClock::Running {
            ends_at_ms: updated.timestamp_millis() + 1_000,
        },
        run_id: "run-1".to_string(),
        occurrence_id: None,
        total_ms: 1_500_000,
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
fn block_page_learns_what_blocks_a_site() {
    let mut config = config();
    config.blocked_category_ids = vec!["social-media".to_string()];
    let source = |host: &str, config: &DistractionsConfig| {
        decide_url(host, None, config)
            .block_source()
            .map(|source| serde_json::to_value(source).unwrap())
    };

    assert_eq!(
        source("old.reddit.com", &config),
        Some(serde_json::json!({ "kind": "website" }))
    );
    assert_eq!(
        source("www.instagram.com", &config),
        Some(serde_json::json!({ "kind": "category", "id": "social-media" }))
    );
    assert_eq!(source("music.youtube.com", &config), None);
    assert_eq!(source("example.org", &config), None);

    config.mode = DistractionsMode::Whitelist;
    assert_eq!(
        source("example.org", &config),
        Some(serde_json::json!({ "kind": "not_allowed" }))
    );
    assert_eq!(source("github.com", &config), None);

    assert_eq!(
        serde_json::to_value(HostDecision::CustomCategory("Forums".into()).block_source()).unwrap(),
        serde_json::json!({ "kind": "custom_category", "name": "Forums" })
    );
}

#[test]
fn a_limit_is_named_after_its_category_only_when_the_rules_file_says_so() {
    let rules = |owners: serde_json::Value| {
        serde_json::json!({
            "distractions": {
                "mode": "blacklist",
                "blockedCategories": [],
                "limits": { "enabled": true, "items": [{
                    "id": "streaming-limit",
                    "name": "Streaming",
                    "enabled": true,
                    "minutesPerDay": 90,
                    "minutesPerWeek": 420,
                    "entries": [],
                    "categories": ["streaming"],
                }]},
            },
            "limitOwnerCategories": owners,
        })
    };
    let owner = |owners: serde_json::Value| {
        super::config::parse_rules(&rules(owners))
            .expect("rules with a category limit")
            .limits
            .items[0]
            .owner_category
            .clone()
    };
    assert_eq!(
        owner(serde_json::json!({ "streaming-limit": "streaming" })).as_deref(),
        Some("streaming")
    );
    // An owner that the limit does not count, another limit, and a missing map name nothing.
    assert_eq!(
        owner(serde_json::json!({ "streaming-limit": "gaming" })),
        None
    );
    assert_eq!(owner(serde_json::json!({ "other": "streaming" })), None);
    assert_eq!(owner(serde_json::Value::Null), None);

    let config = super::config::parse_rules(&rules(
        serde_json::json!({ "streaming-limit": "streaming" }),
    ))
    .unwrap();
    let total = |period: &str, limit_seconds: i64, end: &str| super::snapshot::LimitStateItem {
        id: "streaming-limit".to_string(),
        period: period.to_string(),
        window_start_local_date: "2026-05-25".to_string(),
        window_end_local_date: end.to_string(),
        used_seconds: limit_seconds,
        limit_seconds,
        remaining_seconds: 0,
        exhausted: true,
    };
    let limit_state = super::snapshot::LimitState {
        local_date: "2026-05-28".to_string(),
        week_start_local_date: "2026-05-25".to_string(),
        updated_at: super::now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        database_path: "/tmp/ganbaru-vault/ganbaru.sqlite".to_string(),
        configuration_digest: config.limit_configuration_digest.clone(),
        limits: vec![total("week", 25_200, "2026-05-31")],
    };
    let decision = super::rules::decide_url_with_limits(
        "www.netflix.com",
        None,
        &config,
        Some(&limit_state),
        false,
    );
    assert_eq!(
        serde_json::to_value(decision.block_source()).unwrap(),
        serde_json::json!({
            "kind": "limit",
            "name": "Streaming",
            "category": "streaming",
            "period": "week",
            "limitSeconds": 25_200,
            "windowEndLocalDate": "2026-05-31",
        })
    );
}

#[test]
fn exhausted_category_limits_close_every_site_of_the_category_but_exceptions() {
    let rules = serde_json::json!({ "distractions": {
        "mode": "blacklist",
        "blockedCategories": [],
        "customCategoryStacks": [{
            "id": "forums",
            "name": "Forums",
            "enabled": false,
            "hosts": [{ "host": "forum.example", "enabled": true }],
        }],
        "exceptionHosts": [{ "host": "business.instagram.com", "enabled": true }],
        "limits": { "enabled": true, "items": [{
            "id": "social",
            "name": "Social media",
            "enabled": true,
            "minutesPerDay": 60,
            "entries": [],
            "categories": ["social-media", "forums"],
        }]},
    }});
    let config = super::config::parse_rules(&rules).expect("rules with a category limit");
    let limit_state = super::snapshot::LimitState {
        local_date: "2026-05-28".to_string(),
        week_start_local_date: "2026-05-25".to_string(),
        updated_at: super::now_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
        database_path: "/tmp/ganbaru-vault/ganbaru.sqlite".to_string(),
        configuration_digest: config.limit_configuration_digest.clone(),
        limits: vec![super::snapshot::LimitStateItem {
            id: "social".to_string(),
            period: "day".to_string(),
            window_start_local_date: "2026-05-28".to_string(),
            window_end_local_date: "2026-05-28".to_string(),
            used_seconds: 3_600,
            limit_seconds: 3_600,
            remaining_seconds: 0,
            exhausted: true,
        }],
    };
    let blocks = |host: &str| {
        super::rules::decide_url_with_limits(host, None, &config, Some(&limit_state), false)
            .is_blocked()
    };

    assert!(blocks("www.instagram.com"));
    assert!(blocks("forum.example"));
    assert!(!blocks("business.instagram.com"));
    assert!(!blocks("docs.example"));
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
        categories: Vec::new(),
        owner_category: None,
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
    assert_eq!(
        decision.block_source(),
        Some(BlockSource::Limit {
            name: "YouTube".to_string(),
            category: None,
            period: "day",
            limit_seconds: 600,
            window_end_local_date: "2026-05-28".to_string(),
        })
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
        categories: Vec::new(),
        owner_category: None,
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
        ("beta.example.com", "/", "gambling"),
        ("www.essex.ac.uk", "/", "nsfw"),
        ("www.jeuxvideo.com", "/", "nsfw"),
        ("www.peacocktv.com", "/", "nsfw"),
        ("www.adultswim.com", "/", "nsfw"),
        ("www.johnhancock.com", "/", "nsfw"),
        ("www.businessofapps.com", "/", "nsfw"),
        ("www.tennisexpress.com", "/", "nsfw"),
        ("www.goodmorningamerica.com", "/", "gaming"),
        ("passports.example.gov", "/", "sports"),
        ("newsletter.example.com", "/", "news"),
        ("cryptography.io", "/", "trading"),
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
        ("www.bet365.com", "/", "gambling"),
        ("reddit.com", "/r/documentaries/", "nsfw"),
        ("sexy-clips.example", "/", "nsfw"),
        ("reddit.com", "/r/asiansgonewild/", "nsfw"),
        ("www.amazon.com.mx", "/", "shopping"),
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
            "clock": { "status": "paused", "reason": "paused", "remainingMs": 60_000 },
            "runId": "run-1",
            "occurrenceId": null,
            "totalMs": 1_500_000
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
fn ignores_categories_in_whitelist_mode() {
    let mut config = config();
    config.mode = DistractionsMode::Whitelist;
    config.blocked_category_ids = vec!["social-media".to_string()];
    config.allowed_hosts = vec!["reddit.com".to_string()];
    let decision = decide_url("old.reddit.com", None, &config);
    assert!(!decision.is_blocked());
    assert_eq!(
        decision.matched_rule_name().as_deref(),
        Some("whitelist: reddit.com")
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
fn every_message_records_the_music_access_that_it_carries() {
    let root = std::env::temp_dir().join(format!(
        "ganbaru-native-connection-{}-{}",
        std::process::id(),
        super::now_epoch_ms()
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (message, expected) in [
        (
            r#"{"type":"get_state","youtubeAccess":false,"spotifyAccess":true}"#,
            [serde_json::json!(false), serde_json::json!(true)],
        ),
        (
            r#"{"type":"decide_url","host":"example.com","youtubeAccess":true,"spotifyAccess":false}"#,
            [serde_json::json!(true), serde_json::json!(false)],
        ),
        (
            r#"{"type":"get_state"}"#,
            [serde_json::Value::Null, serde_json::Value::Null],
        ),
    ] {
        let request: super::NativeRequest = serde_json::from_str(message).unwrap();
        super::record_extension_connection(Some(&root), &request).unwrap();
        let contents =
            std::fs::read_to_string(root.join(super::EXTENSION_CONNECTION_FILE)).unwrap();
        let record: serde_json::Value = serde_json::from_str(&contents).unwrap();
        assert_eq!(record["youtubeAccess"], expected[0], "{message}");
        assert_eq!(record["spotifyAccess"], expected[1], "{message}");
        assert_eq!(record["lastMessageType"], request.message_type);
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

fn popup_state_after(snapshot: &StateSnapshot, elapsed_ms: i64) -> PopupState {
    let written_at = "2026-05-28T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
    popup_state_at(
        snapshot,
        written_at + chrono::Duration::milliseconds(elapsed_ms),
    )
}

#[test]
fn popup_state_keeps_one_end_for_a_running_phase_across_answers_and_file_writes() {
    let mut running = page_snapshot(Some((BlockingPhase::Focus, None)));
    let state = popup_state_after(&running, 1_500);
    assert_eq!(state.app, AppState::Session);
    assert_eq!(
        state.session,
        Some(SessionState {
            phase: BlockingPhase::Focus,
            clock: PhaseClock::Running {
                ends_at_ms: epoch_ms("2026-05-28T12:01:00Z"),
            },
            total_ms: 1_500_000,
        })
    );
    assert_eq!(popup_state_after(&running, 9_000), state);
    if let Some(runtime) = running.runtime.as_mut() {
        runtime.updated_at = "2026-05-28T12:00:05.638Z".to_string();
    }
    assert_eq!(popup_state_after(&running, 9_000), state);
}

#[test]
fn popup_state_holds_the_time_of_a_paused_phase() {
    let paused = page_snapshot(Some((BlockingPhase::Focus, Some(PauseReason::Manual))));
    let state = popup_state_after(&paused, 1_500);
    assert_eq!(
        state.session.unwrap().clock,
        PhaseClock::Paused {
            reason: PauseReason::Manual,
            remaining_ms: 60_000,
        }
    );
}

#[test]
fn popup_state_tells_a_closed_app_from_an_idle_one_and_a_phase_change() {
    let mut snapshot = page_snapshot(None);
    assert_eq!(popup_state_after(&snapshot, 0).app, AppState::Idle);
    assert_eq!(popup_state_after(&snapshot, 76_000).app, AppState::Closed);
    snapshot.runtime = None;
    assert_eq!(popup_state_after(&snapshot, 0).app, AppState::Closed);

    let mut ended = page_snapshot(Some((BlockingPhase::Focus, None)));
    if let Some(RuntimeAuthority::Active(active)) =
        ended.runtime.as_mut().map(|runtime| &mut runtime.authority)
    {
        active.clock = PhaseClock::Running {
            ends_at_ms: epoch_ms("2026-05-28T12:00:01Z"),
        };
    }
    let state = popup_state_after(&ended, 2_000);
    assert_eq!(state.app, AppState::Changing);
    assert_eq!(state.session, None);

    let mut expired_idle = page_snapshot(None);
    if let Some(runtime) = expired_idle.runtime.as_mut() {
        runtime.valid_until_ms = 0;
    }
    assert_eq!(popup_state_after(&expired_idle, 0).app, AppState::Idle);
}

#[test]
fn popup_state_keeps_showing_the_session_while_blocking_is_turned_off() {
    let mut snapshot = page_snapshot(Some((BlockingPhase::Focus, None)));
    snapshot.config.enabled = false;
    let state = popup_state_after(&snapshot, 0);
    assert_eq!(state.app, AppState::Session);
}

#[test]
fn popup_state_answers_with_the_wire_names_the_popup_reads() {
    let snapshot = page_snapshot(Some((BlockingPhase::ShortBreak, None)));
    let state = popup_state_after(&snapshot, 0);
    assert_eq!(
        serde_json::to_value(&state).unwrap(),
        serde_json::json!({
            "app": "session",
            "session": {
                "phase": "short_break",
                "clock": { "status": "running", "endsAtMs": epoch_ms("2026-05-28T12:01:00Z") },
                "totalMs": 1_500_000
            }
        })
    );
}

/// A break that ended while its run waits for the user to return.
fn waiting_break_snapshot() -> StateSnapshot {
    let mut runtime = runtime_for_phase(BlockingPhase::ShortBreak, None);
    if let RuntimeAuthority::Active(active) = &mut runtime.authority {
        active.clock = PhaseClock::Ended {};
    }
    StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: Some(runtime),
    }
}

#[test]
fn an_ended_phase_that_waits_for_the_user_keeps_its_blocking() {
    let mut snapshot = waiting_break_snapshot();
    let status = super::runtime_status(&snapshot);
    assert_eq!(status.reason, None);
    assert!(should_enforce(&snapshot.config, &status));
    let value = serde_json::to_value(super::response_from_snapshot(&snapshot, &status)).unwrap();
    assert_eq!(value["active"], true);
    assert_eq!(value["paused"], false);
    assert_eq!(value["ended"], true);
    assert_eq!(value["phase"], "short_break");
    assert_eq!(value["remainingSeconds"], 0);

    let popup = popup_state_at(&snapshot, super::now_utc());
    assert_eq!(popup.app, AppState::Session);
    assert_eq!(
        serde_json::to_value(&popup).unwrap()["session"]["clock"],
        serde_json::json!({ "status": "ended" })
    );

    // The rule of the ended phase decides, so open breaks stay open during the wait.
    snapshot.config.blocking.block_during_short_breaks = false;
    assert!(!should_enforce(&snapshot.config, &status));
}
#[test]
fn only_an_answer_to_get_state_names_the_player_endpoint() {
    let snapshot = StateSnapshot {
        config_dir: None,
        vault_path: None,
        config: config(),
        limit_state: None,
        runtime: None,
    };
    let status = super::runtime_status(&snapshot);
    let mut response = super::response_from_snapshot(&snapshot, &status);
    let value = serde_json::to_value(&response).unwrap();
    assert!(value.get("player_endpoint").is_none());
    response.player_endpoint = Some(false);
    let value = serde_json::to_value(&response).unwrap();
    assert_eq!(value["player_endpoint"], false);
}
