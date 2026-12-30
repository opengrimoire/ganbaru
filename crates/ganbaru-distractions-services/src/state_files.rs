use super::*;
use ganbaru_distractions::contracts::{ActivePhase, BlockingPhase, PhaseClock, RuntimeAuthority};
use std::io::{Read, Write};

static STATE_WRITE_GENERATION: AtomicU64 = AtomicU64::new(0);
const MAX_DEVICE_STATE_BYTES: u64 = 1024 * 1024;

/// Reads a device state file of at most `MAX_DEVICE_STATE_BYTES`. A larger file is refused with
/// `InvalidData` after reading one byte past the bound, never read whole.
fn read_state_file(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_DEVICE_STATE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DEVICE_STATE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "device state file exceeds its size bound",
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "device state file is not UTF-8",
        )
    })
}

fn read_bounded_state(path: &Path) -> Option<String> {
    read_state_file(path).ok()
}

/// The path of the device state file `name`, in an app config directory that exists.
fn device_state_path(config_dir: &Path, name: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(config_dir).map_err(|e| format!("create app config dir: {e}"))?;
    Ok(config_dir.join(name))
}

pub(super) fn state_path(config_dir: &Path) -> Result<PathBuf, String> {
    device_state_path(config_dir, STATE_FILE)
}

pub(super) fn extension_connection_path(config_dir: &Path) -> Result<PathBuf, String> {
    device_state_path(config_dir, EXTENSION_CONNECTION_FILE)
}

pub(super) fn limit_state_path(config_dir: &Path) -> Result<PathBuf, String> {
    device_state_path(config_dir, LIMIT_STATE_FILE)
}

pub(super) fn rules_path(config_dir: &Path) -> Result<PathBuf, String> {
    device_state_path(config_dir, RULES_FILE)
}

/// The rules file the browser host reads: the vault they belong to, the assembled rules of
/// `root`, and the category that each of its usage limits belongs to. The host ignores rules of a
/// vault that is no longer active.
pub(super) fn rules_file_contents(vault_path: &Path, root: &Value) -> Result<String, String> {
    let vault_path = vault_path
        .to_str()
        .ok_or("vault path is not UTF-8 for the browser rules file")?;
    let distractions = root.get("distractions").unwrap_or(&Value::Null);
    let owners = ganbaru_distractions::config::store::limit_owner_categories(distractions)
        .map_err(|error| format!("name the limits of categories: {error}"))?;
    serde_json::to_string(&serde_json::json!({
        "vaultPath": vault_path,
        "distractions": distractions,
        "limitOwnerCategories": owners,
    }))
    .map_err(|error| format!("encode browser rules file: {error}"))
}

fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn clear_enforcement_state_files(
    state_path: &Path,
    limit_state_path: &Path,
) -> Result<(), String> {
    remove_file_if_exists(state_path)?;
    remove_file_if_exists(limit_state_path)
}

/// Deletes the state files in `config_dir` that authorize browser and app closes. Without a
/// running observation owner this is all that revokes enforcement.
pub fn clear_enforcement_state(config_dir: &Path) -> Result<(), String> {
    clear_enforcement_state_files(&state_path(config_dir)?, &limit_state_path(config_dir)?)
}

/// Reads the runtime authority at `path` when it is well formed, written no more than
/// `ACTIVE_STATE_STALE_SECONDS` before `checked_at`, and its accepted phase is still valid.
/// Anything else reads as no authority, which denies close authorization.
pub(super) fn read_fresh_runtime_state(
    path: &Path,
    checked_at: DateTime<Utc>,
) -> Option<DistractionsRuntimeState> {
    let contents = read_bounded_state(path)?;
    let state = DistractionsRuntimeState::parse(&contents).ok()?;
    let updated_at = DateTime::parse_from_rfc3339(&state.updated_at)
        .ok()?
        .with_timezone(&Utc);
    let age = checked_at - updated_at;
    if age < chrono::Duration::zero() || age > chrono::Duration::seconds(ACTIVE_STATE_STALE_SECONDS)
    {
        return None;
    }
    if state.validity_expired(checked_at.timestamp_millis()) {
        return None;
    }
    Some(state)
}

/// The phase a committed effect authorizes: a running, paused, or waiting mode with its run,
/// segment, and phase, before `valid_until`. A waiting mode names the phase that ended.
fn accepted_phase(
    effect: &ganbaru_pomodoro::CommittedFocusEffect,
    valid_until: i64,
    now_ms: i64,
) -> Option<ActivePhase> {
    use super::focus_pause::FocusPhaseHold;
    use ganbaru_pomodoro::FocusPhase;
    // `remaining_ms` was observed with the snapshot, which can be seconds old here, so a running
    // phase publishes the end instant that the snapshot fixes.
    let clock = match FocusPhaseHold::of(effect.mode) {
        FocusPhaseHold::Running => PhaseClock::Running {
            ends_at_ms: effect.phase_deadline_ms?,
        },
        FocusPhaseHold::Paused(reason) => PhaseClock::Paused {
            reason,
            remaining_ms: effect.remaining_ms.max(0),
        },
        FocusPhaseHold::Ended => PhaseClock::Ended {},
        FocusPhaseHold::Released => return None,
    };
    effect.segment_id.as_ref()?;
    if valid_until <= now_ms {
        return None;
    }
    let phase = match effect.phase? {
        FocusPhase::Focus => BlockingPhase::Focus,
        FocusPhase::ShortBreak => BlockingPhase::ShortBreak,
        FocusPhase::LongBreak => BlockingPhase::LongBreak,
    };
    Some(ActivePhase {
        phase,
        clock,
        run_id: effect.run_id.clone()?,
        occurrence_id: effect.occurrence_id.clone(),
        total_ms: effect.phase_duration_ms.max(0),
    })
}

/// Build phase-dependent rules only from accepted native execution. A run that waits for the user
/// keeps the rules of the phase that ended, never those of a successor. Stopped and expired runs
/// authorize nothing.
pub fn committed_focus_state(
    effect: &ganbaru_pomodoro::CommittedFocusEffect,
    now_ms: i64,
) -> Result<DistractionsRuntimeState, String> {
    let valid_until = effect.effective_valid_until_ms();
    let authority = match accepted_phase(effect, valid_until, now_ms) {
        Some(active) => RuntimeAuthority::Active(active),
        None => RuntimeAuthority::Inactive {},
    };
    let updated_at = DateTime::<Utc>::from_timestamp_millis(now_ms)
        .ok_or("Native Focus clock is outside the supported range")?
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    Ok(DistractionsRuntimeState {
        authority,
        updated_at,
        valid_until_ms: valid_until.max(0),
    })
}

/// Publish a committed phase under the same native revocation fence as budgets.
/// The caller runs this bounded filesystem work on a blocking worker.
pub(super) fn publish_committed_focus(
    service: &DistractionsService,
    effect: &ganbaru_pomodoro::CommittedFocusEffect,
    publication_generation: u64,
    now_ms: i64,
) -> Result<(), String> {
    let state = committed_focus_state(effect, now_ms)?;
    state.validate()?;
    let path = state_path(service.vault().config_dir())?;
    let json = serde_json::to_string(&state)
        .map_err(|error| format!("Encode native Focus rules: {error}"))?;
    runtime::publish(service, publication_generation, || {
        if !service.phases().effect_is_current(effect, now_ms)? {
            return Err("Native Focus rule publication was superseded or expired".into());
        }
        write_text_file_atomically(&path, &json)
    })
}

pub(super) fn validate_limit_state(state: &DistractionsLimitState) -> Result<(), String> {
    if !is_valid_local_date(&state.local_date) {
        return Err("local_date must use yyyy-mm-dd".to_string());
    }
    if !is_valid_local_date(&state.week_start_local_date) {
        return Err("week_start_local_date must use yyyy-mm-dd".to_string());
    }
    if state.week_start_local_date != limits::week_start(&state.local_date)?
        || state.limits.len() > limits::MAX_LIMITS * 2
    {
        return Err("limit week start or item count is invalid".into());
    }
    DateTime::parse_from_rfc3339(&state.updated_at)
        .map_err(|e| format!("parse updated_at: {e}"))?;
    if let Some(confirmed_at) = &state.confirmed_at {
        DateTime::parse_from_rfc3339(confirmed_at)
            .map_err(|e| format!("parse confirmed_at: {e}"))?;
    }
    if let Some(database_path) = &state.database_path {
        let path = Path::new(database_path);
        if !path.is_absolute() {
            return Err("database_path must be absolute".to_string());
        }
        if path.file_name().and_then(|name| name.to_str()) != Some(vault::APP_SQLITE_FILE) {
            return Err("database_path must point to ganbaru.sqlite".to_string());
        }
    }
    let mut identities = HashSet::new();
    for limit in &state.limits {
        if limit.id.trim().is_empty() {
            return Err("limit id is required".to_string());
        }
        if !matches!(limit.period.as_str(), "day" | "week") {
            return Err("limit period must be day or week".to_string());
        }
        let expected_start = if limit.period == "day" {
            &state.local_date
        } else {
            &state.week_start_local_date
        };
        if &limit.window_start_local_date != expected_start
            || limit.window_end_local_date != state.local_date
            || !identities.insert((&limit.id, &limit.period))
        {
            return Err("limit window or identity is inconsistent".into());
        }
        if !is_valid_local_date(&limit.window_start_local_date)
            || !is_valid_local_date(&limit.window_end_local_date)
        {
            return Err("limit window dates must use yyyy-mm-dd".to_string());
        }
        if limit.window_start_local_date.as_str() > limit.window_end_local_date.as_str() {
            return Err("limit window start must not be after window end".to_string());
        }
        if limit.used_seconds < 0 || limit.limit_seconds <= 0 || limit.remaining_seconds < 0 {
            return Err("limit seconds must be non-negative".to_string());
        }
        if limit.remaining_seconds != (limit.limit_seconds - limit.used_seconds).max(0)
            || limit.exhausted != (limit.used_seconds >= limit.limit_seconds)
        {
            return Err("limit exhaustion is inconsistent with its totals".into());
        }
    }
    Ok(())
}

pub(super) fn read_fresh_limit_state(
    path: &Path,
    checked_at: DateTime<Utc>,
    expected_database_path: &Path,
) -> Option<DistractionsLimitState> {
    let contents = read_bounded_state(path)?;
    let state = serde_json::from_str::<DistractionsLimitState>(&contents).ok()?;
    if validate_limit_state(&state).is_err()
        || state.database_path.as_deref().map(Path::new) != Some(expected_database_path)
    {
        return None;
    }
    let updated_at = DateTime::parse_from_rfc3339(&state.updated_at)
        .ok()?
        .with_timezone(&Utc);
    let confirmed_at = match &state.confirmed_at {
        Some(confirmed_at) => DateTime::parse_from_rfc3339(confirmed_at)
            .ok()?
            .with_timezone(&Utc),
        None => updated_at,
    };
    let age = checked_at - confirmed_at;
    (updated_at <= checked_at
        && age >= chrono::Duration::zero()
        && age <= chrono::Duration::seconds(LIMIT_STATE_STALE_SECONDS))
    .then_some(state)
}

/// Writes last good totals to `path` as confirmed at `confirmed_at`, so closes keep authorizing
/// while reads fail. `updated_at` keeps the real read time, so the browser host still ages the
/// snapshot out.
pub(super) fn republish_limit_state(
    path: &Path,
    state: &DistractionsLimitState,
    confirmed_at: DateTime<Utc>,
) -> Result<(), String> {
    let state = DistractionsLimitState {
        confirmed_at: Some(confirmed_at.to_rfc3339_opts(SecondsFormat::Millis, true)),
        ..state.clone()
    };
    validate_limit_state(&state)?;
    let json = serde_json::to_string(&state).map_err(|error| error.to_string())?;
    write_text_file_atomically(path, &json)
}

pub(super) fn disconnected_extension_status(
    checked_at: DateTime<Utc>,
    reason: impl Into<String>,
) -> DistractionsExtensionStatus {
    DistractionsExtensionStatus {
        connected: false,
        last_seen_at: None,
        last_message_type: None,
        youtube_access: None,
        spotify_access: None,
        checked_at: checked_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        stale_seconds: EXTENSION_CONNECTION_STALE_SECONDS,
        reason: Some(reason.into()),
    }
}

pub(super) fn extension_status_from_file_contents(
    contents: &str,
    checked_at: DateTime<Utc>,
    fresh_after: Option<DateTime<Utc>>,
) -> DistractionsExtensionStatus {
    let Ok(record) = serde_json::from_str::<DistractionsExtensionConnectionFile>(contents) else {
        return disconnected_extension_status(checked_at, "connection status file is invalid");
    };
    let Ok(last_seen_at) = DateTime::parse_from_rfc3339(&record.last_seen_at) else {
        return disconnected_extension_status(checked_at, "connection timestamp is invalid");
    };

    let age_seconds = (checked_at - last_seen_at.with_timezone(&Utc))
        .num_seconds()
        .max(0);
    let before_current_app_session = fresh_after
        .is_some_and(|minimum_seen_at| last_seen_at.with_timezone(&Utc) < minimum_seen_at);
    DistractionsExtensionStatus {
        connected: age_seconds <= EXTENSION_CONNECTION_STALE_SECONDS && !before_current_app_session,
        last_seen_at: Some(record.last_seen_at),
        last_message_type: record.last_message_type,
        youtube_access: record.youtube_access,
        spotify_access: record.spotify_access,
        checked_at: checked_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        stale_seconds: EXTENSION_CONNECTION_STALE_SECONDS,
        reason: if before_current_app_session {
            Some("connection is from an older app session".to_string())
        } else if age_seconds > EXTENSION_CONNECTION_STALE_SECONDS {
            Some("connection status is stale".to_string())
        } else {
            None
        },
    }
}

pub(super) fn write_text_file_atomically(
    path: &std::path::Path,
    contents: &str,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "state path has no parent".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let file_name = path
        .file_name()
        .ok_or_else(|| "state path has no file name".to_string())?
        .to_string_lossy();
    let generation = STATE_WRITE_GENERATION.fetch_add(1, Ordering::Relaxed);
    let temporary_path = parent.join(format!(
        ".{file_name}.{}.{}.tmp",
        std::process::id(),
        generation
    ));
    let write_result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
            .map_err(|e| e.to_string())?;
        file.write_all(contents.as_bytes())
            .map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(&temporary_path, path).map_err(|e| e.to_string())
    })();
    if write_result.is_err() {
        let _ = remove_file_if_exists(&temporary_path);
    }
    write_result
}

/// The last message that the messaging host got from the browser extension.
pub struct ExtensionContact {
    pub at: DateTime<Utc>,
    pub message_type: String,
}

/// Returns the last contact recorded in `config_dir`, or `None` when no valid record of one
/// exists.
pub fn last_extension_contact(config_dir: &Path) -> Option<ExtensionContact> {
    let contents = read_bounded_state(&extension_connection_path(config_dir).ok()?)?;
    extension_contact(&contents)
}

pub(super) fn extension_contact(contents: &str) -> Option<ExtensionContact> {
    let record: DistractionsExtensionConnectionFile = serde_json::from_str(contents).ok()?;
    Some(ExtensionContact {
        at: DateTime::parse_from_rfc3339(&record.last_seen_at)
            .ok()?
            .with_timezone(&Utc),
        message_type: record.last_message_type?,
    })
}

/// Extension connection status recorded at `path` by the native messaging host. An oversized or
/// unreadable record reads as disconnected, like any other invalid record.
pub(super) fn extension_status_at(
    path: &Path,
    checked_at: DateTime<Utc>,
    fresh_after: Option<DateTime<Utc>>,
) -> Result<DistractionsExtensionStatus, String> {
    match read_state_file(path) {
        Ok(contents) => Ok(extension_status_from_file_contents(
            &contents,
            checked_at,
            fresh_after,
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(
            disconnected_extension_status(checked_at, "no extension connection has been recorded"),
        ),
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => Ok(
            disconnected_extension_status(checked_at, "connection status file is invalid"),
        ),
        Err(err) => Err(format!("read extension connection status: {err}")),
    }
}

/// The extension connection recorded in the config directory of `vault`. A contact before
/// `fresh_after`, an RFC 3339 time, belongs to an older app session.
pub async fn extension_status(
    vault: &VaultAccess,
    fresh_after: Option<&str>,
) -> Result<DistractionsExtensionStatus, String> {
    let fresh_after = fresh_after
        .map(DateTime::parse_from_rfc3339)
        .transpose()
        .map_err(|e| format!("parse fresh_after: {e}"))?
        .map(|date| date.with_timezone(&Utc));
    let access = vault.clone();
    vault
        .runtime()
        .spawn_blocking(move || {
            let path = extension_connection_path(access.config_dir())?;
            extension_status_at(&path, now_utc(), fresh_after)
        })
        .await
        .map_err(|error| format!("extension status worker failed: {error}"))?
}
