//! No-click start of measured release app runs.
//!
//! The app run script (`apps/client/scripts/validation/app-run.mjs`) launches the release binary
//! in a throwaway home with a measurement vault and needs the app to walk its views without a
//! click. Three gates must all hold before the frontend driver runs, so a normal launch can never
//! start one:
//!
//! - The process was started with [`APP_RUN_ENV`] set to a token. Only then does the builder add
//!   the marker plugin whose init script tells the frontend to load the driver at all.
//! - A one-shot request file in the app config directory names the same token, the current
//!   [`APP_RUN_HARNESS_VERSION`], and a creation time within [`REQUEST_TTL_MS`]. Claiming deletes
//!   it first, whatever the outcome, so a relaunched child that inherits the environment finds
//!   nothing to claim.
//! - The active vault and the request both name [`MEASUREMENT_VAULT_ID`], the id seeded
//!   measurement vaults carry, so a run never drives a user vault. An in-app benchmark run with
//!   persisted state is refused too, so the two harnesses never share a launch.
//!
//! An app run never selects the benchmark database and never writes fixtures: the driver only
//! makes the store calls a click or shortcut makes, and reports phase marks through
//! [`benchmark_app_run_report`], which writes one size-capped JSON file the script polls.

use ganbaru_atomic_files::{FileAccess, FinalSymlink};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tauri::Manager;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};

/// Environment variable whose token asks this process to accept an app run request.
pub(crate) const APP_RUN_ENV: &str = "GANBARU_BENCHMARK_APP_RUN";

/// Version of the request and report shapes the app run script and this module agree on.
pub(crate) const APP_RUN_HARNESS_VERSION: u32 = 4;

/// Vault id every measurement vault carries; the seeded vault builder writes the same id.
pub(crate) const MEASUREMENT_VAULT_ID: &str = "vault-seeded-measurement";

/// Longest time between writing a request and claiming it. A release launch on a slow machine
/// reaches the claim within seconds; a request older than this is stale.
const REQUEST_TTL_MS: u64 = 10 * 60 * 1000;

/// Clock skew allowed for a request stamped slightly after the claim.
const REQUEST_FUTURE_SKEW_MS: u64 = 60 * 1000;

/// Request file name in the app config directory.
const REQUEST_FILE: &str = "benchmark-app-run-request.json";

/// Report file name in the app config directory.
const REPORT_FILE: &str = "benchmark-app-run-report.json";

/// In-app benchmark state file name, refused while it exists.
const BENCHMARK_STATE_FILE: &str = "benchmark-state.json";

/// Largest request read, far above the few fields it carries.
const REQUEST_MAX_BYTES: u64 = 64 * 1024;

/// Largest report written, far above the phase marks a tour records.
const REPORT_MAX_BYTES: usize = 1024 * 1024;

/// Token length bounds; the script writes 32 hexadecimal characters.
const TOKEN_MIN_LEN: usize = 16;
const TOKEN_MAX_LEN: usize = 128;

/// Longest wait any plan field may ask for, so a malformed plan cannot park the app for hours.
const PLAN_MAX_WAIT_MS: u64 = 10 * 60 * 1000;

/// Most held week steps a plan may ask for.
const PLAN_MAX_WEEK_STEPS: u32 = 10_000;

/// Most rounds of use, and most projects, pages, or channels per round, a plan may ask for.
const PLAN_MAX_REPEATS: u32 = 1_000;

/// Global the marker plugin defines for the frontend.
const MARKER_SCRIPT: &str = "window.__GANBARU_BENCHMARK_APP_RUN__ = true;";

/// Token of the run this process claimed, set once.
static CLAIMED_TOKEN: OnceLock<String> = OnceLock::new();

/// Waits and step counts the driver follows, chosen by the script.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AppRunPlan {
    /// How long the driver stays still after each sampled phase mark, so the script can sample.
    pub sample_hold_ms: u64,
    /// How long the driver waits after opening each view or panel of the tour.
    pub tour_step_ms: u64,
    /// Week steps of the held Calendar navigation.
    pub calendar_week_steps: u32,
    /// How long the driver waits after the held navigation before the kept memory sample.
    pub calendar_settle_ms: u64,
    /// How many projects, Notes pages, and Chat channels each round opens, when there are that many.
    pub visited_items: u32,
    /// How often the driver repeats the whole round of use.
    pub rounds: u32,
    /// How long the driver waits after each round before its memory sample, when it repeats.
    pub round_settle_ms: u64,
}

impl AppRunPlan {
    fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("sampleHoldMs", self.sample_hold_ms),
            ("tourStepMs", self.tour_step_ms),
            ("calendarSettleMs", self.calendar_settle_ms),
            ("roundSettleMs", self.round_settle_ms),
        ] {
            if value > PLAN_MAX_WAIT_MS {
                return Err(format!(
                    "app run plan {name} is {value} ms, above {PLAN_MAX_WAIT_MS} ms"
                ));
            }
        }
        if self.calendar_week_steps > PLAN_MAX_WEEK_STEPS {
            return Err(format!(
                "app run plan asks for {} week steps, above {PLAN_MAX_WEEK_STEPS}",
                self.calendar_week_steps
            ));
        }
        for (name, value) in [
            ("visitedItems", self.visited_items),
            ("rounds", self.rounds),
        ] {
            if value > PLAN_MAX_REPEATS {
                return Err(format!(
                    "app run plan {name} is {value}, above {PLAN_MAX_REPEATS}"
                ));
            }
        }
        if self.rounds == 0 {
            return Err("app run plan asks for no round".to_string());
        }
        Ok(())
    }
}

/// One-shot request the script writes before launching the app.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AppRunRequest {
    harness_version: u32,
    token: String,
    vault_id: String,
    created_at_ms: u64,
    plan: AppRunPlan,
}

/// Report file contents: the claimed token and the driver's latest report.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppRunReportFile<'a> {
    harness_version: u32,
    token: &'a str,
    report: serde_json::Value,
}

/// Adds the marker plugin to `builder` when this process was started with [`APP_RUN_ENV`], and
/// returns `builder` unchanged otherwise, so a normal launch registers nothing.
pub(crate) fn with_request_marker<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
) -> tauri::Builder<R> {
    if env_token().is_some() {
        builder.plugin(marker_plugin())
    } else {
        builder
    }
}

fn marker_plugin<R: tauri::Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("benchmark-app-run")
        .js_init_script(MARKER_SCRIPT)
        .build()
}

/// The token of [`APP_RUN_ENV`], or `None` when it is unset, empty, or not Unicode.
fn env_token() -> Option<String> {
    std::env::var(APP_RUN_ENV)
        .ok()
        .filter(|token| !token.is_empty())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn config_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

/// Claims the app run request of this process and returns its plan. Refuses unless every gate in
/// the module documentation holds; a refused or accepted request file is deleted either way.
#[tauri::command]
pub(crate) fn benchmark_app_run_claim(app: tauri::AppHandle) -> Result<AppRunPlan, String> {
    let token = env_token();
    let (token, plan) = claim_in(&config_dir(&app)?, token.as_deref(), now_ms())?;
    CLAIMED_TOKEN
        .set(token)
        .map_err(|_| "this process already claimed an app run".to_string())?;
    Ok(plan)
}

/// Writes the driver's latest report, a JSON value, for the script to read. Refused unless this
/// process claimed an app run.
#[tauri::command]
pub(crate) fn benchmark_app_run_report(
    app: tauri::AppHandle,
    report: String,
) -> Result<(), String> {
    write_report_in(
        &config_dir(&app)?,
        CLAIMED_TOKEN.get().map(String::as_str),
        &report,
    )
}

/// Validates and consumes the request in `config_dir` for a process started with `env_token`
/// at `now_ms`, returning the claimed token and plan.
fn claim_in(
    config_dir: &Path,
    env_token: Option<&str>,
    now_ms: u64,
) -> Result<(String, AppRunPlan), String> {
    let Some(env_token) = env_token else {
        return Err(format!("app runs need {APP_RUN_ENV} at launch"));
    };
    let request = take_request(&config_dir.join(REQUEST_FILE))?;
    check_request(&request, env_token, now_ms)?;
    if config_dir.join(BENCHMARK_STATE_FILE).exists() {
        return Err("an in-app benchmark run holds persisted state".to_string());
    }
    let active = ganbaru_vault::active_vault_id_in(config_dir)?;
    if active != MEASUREMENT_VAULT_ID {
        return Err("the active vault is not a measurement vault".to_string());
    }
    Ok((request.token, request.plan))
}

/// Reads and deletes the request at `path`. The file is gone before it is parsed, so a refused
/// request cannot be retried by a later launch.
fn take_request(path: &Path) -> Result<AppRunRequest, String> {
    let bytes = match ganbaru_atomic_files::read_regular_file_capped(
        path,
        REQUEST_MAX_BYTES,
        FinalSymlink::Refuse,
    ) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("no app run request".to_string());
        }
        Err(error) => {
            let _ = std::fs::remove_file(path);
            return Err(format!("read app run request: {error}"));
        }
    };
    std::fs::remove_file(path).map_err(|e| format!("consume app run request: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("parse app run request: {e}"))
}

fn check_request(request: &AppRunRequest, env_token: &str, now_ms: u64) -> Result<(), String> {
    if request.harness_version != APP_RUN_HARNESS_VERSION {
        return Err(format!(
            "app run request has harness version {}, expected {APP_RUN_HARNESS_VERSION}",
            request.harness_version
        ));
    }
    check_token(&request.token)?;
    if request.token != env_token {
        return Err(format!(
            "app run request token does not match {APP_RUN_ENV}"
        ));
    }
    if request.created_at_ms > now_ms.saturating_add(REQUEST_FUTURE_SKEW_MS) {
        return Err("app run request is stamped in the future".to_string());
    }
    if now_ms.saturating_sub(request.created_at_ms) > REQUEST_TTL_MS {
        return Err("app run request is stale".to_string());
    }
    if request.vault_id != MEASUREMENT_VAULT_ID {
        return Err("app run request does not name the measurement vault".to_string());
    }
    request.plan.validate()
}

fn check_token(token: &str) -> Result<(), String> {
    let well_formed = (TOKEN_MIN_LEN..=TOKEN_MAX_LEN).contains(&token.len())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if well_formed {
        Ok(())
    } else {
        Err("app run token must be 16 to 128 letters, digits, hyphens, or underscores".to_string())
    }
}

/// Writes `report` for the run claimed with `claimed_token` into `config_dir`.
fn write_report_in(
    config_dir: &Path,
    claimed_token: Option<&str>,
    report: &str,
) -> Result<(), String> {
    let Some(token) = claimed_token else {
        return Err("this process has not claimed an app run".to_string());
    };
    if report.len() > REPORT_MAX_BYTES {
        return Err(format!(
            "app run report is {} bytes, above {REPORT_MAX_BYTES}",
            report.len()
        ));
    }
    let report: serde_json::Value =
        serde_json::from_str(report).map_err(|e| format!("parse app run report: {e}"))?;
    let file = AppRunReportFile {
        harness_version: APP_RUN_HARNESS_VERSION,
        token,
        report,
    };
    let json = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
    ganbaru_atomic_files::write_file_atomically(
        &config_dir.join(REPORT_FILE),
        &json,
        FileAccess::Default,
    )
    .map_err(|error| format!("write app run report: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    const NOW: u64 = 1_800_000_000_000;

    fn plan() -> serde_json::Value {
        serde_json::json!({
            "sampleHoldMs": 3000,
            "tourStepMs": 1500,
            "calendarWeekSteps": 60,
            "calendarSettleMs": 5000,
            "visitedItems": 20,
            "rounds": 10,
            "roundSettleMs": 30000,
        })
    }

    fn request(overrides: serde_json::Value) -> serde_json::Value {
        let mut request = serde_json::json!({
            "harnessVersion": APP_RUN_HARNESS_VERSION,
            "token": TOKEN,
            "vaultId": MEASUREMENT_VAULT_ID,
            "createdAtMs": NOW - 1000,
            "plan": plan(),
        });
        for (key, value) in overrides.as_object().expect("overrides are an object") {
            request[key] = value.clone();
        }
        request
    }

    /// A unique folder under the system temporary directory, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_dir() -> TempDir {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ganbaru-app-run-test-{}-{}-{sequence}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        TempDir(path)
    }

    struct Fixture {
        _dir: TempDir,
        config: PathBuf,
        vault: PathBuf,
    }

    fn fixture(vault_id: &str) -> Fixture {
        let dir = temp_dir();
        let config = dir.path().join("config");
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&config).expect("config dir");
        ganbaru_vault::test_support::activate_test_vault(
            &config,
            &vault,
            vault_id,
            "device-app-run",
        )
        .expect("activate vault");
        Fixture {
            _dir: dir,
            config,
            vault,
        }
    }

    fn write_request(config: &Path, request: &serde_json::Value) {
        std::fs::write(config.join(REQUEST_FILE), request.to_string()).expect("write request");
    }

    fn claim(fixture: &Fixture, env: Option<&str>) -> Result<(String, AppRunPlan), String> {
        claim_in(&fixture.config, env, NOW)
    }

    #[test]
    fn the_measurement_vault_id_matches_the_seeded_vault_builder() {
        assert_eq!(
            MEASUREMENT_VAULT_ID,
            crate::benchmark::seeded_vault::SEEDED_VAULT_ID
        );
    }

    #[test]
    fn a_matching_fresh_request_is_claimed_once_and_consumed() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        let (token, plan) = claim(&fixture, Some(TOKEN)).expect("claimed");
        assert_eq!(token, TOKEN);
        assert_eq!(plan.calendar_week_steps, 60);
        assert!(!fixture.config.join(REQUEST_FILE).exists());
        assert_eq!(
            claim(&fixture, Some(TOKEN)),
            Err("no app run request".to_string())
        );
        assert!(fixture.vault.join("vault.json").exists());
    }

    #[test]
    fn a_launch_without_the_environment_token_is_refused_and_keeps_the_request() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        let error = claim(&fixture, None).expect_err("refused");
        assert!(error.contains(APP_RUN_ENV), "{error}");
        assert!(fixture.config.join(REQUEST_FILE).exists());
    }

    #[test]
    fn refused_requests_are_consumed_so_they_cannot_be_retried() {
        let cases = [
            (
                serde_json::json!({ "token": "fedcba9876543210fedcba9876543210" }),
                "does not match",
            ),
            (
                serde_json::json!({ "harnessVersion": APP_RUN_HARNESS_VERSION + 1 }),
                "harness version",
            ),
            (
                serde_json::json!({ "createdAtMs": NOW - REQUEST_TTL_MS - 1 }),
                "stale",
            ),
            (
                serde_json::json!({ "createdAtMs": NOW + REQUEST_FUTURE_SKEW_MS + 1 }),
                "future",
            ),
            (
                serde_json::json!({ "vaultId": "vault-of-a-person" }),
                "measurement vault",
            ),
            (serde_json::json!({ "token": "short" }), "16 to 128"),
            (
                serde_json::json!({ "token": "0123456789abcdef/0123456789abcdef" }),
                "16 to 128",
            ),
            (serde_json::json!({ "unexpected": true }), "unknown field"),
        ];
        for (overrides, expected) in cases {
            let fixture = fixture(MEASUREMENT_VAULT_ID);
            write_request(&fixture.config, &request(overrides.clone()));
            let error = claim(&fixture, Some(TOKEN)).expect_err("refused");
            assert!(error.contains(expected), "{overrides}: {error}");
            assert!(!fixture.config.join(REQUEST_FILE).exists(), "{overrides}");
        }
    }

    #[test]
    fn a_plan_with_runaway_waits_or_steps_is_refused() {
        for (key, value) in [
            ("sampleHoldMs", serde_json::json!(PLAN_MAX_WAIT_MS + 1)),
            ("tourStepMs", serde_json::json!(PLAN_MAX_WAIT_MS + 1)),
            ("calendarSettleMs", serde_json::json!(PLAN_MAX_WAIT_MS + 1)),
            ("roundSettleMs", serde_json::json!(PLAN_MAX_WAIT_MS + 1)),
            ("visitedItems", serde_json::json!(PLAN_MAX_REPEATS + 1)),
            ("rounds", serde_json::json!(PLAN_MAX_REPEATS + 1)),
            (
                "calendarWeekSteps",
                serde_json::json!(PLAN_MAX_WEEK_STEPS + 1),
            ),
        ] {
            let fixture = fixture(MEASUREMENT_VAULT_ID);
            let mut plan = plan();
            plan[key] = value;
            write_request(
                &fixture.config,
                &request(serde_json::json!({ "plan": plan })),
            );
            let error = claim(&fixture, Some(TOKEN)).expect_err("refused");
            assert!(error.contains("above"), "{key}: {error}");
        }
    }

    #[test]
    fn a_plan_without_a_round_is_refused() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        let mut plan = plan();
        plan["rounds"] = serde_json::json!(0);
        write_request(
            &fixture.config,
            &request(serde_json::json!({ "plan": plan })),
        );
        assert_eq!(
            claim(&fixture, Some(TOKEN)),
            Err("app run plan asks for no round".to_string())
        );
    }

    #[test]
    fn a_user_vault_is_never_driven() {
        let fixture = fixture("vault-of-a-person");
        write_request(&fixture.config, &request(serde_json::json!({})));
        let error = claim(&fixture, Some(TOKEN)).expect_err("refused");
        assert_eq!(error, "the active vault is not a measurement vault");
    }

    #[test]
    fn a_launch_with_in_app_benchmark_state_is_refused() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        std::fs::write(fixture.config.join(BENCHMARK_STATE_FILE), "{}").expect("state");
        let error = claim(&fixture, Some(TOKEN)).expect_err("refused");
        assert!(error.contains("in-app benchmark"), "{error}");
    }

    #[test]
    fn a_request_that_is_a_symlink_or_oversized_is_refused() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        let target = fixture.config.join("elsewhere.json");
        std::fs::write(&target, request(serde_json::json!({})).to_string()).expect("target");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, fixture.config.join(REQUEST_FILE)).expect("link");
            assert!(claim(&fixture, Some(TOKEN)).is_err());
        }
        let oversized = "x".repeat(usize::try_from(REQUEST_MAX_BYTES).expect("fits") + 1);
        std::fs::write(fixture.config.join(REQUEST_FILE), oversized).expect("oversized");
        assert!(claim(&fixture, Some(TOKEN)).is_err());
        assert!(!fixture.config.join(REQUEST_FILE).exists());
    }

    #[test]
    fn reports_are_written_only_for_a_claimed_run() {
        let dir = temp_dir();
        assert_eq!(
            write_report_in(dir.path(), None, "{}"),
            Err("this process has not claimed an app run".to_string())
        );
        assert!(!dir.path().join(REPORT_FILE).exists());

        write_report_in(
            dir.path(),
            Some(TOKEN),
            r#"{"phases":[{"phase":"launched"}]}"#,
        )
        .expect("written");
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(REPORT_FILE)).expect("read"))
                .expect("json");
        assert_eq!(written["token"], TOKEN);
        assert_eq!(written["report"]["phases"][0]["phase"], "launched");
    }

    #[test]
    fn reports_that_are_not_json_or_oversized_are_refused() {
        let dir = temp_dir();
        assert!(write_report_in(dir.path(), Some(TOKEN), "not json").is_err());
        let oversized = format!("\"{}\"", "x".repeat(REPORT_MAX_BYTES));
        assert!(
            write_report_in(dir.path(), Some(TOKEN), &oversized)
                .expect_err("refused")
                .contains("above")
        );
        assert!(!dir.path().join(REPORT_FILE).exists());
    }
}
