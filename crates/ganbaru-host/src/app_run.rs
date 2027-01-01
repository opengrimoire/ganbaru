//! Claim and report of measured app runs.
//!
//! The app run script (`apps/client/scripts/validation/app-run.mjs`) launches an app in a throwaway
//! home with a measurement vault and needs the app to walk its views without a click. Every gate
//! must hold before the app drives itself, so a normal launch can never start a run:
//!
//! - The process was started with [`APP_RUN_ENV`] set to a token.
//! - A one-shot request file in the app config directory names the same token, the current
//!   [`APP_RUN_HARNESS_VERSION`], and a creation time within [`REQUEST_TTL_MS`]. Claiming deletes
//!   it first, whatever the outcome, so a relaunched child that inherits the environment finds
//!   nothing to claim.
//! - The active vault and the request both name [`MEASUREMENT_VAULT_ID`], the id seeded
//!   measurement vaults carry, so a run never drives a user vault. An in-app benchmark run with
//!   persisted state is refused too, so the two harnesses never share a launch.
//!
//! A claimed run reports its phase marks in one size-capped JSON file that the script polls.

use ganbaru_atomic_files::{FileAccess, FinalSymlink};
use std::path::Path;

/// Environment variable whose token asks this process to accept an app run request.
pub const APP_RUN_ENV: &str = "GANBARU_BENCHMARK_APP_RUN";

/// Version of the request and report shapes the app run script and this module agree on.
pub const APP_RUN_HARNESS_VERSION: u32 = 5;

/// Vault id every measurement vault carries; the seeded vault builder writes the same id.
pub const MEASUREMENT_VAULT_ID: &str = "vault-seeded-measurement";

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

/// What one round of a run visits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AppRunTour {
    /// Every main view, title bar panel, and Settings section.
    Full,
    /// The four main views with one opened row each, which every app of a comparison has.
    Reduced,
}

/// Waits and step counts the driver follows, chosen by the script.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppRunPlan {
    /// What each round visits.
    pub tour: AppRunTour,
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

/// A claimed app run, the only value that can write the report file.
#[derive(Debug, PartialEq, Eq)]
pub struct ClaimedAppRun {
    token: String,
    plan: AppRunPlan,
}

/// Claims the app run request in `config_dir` for this process. `active_vault_id` reads the id of
/// the vault that the app shows.
///
/// # Errors
///
/// Fails unless every gate in the module documentation holds. A request that this process could
/// claim is deleted either way.
pub fn claim(
    config_dir: &Path,
    active_vault_id: impl FnOnce() -> Result<String, String>,
) -> Result<ClaimedAppRun, String> {
    claim_at(
        config_dir,
        env_token().as_deref(),
        active_vault_id,
        now_ms(),
    )
}

/// Whether this process was started with [`APP_RUN_ENV`], so it may find a request to claim.
pub fn is_asked_for() -> bool {
    env_token().is_some()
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

/// Validates and consumes the request in `config_dir` for a process started with `env_token`
/// at `now_ms`.
fn claim_at(
    config_dir: &Path,
    env_token: Option<&str>,
    active_vault_id: impl FnOnce() -> Result<String, String>,
    now_ms: u64,
) -> Result<ClaimedAppRun, String> {
    let Some(env_token) = env_token else {
        return Err(format!("app runs need {APP_RUN_ENV} at launch"));
    };
    let request = take_request(&config_dir.join(REQUEST_FILE))?;
    check_request(&request, env_token, now_ms)?;
    if config_dir.join(BENCHMARK_STATE_FILE).exists() {
        return Err("an in-app benchmark run holds persisted state".to_string());
    }
    if active_vault_id()? != MEASUREMENT_VAULT_ID {
        return Err("the active vault is not a measurement vault".to_string());
    }
    Ok(ClaimedAppRun {
        token: request.token,
        plan: request.plan,
    })
}

impl ClaimedAppRun {
    /// The waits and step counts that the driver follows.
    pub fn plan(&self) -> &AppRunPlan {
        &self.plan
    }

    /// Writes `report`, a JSON value, into `config_dir` for the script to read. A later report
    /// replaces an earlier one.
    ///
    /// # Errors
    ///
    /// Fails when `report` is not JSON or too large, or when the file cannot be written.
    pub fn write_report(&self, config_dir: &Path, report: &str) -> Result<(), String> {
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
            token: &self.token,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    const NOW: u64 = 1_800_000_000_000;

    fn plan() -> serde_json::Value {
        serde_json::json!({
            "tour": "full",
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
        let path = ganbaru_vault::test_support::unique_path("app-run");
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

    fn claim(fixture: &Fixture, env: Option<&str>) -> Result<ClaimedAppRun, String> {
        let active = || ganbaru_vault::active_vault_id_in(&fixture.config);
        claim_at(&fixture.config, env, active, NOW)
    }

    #[test]
    fn a_matching_fresh_request_is_claimed_once_and_consumed() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        let run = claim(&fixture, Some(TOKEN)).expect("claimed");
        assert_eq!(run.token, TOKEN);
        assert_eq!(run.plan().calendar_week_steps, 60);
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
    fn a_plan_names_one_of_the_known_tours() {
        for (tour, expected) in [
            ("full", Some(AppRunTour::Full)),
            ("reduced", Some(AppRunTour::Reduced)),
            ("everything", None),
        ] {
            let fixture = fixture(MEASUREMENT_VAULT_ID);
            let mut plan = plan();
            plan["tour"] = serde_json::json!(tour);
            write_request(
                &fixture.config,
                &request(serde_json::json!({ "plan": plan })),
            );
            let claimed = claim(&fixture, Some(TOKEN)).ok().map(|run| run.plan().tour);
            assert_eq!(claimed, expected, "{tour}");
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
    fn a_report_names_the_claimed_token() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        let run = claim(&fixture, Some(TOKEN)).expect("claimed");
        run.write_report(&fixture.config, r#"{"phases":[{"phase":"launched"}]}"#)
            .expect("written");
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(fixture.config.join(REPORT_FILE)).expect("read"))
                .expect("json");
        assert_eq!(written["token"], TOKEN);
        assert_eq!(written["report"]["phases"][0]["phase"], "launched");
    }

    #[test]
    fn reports_that_are_not_json_or_oversized_are_refused() {
        let fixture = fixture(MEASUREMENT_VAULT_ID);
        write_request(&fixture.config, &request(serde_json::json!({})));
        let run = claim(&fixture, Some(TOKEN)).expect("claimed");
        assert!(run.write_report(&fixture.config, "not json").is_err());
        let oversized = format!("\"{}\"", "x".repeat(REPORT_MAX_BYTES));
        assert!(
            run.write_report(&fixture.config, &oversized)
                .expect_err("refused")
                .contains("above")
        );
        assert!(!fixture.config.join(REPORT_FILE).exists());
    }
}
