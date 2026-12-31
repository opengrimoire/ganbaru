use super::*;
use ganbaru_db::test_support::{migrated_memory_pool, plan_guard};
use serde_json::{Value, json};
use sqlx::SqlitePool;

/// A Friday.
const TODAY: &str = "2026-10-02";
const OWN: &str = "own-device";
const OTHER: &str = "other-device";

fn date(value: &str) -> NaiveDate {
    value.parse().unwrap()
}

/// Rules with a limit over a host and a custom category that overlap, a limit over a phone app,
/// and one blocked source per place.
fn root() -> Value {
    let mut root = crate::config::DistractionsConfig::default()
        .to_root_value()
        .unwrap();
    let rules = &mut root["distractions"];
    let host = |host: &str, enabled: bool| json!({"host": host, "enabled": enabled});
    rules["blockedHosts"] = json!([host("blocked.example", false)]);
    rules["exceptionHosts"] = json!([host("work.blocked.example", true)]);
    rules["allowedHosts"] = json!([host("allowed.example", true)]);
    rules["customCategoryStacks"] = json!([
        {"id": "reading", "name": "Reading", "enabled": false, "apps": [],
         "hosts": [host("video.example.com", true), host("novels.example", true)]},
        {"id": "later", "name": "Later", "enabled": true, "apps": [],
         "hosts": [host("novels.example", true)]}
    ]);
    rules["mobile"]["blockedApps"] = json!([
        {"name": "Blocked phone app", "packageName": "com.blocked.Phone", "enabled": true}
    ]);
    rules["desktop"]["blockedApps"] = json!([
        {"identity": "blocked-game", "name": "Blocked game", "enabled": true,
         "matchNames": ["blockedgame"]}
    ]);
    rules["limits"]["items"] = json!([
        {"id": "video", "name": "Video", "enabled": true, "minutesPerDay": 10,
         "minutesPerWeek": 20, "categories": ["reading"],
         "entries": [{"id": "web", "websiteHost": "example.com", "desktopAppMatchNames": []}]},
        {"id": "phone", "name": "Phone", "enabled": false, "minutesPerWeek": 30,
         "categories": [],
         "entries": [{"id": "app", "mobileAppName": "Chat",
                      "mobileAppPackage": "com.example.chat", "desktopAppMatchNames": []}]}
    ]);
    root
}

struct Vault {
    pool: SqlitePool,
    rows: std::cell::Cell<usize>,
}

impl Vault {
    async fn new() -> Self {
        Self {
            pool: migrated_memory_pool().await,
            rows: std::cell::Cell::new(0),
        }
    }

    fn next_id(&self) -> String {
        self.rows.set(self.rows.get() + 1);
        format!("row-{}", self.rows.get())
    }

    async fn sample(&self, source_type: &str, key: &str, local_date: &str, seconds: i64) {
        sqlx::query(
            "INSERT INTO distractions_usage_samples
                 (id, source_type, source_key, display_name, started_at_ms, elapsed_seconds,
                  local_date, created_at_ms)
             VALUES (?, ?, ?, ?, 1, ?, ?, 1)",
        )
        .bind(self.next_id())
        .bind(source_type)
        .bind(key)
        .bind(format!("Name of {key}"))
        .bind(seconds)
        .bind(local_date)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn total(&self, device: &str, key: &str, local_date: &str, seconds: i64) {
        sqlx::query(
            "INSERT INTO distractions_usage_totals
                 (id, device_id, source_type, source_key, local_date, elapsed_seconds)
             VALUES (?, ?, 'website', ?, ?, ?)",
        )
        .bind(self.next_id())
        .bind(device)
        .bind(key)
        .bind(local_date)
        .bind(seconds)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn block(&self, source_type: &str, key: &str, occurred_at: &str, decision: &str) {
        sqlx::query(
            "INSERT INTO distractions_block_events
                 (id, occurred_at, source_type, source_key, decision, created_at)
             VALUES (?, ?, ?, ?, ?, '2026-10-02T00:00:00.000Z')",
        )
        .bind(self.next_id())
        .bind(occurred_at)
        .bind(source_type)
        .bind(key)
        .bind(decision)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn load(&self, scope: StatisticsScope, range: StatisticsRange) -> DistractionsStatistics {
        self.load_with(&root(), scope, range, "UTC", READ_BOUNDS)
            .await
    }

    async fn load_with(
        &self,
        root: &Value,
        scope: StatisticsScope,
        range: StatisticsRange,
        zone: &str,
        bounds: ReadBounds,
    ) -> DistractionsStatistics {
        self.try_load(root, scope, range, None, zone, bounds)
            .await
            .unwrap()
    }

    async fn load_target(
        &self,
        scope: StatisticsScope,
        range: StatisticsRange,
        target: &str,
    ) -> DistractionsStatistics {
        self.try_load(&root(), scope, range, Some(target), "UTC", READ_BOUNDS)
            .await
            .unwrap()
    }

    async fn try_load(
        &self,
        root: &Value,
        scope: StatisticsScope,
        range: StatisticsRange,
        target: Option<&str>,
        zone: &str,
        bounds: ReadBounds,
    ) -> Result<DistractionsStatistics, String> {
        let rules = SourceRules::from_root(root).unwrap();
        let zone = ganbaru_civil_time::zone(zone).unwrap();
        let request = StatisticsRequest {
            scope,
            range,
            target,
            today: date(TODAY),
            zone: &zone,
            device_id: OWN,
        };
        let mut connection = self.pool.acquire().await.unwrap();
        load_bounded(&mut connection, &rules, &request, bounds).await
    }
}

fn keys(statistics: &DistractionsStatistics) -> Vec<&str> {
    statistics
        .sources
        .iter()
        .map(|source| source.source_key.as_str())
        .collect()
}

#[test]
fn ranges_end_today_and_only_a_retained_previous_period_exists() {
    for (range, buckets, start, previous) in [
        (StatisticsRange::Week, 7, "2026-09-26", Some("2026-09-19")),
        (StatisticsRange::Month, 30, "2026-09-03", Some("2026-08-04")),
        (
            StatisticsRange::Quarter,
            13,
            "2026-07-04",
            Some("2026-04-04"),
        ),
        (StatisticsRange::Year, 52, "2025-10-04", None),
    ] {
        let period = Period::new(range, date(TODAY)).unwrap();
        assert_eq!(period.bucket_count, buckets);
        assert_eq!(period.start, date(start));
        assert_eq!(period.previous_start, previous.map(date));
        assert_eq!(period.days().count(), period.day_count());
        let last = period.day_count() - 1;
        assert_eq!(
            period.locate(date(TODAY)),
            Some(Placement::Range { day: last })
        );
        assert_eq!(period.bucket_of(last), buckets - 1);
        assert_eq!(
            period.locate(period.start),
            Some(Placement::Range { day: 0 })
        );
        assert_eq!(period.locate(date(TODAY).succ_opt().unwrap()), None);
        assert_eq!(
            period.locate(period.start.pred_opt().unwrap()),
            previous.map(|_| Placement::Previous)
        );
        assert_eq!(period.locate(period.first_day().pred_opt().unwrap()), None);
    }
}

#[test]
fn date_chunks_cover_each_day_once_with_the_newest_first() {
    let first = date("2026-01-01");
    let last = date("2026-03-01");
    let chunks = date_chunks(first, last);
    assert_eq!(chunks[0].1, last);
    assert_eq!(chunks.last().unwrap().0, first);
    for pair in chunks.windows(2) {
        assert_eq!(pair[1].1.succ_opt(), Some(pair[0].0));
    }
    assert_eq!(date_chunks(last, last), [(last, last)]);
    assert!(date_chunks(last, first).is_empty());
}

#[tokio::test]
async fn own_samples_and_other_devices_totals_add_up_per_bucket() {
    let vault = Vault::new().await;
    vault.sample("website", "example.com", TODAY, 60).await;
    vault.sample("website", "example.com", TODAY, 30).await;
    vault
        .sample("website", "example.com", "2026-09-26", 5)
        .await;
    vault
        .sample("website", "example.com", "2026-09-25", 7)
        .await;
    vault
        .sample("website", "example.com", "2026-09-19", 8)
        .await;
    vault
        .sample("website", "example.com", "2026-09-18", 900)
        .await;
    vault
        .sample("website", "example.com", "2026-10-03", 900)
        .await;
    vault.total(OWN, "example.com", TODAY, 90).await;
    vault.total(OTHER, "example.com", TODAY, 100).await;

    let week = vault
        .load(StatisticsScope::Websites, StatisticsRange::Week)
        .await;

    assert_eq!(week.buckets.first().unwrap(), "2026-09-26");
    assert_eq!(week.buckets.last().unwrap(), TODAY);
    assert_eq!(week.sources.len(), 1);
    assert_eq!(week.sources[0].seconds, [5, 0, 0, 0, 0, 0, 190]);
    assert_eq!(
        week.sources[0].display_name.as_deref(),
        Some("Name of example.com")
    );
    assert_eq!(week.previous_seconds, Some(15));
    assert_eq!(week.weekday_seconds, [0, 0, 0, 0, 190, 5, 0]);
    assert_eq!(week.tracked_since_local_date.as_deref(), Some("2026-09-18"));
    let devices: Vec<_> = week
        .devices
        .iter()
        .map(|device| {
            (
                device.device_id.as_str(),
                device.this_device,
                device.seconds,
            )
        })
        .collect();
    assert_eq!(devices, [(OTHER, false, 100), (OWN, true, 95)]);

    let year = vault
        .load(StatisticsScope::Websites, StatisticsRange::Year)
        .await;
    assert_eq!(year.previous_seconds, None);
    assert_eq!(year.blocks.previous_total, None);
    assert_eq!(year.buckets.len(), 52);
    assert_eq!(year.bucket_days, 7);
    assert_eq!(year.sources[0].seconds[49..], [900, 15, 195]);
}

#[tokio::test]
async fn an_impossible_date_is_neither_counted_nor_the_start_of_tracking() {
    let vault = Vault::new().await;
    vault
        .sample("website", "example.com", "2026-09-31", 50)
        .await;
    vault.sample("website", "example.com", TODAY, 10).await;
    let month = vault
        .load(StatisticsScope::Limits, StatisticsRange::Month)
        .await;
    assert_eq!(month.sources[0].seconds.iter().sum::<i64>(), 10);
    assert_eq!(month.tracked_since_local_date.as_deref(), Some(TODAY));
}

#[tokio::test]
async fn each_scope_returns_only_sources_that_a_rule_names() {
    let vault = Vault::new().await;
    for (seconds, key) in [
        (90, "sub.blocked.example"),
        (80, "work.blocked.example"),
        (70, "allowed.example"),
        (60, "private.example"),
        (50, "video.example.com"),
        (40, "novels.example"),
    ] {
        vault.sample("website", key, TODAY, seconds).await;
    }
    for (seconds, key) in [
        (30, "com.example.chat"),
        (20, "com.blocked.phone"),
        (10, "com.private.app"),
    ] {
        vault.sample("mobile-app", key, TODAY, seconds).await;
    }
    vault.sample("desktop-app", "blockedgame", TODAY, 5).await;
    vault.sample("desktop-app", "privatetool", TODAY, 4).await;

    let week = StatisticsRange::Week;
    let websites = vault.load(StatisticsScope::Websites, week).await;
    assert_eq!(
        keys(&websites),
        ["sub.blocked.example", "video.example.com", "novels.example"]
    );
    assert_eq!(
        keys(&vault.load(StatisticsScope::MobileApps, week).await),
        ["com.example.chat", "com.blocked.phone"]
    );
    assert_eq!(
        keys(&vault.load(StatisticsScope::DesktopApps, week).await),
        ["blockedgame"]
    );
    assert_eq!(
        keys(&vault.load(StatisticsScope::Limits, week).await),
        ["video.example.com", "novels.example", "com.example.chat"]
    );
    assert_eq!(websites.sources[0].category, None);
    assert_eq!(websites.sources[2].category.as_deref(), Some("reading"));
    assert!(websites.limits.is_empty());
    assert!(
        !serde_json::to_string(&websites)
            .unwrap()
            .contains("private")
    );

    let mut allow_list = root();
    allow_list["distractions"]["mode"] = "whitelist".into();
    let websites = vault
        .load_with(
            &allow_list,
            StatisticsScope::Websites,
            week,
            "UTC",
            READ_BOUNDS,
        )
        .await;
    assert_eq!(keys(&websites), ["video.example.com", "novels.example"]);
}

#[tokio::test]
async fn a_built_in_category_is_named_before_a_custom_one() {
    let vault = Vault::new().await;
    vault.sample("website", "youtube.com", TODAY, 10).await;
    let mut rules = root();
    rules["distractions"]["customCategoryStacks"][0]["hosts"] =
        json!([{"host": "youtube.com", "enabled": true}]);
    let statistics = vault
        .load_with(
            &rules,
            StatisticsScope::Websites,
            StatisticsRange::Week,
            "UTC",
            READ_BOUNDS,
        )
        .await;
    let category = statistics.sources[0].category.as_deref().unwrap();
    assert!(
        built_in_ids().contains(&category),
        "{category} is not built in"
    );
}

fn built_in_ids() -> Vec<&'static str> {
    crate::config::built_in_categories()
        .iter()
        .map(|category| category.id.as_str())
        .collect()
}

#[tokio::test]
async fn a_limit_counts_a_source_once_and_reports_days_over_its_daily_time() {
    let vault = Vault::new().await;
    // An entry and a category of the limit both match this host.
    vault
        .sample("website", "video.example.com", TODAY, 601)
        .await;
    vault
        .sample("website", "example.com", "2026-10-01", 600)
        .await;
    vault
        .sample("website", "example.com", "2026-09-30", 400)
        .await;
    vault
        .total(OTHER, "novels.example", "2026-09-30", 300)
        .await;

    let week = vault
        .load(StatisticsScope::Limits, StatisticsRange::Week)
        .await;
    assert_eq!(week.limits.len(), 2);
    assert_eq!(week.limits[0].id, "video");
    assert_eq!(week.limits[0].seconds, [0, 0, 0, 0, 700, 600, 601]);
    assert_eq!(week.limits[0].days_over_daily_limit, Some(2));
    assert_eq!(week.limits[1].id, "phone");
    assert!(!week.limits[1].enabled);
    assert_eq!(week.limits[1].seconds, [0; 7]);
    assert_eq!(week.limits[1].days_over_daily_limit, None);

    let quarter = vault
        .load(StatisticsScope::Limits, StatisticsRange::Quarter)
        .await;
    assert_eq!(quarter.limits[0].seconds[12], 1_901);
    assert_eq!(quarter.limits[0].days_over_daily_limit, Some(2));

    let mut without_limits = root();
    without_limits["distractions"]["limits"]["items"] = json!([]);
    let removed = vault
        .load_with(
            &without_limits,
            StatisticsScope::Limits,
            StatisticsRange::Week,
            "UTC",
            READ_BOUNDS,
        )
        .await;
    assert!(removed.sources.is_empty() && removed.limits.is_empty());
    assert_eq!(
        removed.tracked_since_local_date.as_deref(),
        Some("2026-09-30")
    );
}

#[tokio::test]
async fn sources_past_the_cap_are_summed() {
    let vault = Vault::new().await;
    let extra = 3;
    for index in 0..MAX_STATISTICS_SOURCES + extra {
        vault
            .sample("website", &format!("h{index:03}.example.com"), TODAY, 10)
            .await;
    }
    vault
        .sample("website", "example.com", "2026-09-20", 10)
        .await;
    let week = vault
        .load(StatisticsScope::Limits, StatisticsRange::Week)
        .await;
    assert_eq!(week.sources.len(), MAX_STATISTICS_SOURCES);
    assert_eq!(week.sources[0].source_key, "h000.example.com");
    assert_eq!(week.other_seconds, [0, 0, 0, 0, 0, 0, 10 * extra as i64]);
    assert!(!week.truncated);
}

#[tokio::test]
async fn weekday_days_start_when_tracking_does() {
    let vault = Vault::new().await;
    let empty = vault
        .load(StatisticsScope::Websites, StatisticsRange::Month)
        .await;
    assert_eq!(empty.tracked_since_local_date, None);
    assert_eq!(empty.weekday_days, [0; 7]);
    assert!(empty.devices.is_empty() && empty.sources.is_empty());

    // An unlisted host starts tracking without being returned.
    vault
        .sample("website", "private.example", "2026-09-24", 10)
        .await;
    vault
        .sample("mobile-app", "com.private.app", "2026-09-01", 10)
        .await;
    let month = vault
        .load(StatisticsScope::Websites, StatisticsRange::Month)
        .await;
    assert_eq!(
        month.tracked_since_local_date.as_deref(),
        Some("2026-09-24")
    );
    assert_eq!(month.weekday_days, [1, 1, 1, 2, 2, 1, 1]);
    assert!(month.sources.is_empty());
    let all = vault
        .load(StatisticsScope::Limits, StatisticsRange::Month)
        .await;
    assert_eq!(all.tracked_since_local_date.as_deref(), Some("2026-09-01"));
    assert_eq!(all.weekday_days.iter().sum::<u64>(), 30);
}

#[tokio::test]
async fn usage_past_the_row_bound_is_reported_and_the_newest_own_days_stay() {
    let vault = Vault::new().await;
    vault.sample("website", "example.com", TODAY, 10).await;
    vault
        .sample("website", "example.com", "2026-10-01", 10)
        .await;
    vault.total(OTHER, "example.com", TODAY, 10).await;
    for (usage_rows, seconds, truncated) in [(3, 30, false), (2, 20, true)] {
        let week = vault
            .load_with(
                &root(),
                StatisticsScope::Websites,
                StatisticsRange::Week,
                "UTC",
                ReadBounds {
                    usage_rows,
                    ..READ_BOUNDS
                },
            )
            .await;
        assert_eq!(week.sources[0].seconds.iter().sum::<i64>(), seconds);
        assert_eq!(week.truncated, truncated);
        assert!(!week.blocks.truncated);
    }
}

#[tokio::test]
async fn blocks_fall_on_the_local_day_and_hour() {
    let vault = Vault::new().await;
    // 23:30 on Thursday in Mexico City, already Friday in UTC.
    vault
        .block(
            "browser",
            "blocked.example",
            "2026-10-02T05:30:00.000Z",
            "blocked",
        )
        .await;
    // Local Saturday, after the range.
    vault
        .block(
            "browser",
            "blocked.example",
            "2026-10-03T06:00:00.000Z",
            "blocked",
        )
        .await;
    // The last local minute of the previous period.
    vault
        .block(
            "browser",
            "blocked.example",
            "2026-09-26T05:59:00.000Z",
            "blocked",
        )
        .await;
    let week = vault
        .load_with(
            &root(),
            StatisticsScope::Websites,
            StatisticsRange::Week,
            "America/Mexico_City",
            READ_BOUNDS,
        )
        .await;
    assert_eq!(week.blocks.buckets[5].blocked, 1);
    assert_eq!(week.blocks.hours.len(), 168);
    assert_eq!(week.blocks.hours[3 * 24 + 23], 1);
    assert_eq!(week.blocks.hours.iter().sum::<u64>(), 1);
    assert_eq!(week.blocks.previous_total, Some(1));
}

#[tokio::test]
async fn block_scopes_count_their_own_places_and_decisions() {
    let vault = Vault::new().await;
    let at = "2026-10-02T12:00:00.000Z";
    for (source_type, key, decision) in [
        ("browser", "unlisted.example", "blocked"),
        ("browser", "novels.example", "limit_exhausted"),
        ("browser", "novels.example", "temporary_allowed"),
        ("browser", "novels.example", "false_positive_reported"),
        ("mobile_app", "com.Example.Chat", "blocked"),
        ("mobile_app", "com.example.chat", "limit_exhausted"),
        ("desktop_app", "oldgame", "blocked"),
    ] {
        vault.block(source_type, key, at, decision).await;
    }
    let week = StatisticsRange::Week;
    let counts = |blocked, limit_reached, allowed| BlockCounts {
        blocked,
        limit_reached,
        allowed,
    };
    let sources = |statistics: &DistractionsStatistics| -> Vec<(String, u64)> {
        statistics
            .blocks
            .sources
            .iter()
            .map(|source| (source.source_key.clone(), source.count))
            .collect()
    };

    let websites = vault.load(StatisticsScope::Websites, week).await;
    assert_eq!(websites.blocks.buckets[6], counts(1, 1, 1));
    assert_eq!(
        sources(&websites),
        [("novels.example".into(), 1), ("unlisted.example".into(), 1)]
    );
    let phone = vault.load(StatisticsScope::MobileApps, week).await;
    assert_eq!(phone.blocks.buckets[6], counts(1, 1, 0));
    assert_eq!(sources(&phone), [("com.example.chat".into(), 2)]);
    let desktop = vault.load(StatisticsScope::DesktopApps, week).await;
    assert_eq!(desktop.blocks.buckets[6], counts(1, 0, 0));
    let limits = vault.load(StatisticsScope::Limits, week).await;
    assert_eq!(limits.blocks.buckets[6], counts(0, 2, 0));
}

#[tokio::test]
async fn a_website_target_takes_only_its_host_and_subdomains() {
    let vault = Vault::new().await;
    for (key, local_date, seconds) in [
        ("blocked.example", TODAY, 10),
        ("sub.blocked.example", TODAY, 20),
        ("work.blocked.example", TODAY, 900),
        ("notblocked.example", TODAY, 900),
        ("other.example", TODAY, 900),
        ("novels.example", TODAY, 900),
        ("blocked.example", "2026-09-20", 5),
        ("novels.example", "2026-01-05", 900),
    ] {
        vault.sample("website", key, local_date, seconds).await;
    }
    vault
        .total(OTHER, "sub.blocked.example", "2026-03-01", 7)
        .await;
    vault.total(OTHER, "blocked.example", TODAY, 40).await;
    vault
        .total("third-device", "novels.example", TODAY, 1)
        .await;
    let mut rules = root();
    rules["distractions"]["blockedHosts"] = json!([
        {"host": "blocked.example", "enabled": false},
        {"host": "other.example", "enabled": true}
    ]);
    for mode in ["blacklist", "whitelist"] {
        rules["distractions"]["mode"] = mode.into();
        let week = vault
            .try_load(
                &rules,
                StatisticsScope::Websites,
                StatisticsRange::Week,
                Some("blocked.example"),
                "UTC",
                READ_BOUNDS,
            )
            .await
            .unwrap();
        assert_eq!(keys(&week), ["blocked.example", "sub.blocked.example"]);
        assert_eq!(week.sources[0].seconds[6], 50);
        assert_eq!(week.previous_seconds, Some(5));
        assert_eq!(week.weekday_seconds, [0, 0, 0, 0, 70, 0, 0]);
        assert_eq!(week.devices.len(), 2);
        assert_eq!(week.tracked_since_local_date.as_deref(), Some("2026-03-01"));
        assert!(week.limits.is_empty() && !week.truncated);
    }
}

#[tokio::test]
async fn tracking_of_a_target_starts_with_its_first_usage() {
    let vault = Vault::new().await;
    vault
        .sample("website", "novels.example", "2026-01-05", 10)
        .await;
    vault
        .sample("website", "blocked.example", "2026-09-30", 10)
        .await;
    let week = StatisticsRange::Week;
    let statistics = vault
        .load_target(StatisticsScope::Websites, week, "blocked.example")
        .await;
    assert_eq!(
        statistics.tracked_since_local_date.as_deref(),
        Some("2026-09-30")
    );
    assert_eq!(statistics.weekday_days, [0, 0, 1, 1, 1, 0, 0]);

    // More rows before the period than the bound visits, all in one span of dates.
    for _ in 0..2 {
        vault
            .sample("website", "novels.example", "2026-01-06", 10)
            .await;
    }
    let bounded = vault
        .try_load(
            &root(),
            StatisticsScope::Websites,
            week,
            Some("blocked.example"),
            "UTC",
            ReadBounds {
                usage_rows: 2,
                ..READ_BOUNDS
            },
        )
        .await
        .unwrap();
    assert!(bounded.truncated);
    assert_eq!(
        bounded.tracked_since_local_date.as_deref(),
        Some("2026-09-30")
    );
}

#[tokio::test]
async fn an_app_target_takes_what_its_rule_matches() {
    let vault = Vault::new().await;
    for (source_type, key) in [
        ("mobile-app", "com.blocked.phone"),
        ("mobile-app", "com.example.chat"),
        ("desktop-app", "blockedgame"),
        ("desktop-app", "blocked game"),
        ("desktop-app", "blocked-game"),
        ("desktop-app", "privatetool"),
    ] {
        vault.sample(source_type, key, TODAY, 10).await;
    }
    let week = StatisticsRange::Week;
    let phone = vault
        .load_target(StatisticsScope::MobileApps, week, "COM.Blocked.phone")
        .await;
    assert_eq!(keys(&phone), ["com.blocked.phone"]);
    let mut rules = root();
    rules["distractions"]["desktop"]["blockedApps"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"identity": "tool", "name": "privatetool", "enabled": true,
                     "matchNames": []}),
        );
    let desktop = vault
        .try_load(
            &rules,
            StatisticsScope::DesktopApps,
            week,
            Some("blocked-game"),
            "UTC",
            READ_BOUNDS,
        )
        .await
        .unwrap();
    let mut names = keys(&desktop);
    names.sort_unstable();
    assert_eq!(names, ["blocked game", "blockedgame"]);
}

#[tokio::test]
async fn a_target_that_its_list_does_not_name_covers_nothing() {
    let vault = Vault::new().await;
    let at = "2026-10-02T12:00:00.000Z";
    vault.sample("website", "private.example", TODAY, 10).await;
    vault
        .sample("website", "sub.blocked.example", TODAY, 10)
        .await;
    vault
        .sample("mobile-app", "com.example.chat", TODAY, 10)
        .await;
    vault.sample("desktop-app", "blockedgame", TODAY, 10).await;
    vault
        .block("browser", "private.example", at, "blocked")
        .await;
    vault
        .block("browser", "sub.blocked.example", at, "blocked")
        .await;
    for (scope, target) in [
        (StatisticsScope::Websites, "private.example"),
        // The rule is about the host above this one.
        (StatisticsScope::Websites, "sub.blocked.example"),
        (StatisticsScope::Websites, "video.example.com"),
        (StatisticsScope::Websites, ""),
        (StatisticsScope::MobileApps, "com.example.chat"),
        // The match name of a rule is not its identity.
        (StatisticsScope::DesktopApps, "blockedgame"),
    ] {
        let statistics = vault
            .load_target(scope, StatisticsRange::Week, target)
            .await;
        assert!(statistics.sources.is_empty(), "{target}");
        assert!(statistics.devices.is_empty());
        assert_eq!(statistics.other_seconds, [0; 7]);
        assert_eq!(statistics.previous_seconds, Some(0));
        assert_eq!(statistics.tracked_since_local_date, None);
        assert_eq!(statistics.weekday_days, [0; 7]);
        assert!(statistics.blocks.sources.is_empty());
        assert_eq!(statistics.blocks.previous_total, Some(0));
        assert!(
            statistics
                .blocks
                .buckets
                .iter()
                .all(|counts| *counts == BlockCounts::default())
        );
    }
}

#[tokio::test]
async fn a_target_needs_a_place_scope_and_a_bounded_length() {
    let vault = Vault::new().await;
    let long = "a".repeat(crate::limits::MAX_SOURCE_KEY_BYTES + 1);
    for (scope, target, accepted) in [
        (StatisticsScope::Limits, "blocked.example", false),
        (StatisticsScope::Websites, long.as_str(), false),
        (StatisticsScope::Websites, &long[1..], true),
    ] {
        let result = vault
            .try_load(
                &root(),
                scope,
                StatisticsRange::Week,
                Some(target),
                "UTC",
                READ_BOUNDS,
            )
            .await;
        assert_eq!(result.is_ok(), accepted);
    }
}

#[tokio::test]
async fn blocks_of_a_target_leave_every_other_source_out() {
    let vault = Vault::new().await;
    let at = "2026-10-02T12:00:00.000Z";
    for (source_type, key, occurred_at, decision) in [
        ("browser", "blocked.example", at, "blocked"),
        ("browser", "sub.blocked.example", at, "limit_exhausted"),
        ("browser", "blocked.example", at, "temporary_allowed"),
        ("browser", "novels.example", at, "blocked"),
        ("browser", "novels.example", at, "temporary_allowed"),
        (
            "browser",
            "blocked.example",
            "2026-09-24T12:00:00.000Z",
            "blocked",
        ),
        (
            "browser",
            "novels.example",
            "2026-09-24T12:00:00.000Z",
            "blocked",
        ),
        ("mobile_app", "com.Blocked.Phone", at, "blocked"),
        ("mobile_app", "com.example.chat", at, "blocked"),
        ("desktop_app", "blockedgame", at, "blocked"),
        ("desktop_app", "othergame", at, "blocked"),
    ] {
        vault.block(source_type, key, occurred_at, decision).await;
    }
    let week = StatisticsRange::Week;
    let websites = vault
        .load_target(StatisticsScope::Websites, week, "blocked.example")
        .await
        .blocks;
    assert_eq!(
        websites.buckets[6],
        BlockCounts {
            blocked: 1,
            limit_reached: 1,
            allowed: 1
        }
    );
    assert_eq!(websites.previous_total, Some(1));
    assert_eq!(websites.hours.iter().sum::<u64>(), 2);
    let names: Vec<_> = websites
        .sources
        .iter()
        .map(|source| source.source_key.as_str())
        .collect();
    assert_eq!(names, ["blocked.example", "sub.blocked.example"]);
    for (scope, target, key) in [
        (
            StatisticsScope::MobileApps,
            "com.blocked.phone",
            "com.blocked.phone",
        ),
        (StatisticsScope::DesktopApps, "blocked-game", "blockedgame"),
    ] {
        let blocks = vault.load_target(scope, week, target).await.blocks;
        assert_eq!(blocks.sources.len(), 1);
        assert_eq!(blocks.sources[0].source_key, key);
        assert_eq!(blocks.buckets[6].blocked, 1);
    }
}

#[tokio::test]
async fn block_lists_and_reads_are_bounded_with_the_newest_first() {
    let vault = Vault::new().await;
    for index in 0..MAX_BLOCK_SOURCES + 1 {
        vault
            .block(
                "browser",
                &format!("h{index:02}.example"),
                "2026-10-01T12:00:00.000Z",
                "blocked",
            )
            .await;
    }
    vault
        .block(
            "browser",
            "newest.example",
            "2026-10-02T12:00:00.000Z",
            "blocked",
        )
        .await;
    let week = vault
        .load(StatisticsScope::Websites, StatisticsRange::Week)
        .await;
    assert_eq!(week.blocks.sources.len(), MAX_BLOCK_SOURCES);
    assert!(!week.blocks.truncated);
    let bounded = vault
        .load_with(
            &root(),
            StatisticsScope::Websites,
            StatisticsRange::Week,
            "UTC",
            ReadBounds {
                block_events: 1,
                ..READ_BOUNDS
            },
        )
        .await;
    assert!(bounded.blocks.truncated);
    assert_eq!(bounded.blocks.sources.len(), 1);
    assert_eq!(bounded.blocks.sources[0].source_key, "newest.example");
    assert!(!bounded.truncated);
}

#[test]
fn spellings_of_a_source_share_one_classification() {
    let rules = SourceRules::from_root(&root()).unwrap();
    let mut classifier = rules.classifier(StatisticsScope::Limits, None).unwrap();
    let first = classifier.include(SourceType::MobileApp, "COM.Example.Chat");
    assert_eq!(first, Some(0));
    assert_eq!(
        classifier.include(SourceType::MobileApp, "com.example.chat"),
        first
    );
    assert_eq!(
        classifier.include(SourceType::DesktopApp, "com.example.chat"),
        None
    );
    assert_eq!(classifier.sources().len(), 1);
    assert_eq!(classifier.sources()[0].key, "com.example.chat");
}

#[tokio::test]
async fn devices_carry_their_enrolled_label() {
    let vault = Vault::new().await;
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, created_at_ms)
         VALUES (zeroblob(16), 'vault', 1)",
    )
    .execute(&vault.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sync_devices
             (space_id, device_id, device_key, tls_fingerprint, label, kind, role,
              enrolled_revision)
         VALUES (zeroblob(16), ?, zeroblob(32), zeroblob(32), 'Phone', 'mobile', 'member', 1)",
    )
    .bind(OTHER)
    .execute(&vault.pool)
    .await
    .unwrap();
    vault.total(OTHER, "example.com", TODAY, 20).await;
    vault.sample("website", "example.com", TODAY, 10).await;
    let week = vault
        .load(StatisticsScope::Websites, StatisticsRange::Week)
        .await;
    assert_eq!(week.devices[0].label.as_deref(), Some("Phone"));
    assert_eq!(week.devices[1].label, None);
}

#[tokio::test]
async fn reads_follow_the_date_indexes() {
    let pool = migrated_memory_pool().await;
    plan_guard::clear_statistics(&pool).await.unwrap();
    for (sql, index) in [
        (
            usage_read::own_samples_sql(),
            "idx_distractions_usage_samples_date_source",
        ),
        (
            usage_read::first_sample_sql(),
            "idx_distractions_usage_samples_date_source",
        ),
        (
            usage_read::other_totals_sql(),
            "idx_distractions_usage_totals_date_device",
        ),
        (
            usage_read::first_total_sql(),
            "idx_distractions_usage_totals_date_device",
        ),
        (
            blocks::BLOCK_EVENTS_SQL.to_owned(),
            "idx_distractions_block_events_occurred",
        ),
    ] {
        let plan: Vec<String> = plan_guard::explain(&pool, &sql)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.detail)
            .collect();
        assert!(
            plan.iter()
                .any(|step| step.starts_with("SEARCH") && step.contains(index)),
            "{index} is not searched: {plan:?}"
        );
        // Only the grouping of one bounded span of samples may sort.
        assert!(
            sql.contains("GROUP BY") || plan.iter().all(|step| !step.contains("ORDER BY")),
            "the index does not give the order: {plan:?}"
        );
    }
}

#[test]
fn the_wire_names_are_the_contract() {
    for (scope, name) in [
        (StatisticsScope::Limits, "limits"),
        (StatisticsScope::Websites, "websites"),
        (StatisticsScope::MobileApps, "mobile-apps"),
        (StatisticsScope::DesktopApps, "desktop-apps"),
    ] {
        assert_eq!(serde_json::to_value(scope).unwrap(), name);
        assert_eq!(
            serde_json::from_value::<StatisticsScope>(name.into()).unwrap(),
            scope
        );
    }
    assert!(serde_json::from_value::<StatisticsScope>("categories".into()).is_err());
    for source_type in [
        SourceType::Website,
        SourceType::DesktopApp,
        SourceType::MobileApp,
    ] {
        assert_eq!(
            serde_json::to_value(source_type).unwrap(),
            source_type.as_usage()
        );
    }
    let limit = LimitSeries {
        id: "limit".into(),
        name: "Limit".into(),
        enabled: true,
        minutes_per_day: None,
        minutes_per_week: Some(5),
        seconds: vec![1],
        days_over_daily_limit: None,
    };
    assert_eq!(
        serde_json::to_value(limit).unwrap(),
        json!({"id": "limit", "name": "Limit", "enabled": true, "minutesPerDay": null,
               "minutesPerWeek": 5, "seconds": [1], "daysOverDailyLimit": null})
    );
}

#[tokio::test]
async fn the_response_has_every_contract_field() {
    let vault = Vault::new().await;
    let value = serde_json::to_value(
        vault
            .load(StatisticsScope::Limits, StatisticsRange::Year)
            .await,
    )
    .unwrap();
    let names = |value: &Value| -> Vec<String> {
        let mut names: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        names.sort();
        names
    };
    assert_eq!(
        names(&value),
        [
            "blocks",
            "bucketDays",
            "buckets",
            "devices",
            "limits",
            "localDate",
            "otherSeconds",
            "previousSeconds",
            "range",
            "scope",
            "sources",
            "trackedSinceLocalDate",
            "truncated",
            "weekdayDays",
            "weekdaySeconds"
        ]
    );
    assert_eq!(
        names(&value["blocks"]),
        ["buckets", "hours", "previousTotal", "sources", "truncated"]
    );
    assert_eq!(
        value["blocks"]["buckets"][0],
        json!({"blocked": 0, "limitReached": 0, "allowed": 0})
    );
}
