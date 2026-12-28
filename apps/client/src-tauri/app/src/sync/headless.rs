//! Android background sync: the JNI entry Android's WorkManager worker calls to run one headless
//! pass, the JNI entry that registers the Android Keystore bridge, the coordinator records its
//! network service discovery browse hands to the dialer, and the scheduling state the app sends
//! to the background sync plugin.
//!
//! Everything except the JNI symbols and the plugin call is platform-neutral, so desktop tests
//! cover the input bounds, record validation, outcome mapping, and panic containment.

#![allow(
    unsafe_code,
    reason = "Retained unsafe boundary; see docs/data/security/unsafe-rust.md."
)]

use super::service::HeadlessPass;
use super::status::{SyncRole, SyncState, SyncStatusView};
use crate::sync::lan::pairing::CoordinatorPin;
use crate::sync::lan::protocol::decode_certificate_fingerprint;
use ganbaru_sync_network::discovery::{
    self, DiscoveredRecord, DiscoveryKey, MAX_ADVERTISED_ADDRESSES,
};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
#[cfg(target_os = "android")]
use tauri::wry::prelude::jni;

/// The longest app config directory path the worker may pass, in UTF-8 bytes.
pub(crate) const MAX_CONFIG_DIR_BYTES: usize = 4 * 1024;
/// The longest discovered records JSON the worker may pass, in UTF-8 bytes.
pub(crate) const MAX_RECORDS_BYTES: usize = 16 * 1024;
/// The most discovered records one pass accepts.
pub(crate) const MAX_RECORDS: usize = 16;
/// The most passes one background run makes while exchanges stop at their byte bound.
const MAX_PASSES: usize = 4;
/// The longest DNS-SD instance label.
const MAX_INSTANCE_NAME_BYTES: usize = 63;
/// The longest address text a record may carry, which bounds parsing work.
const MAX_ADDRESS_BYTES: usize = 64;
/// The longest TXT version value a record may carry.
const MAX_VERSION_BYTES: usize = 16;

/// What one background pass achieved, as the worker reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PassOutcome {
    /// The pass exchanged with the coordinator.
    Synced,
    /// The pass had nothing to exchange: not enrolled, paused, waiting for the person key, or
    /// this device is the coordinator.
    Idle,
    /// The coordinator could not be reached.
    Unreachable,
    /// The app service of this process ran the pass.
    Delegated,
    /// The input was invalid, the pass failed, or it panicked.
    Failed,
}

/// The JSON result of one background pass.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PassResult {
    pub(crate) outcome: PassOutcome,
    /// DNS-SD instance names the coordinator may advertise now, for an unreachable coordinator
    /// whose pin carries a discovery key; empty otherwise.
    pub(crate) discovery_names: Vec<String>,
    /// System notifications for new rows of the notifications list, after a pass that read
    /// the vault; absent when they could not be collected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) phone_notices: Option<crate::notifications::phone::PhoneNotices>,
}

impl PassResult {
    fn failed() -> Self {
        Self {
            outcome: PassOutcome::Failed,
            discovery_names: Vec::new(),
            phone_notices: None,
        }
    }

    fn to_json(&self) -> String {
        serde_json::to_string(self)
            .unwrap_or_else(|_| r#"{"outcome":"failed","discoveryNames":[]}"#.to_string())
    }
}

/// A string argument read from Java.
#[derive(Debug)]
pub(crate) enum JavaText {
    /// Java passed `null`.
    Null,
    /// The string is longer than its bound, so it was not copied.
    TooLong,
    Text(String),
}

/// One resolved service as the worker reports it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecordInput {
    instance_name: String,
    port: u16,
    addresses: Vec<String>,
    #[serde(default)]
    version: Option<String>,
}

impl RecordInput {
    /// The record the dialer may match, or `None` when a field is out of bounds. Addresses that
    /// do not parse, such as IPv6 addresses with a scope suffix, are left out.
    fn validate(self) -> Option<DiscoveredRecord> {
        let name_fits = (1..=MAX_INSTANCE_NAME_BYTES).contains(&self.instance_name.len());
        let version_fits = self
            .version
            .as_ref()
            .is_none_or(|version| version.len() <= MAX_VERSION_BYTES);
        if !name_fits
            || self.instance_name.chars().any(char::is_control)
            || self.port == 0
            || self.addresses.len() > MAX_ADVERTISED_ADDRESSES
            || !version_fits
        {
            return None;
        }
        let addresses = self
            .addresses
            .iter()
            .filter(|address| address.len() <= MAX_ADDRESS_BYTES)
            .filter_map(|address| address.parse::<IpAddr>().ok())
            .collect();
        Some(DiscoveredRecord {
            instance_name: self.instance_name,
            port: self.port,
            addresses,
            version: self.version,
        })
    }
}

/// Parses the worker's records JSON: a bounded array of records, of which those with invalid
/// fields are dropped. Anything else refuses the whole input.
fn parse_records(text: &str) -> Result<Vec<DiscoveredRecord>, String> {
    if text.len() > MAX_RECORDS_BYTES {
        return Err("discovered records are too large".to_string());
    }
    let inputs: Vec<RecordInput> =
        serde_json::from_str(text).map_err(|error| format!("read discovered records: {error}"))?;
    if inputs.len() > MAX_RECORDS {
        return Err("too many discovered records".to_string());
    }
    Ok(inputs
        .into_iter()
        .filter_map(RecordInput::validate)
        .collect())
}

/// Validates the app config directory the worker passes: an absolute path without parent
/// components or NUL bytes, within [`MAX_CONFIG_DIR_BYTES`].
fn parse_config_dir(text: &str) -> Result<PathBuf, String> {
    if text.is_empty() || text.len() > MAX_CONFIG_DIR_BYTES || text.contains('\0') {
        return Err("the app config directory is invalid".to_string());
    }
    let path = PathBuf::from(text);
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("the app config directory must be absolute".to_string());
    }
    Ok(path)
}

/// The network a relay worker run reports.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RelayNetworkInput {
    metered: bool,
}

/// The input of a relay worker run.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RelayRunInput {
    relay: RelayNetworkInput,
}

/// What the worker hands a pass besides the config directory.
#[derive(Debug)]
enum PassInput {
    /// Coordinator records a network service discovery browse found.
    Records(Vec<DiscoveredRecord>),
    /// A relay worker run on a network that is `metered` or not.
    Relay { metered: bool },
}

/// Parses the worker's pass input: a JSON object naming the relay network, or a records array
/// as [`parse_records`] reads it. Both are bounded by [`MAX_RECORDS_BYTES`], and anything else
/// refuses the whole input.
fn parse_input(text: &str) -> Result<PassInput, String> {
    if text.len() > MAX_RECORDS_BYTES {
        return Err("the pass input is too large".to_string());
    }
    if text.trim_start().starts_with('{') {
        let input: RelayRunInput =
            serde_json::from_str(text).map_err(|error| format!("read relay input: {error}"))?;
        return Ok(PassInput::Relay {
            metered: input.relay.metered,
        });
    }
    parse_records(text).map(PassInput::Records)
}

/// What the worker handed the running background pass, which the coordinator dialer and the
/// relay pass of this process read.
struct PassInputs {
    /// Records a network service discovery browse found.
    records: Mutex<Vec<DiscoveredRecord>>,
    /// Whether the relay worker's network is metered, `None` outside a relay worker run.
    metered: Mutex<Option<bool>>,
}

impl PassInputs {
    const fn new() -> Self {
        Self {
            records: Mutex::new(Vec::new()),
            metered: Mutex::new(None),
        }
    }
}

#[cfg(target_os = "android")]
static PROVIDED: PassInputs = PassInputs::new();

/// Clears the provided inputs when a pass ends, also when it unwinds.
struct ProvidedInputs<'a>(&'a PassInputs);

impl<'a> ProvidedInputs<'a> {
    fn install(store: &'a PassInputs, input: PassInput) -> Self {
        let (records, metered) = match input {
            PassInput::Records(records) => (records, None),
            PassInput::Relay { metered } => (Vec::new(), Some(metered)),
        };
        if let Ok(mut provided) = store.records.lock() {
            *provided = records;
        }
        if let Ok(mut provided) = store.metered.lock() {
            *provided = metered;
        }
        Self(store)
    }
}

impl Drop for ProvidedInputs<'_> {
    fn drop(&mut self) {
        if let Ok(mut provided) = self.0.records.lock() {
            provided.clear();
        }
        if let Ok(mut provided) = self.0.metered.lock() {
            *provided = None;
        }
    }
}

/// Whether the network of the running relay worker pass is metered, `None` when no relay worker
/// pass runs.
#[cfg(target_os = "android")]
pub(crate) fn relay_metered() -> Option<bool> {
    PROVIDED.metered.lock().ok().and_then(|metered| *metered)
}

/// The instance names `pin`'s coordinator may advertise under any of `keys` at `unix_seconds`,
/// or none without keys or with an invalid pinned fingerprint.
pub(crate) fn discovery_names(
    keys: &[DiscoveryKey],
    pin: &CoordinatorPin,
    unix_seconds: u64,
) -> Vec<String> {
    let Some(fingerprint) = decode_certificate_fingerprint(&pin.certificate_fingerprint) else {
        return Vec::new();
    };
    discovery::expected_instance_names(keys, &[fingerprint], unix_seconds)
}

fn provided_endpoints_in(
    store: &PassInputs,
    keys: &[DiscoveryKey],
    pin: &CoordinatorPin,
    unix_seconds: u64,
) -> Vec<SocketAddr> {
    let expected = discovery_names(keys, pin, unix_seconds);
    if expected.is_empty() {
        return Vec::new();
    }
    store
        .records
        .lock()
        .map(|records| discovery::match_candidates(&expected, &records))
        .unwrap_or_default()
}

/// The discovery keys a sync pass of this process published for `pin`'s vault, which the
/// background pass publishes before it dials.
#[cfg(target_os = "android")]
fn published_keys(pin: &CoordinatorPin) -> Vec<DiscoveryKey> {
    crate::sync::discovery_keys::browsed(&pin.vault_id, unix_now_ms())
}

/// Endpoints of `pin`'s coordinator among the records the running background pass was given.
#[cfg(target_os = "android")]
pub(crate) fn provided_endpoints(pin: &CoordinatorPin) -> Vec<SocketAddr> {
    provided_endpoints_in(&PROVIDED, &published_keys(pin), pin, unix_now())
}

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

fn unix_now() -> u64 {
    unix_now_ms() / 1000
}

/// The outcome the worker acts on. An unreachable coordinator is reported as such even when the
/// app service ran the pass, so the worker browses for it.
fn outcome_of(pass: &Result<HeadlessPass, String>) -> PassOutcome {
    let Ok(pass) = pass else {
        return PassOutcome::Failed;
    };
    match pass.status.state() {
        SyncState::Offline => PassOutcome::Unreachable,
        SyncState::Error => PassOutcome::Failed,
        _ if pass.delegated => PassOutcome::Delegated,
        SyncState::Idle if pass.status.role == Some(SyncRole::Client) => PassOutcome::Synced,
        _ => PassOutcome::Idle,
    }
}

/// Runs a background pass for the worker's arguments and returns its JSON result. While an
/// exchange stops at its byte bound, up to [`MAX_PASSES`] passes continue it. The arguments are
/// validated before use, the records or relay network in `input` are visible to the pass only
/// while it runs, and a panic in `pass`, `names`, or `notices` is reported as `failed`. After a
/// pass that read the vault, `notices` collects the phone notifications it carries.
fn run_pass_with(
    store: &PassInputs,
    config_dir: JavaText,
    input: JavaText,
    mut pass: impl FnMut(&Path) -> Result<HeadlessPass, String>,
    names: impl FnOnce(&Path) -> Result<Vec<String>, String>,
    notices: impl FnOnce(&Path) -> Option<crate::notifications::phone::PhoneNotices>,
) -> String {
    let run = catch_unwind(AssertUnwindSafe(|| {
        let JavaText::Text(config_dir) = config_dir else {
            return PassResult::failed();
        };
        let Ok(config_dir) = parse_config_dir(&config_dir) else {
            return PassResult::failed();
        };
        let input = match input {
            JavaText::Null => PassInput::Records(Vec::new()),
            JavaText::TooLong => return PassResult::failed(),
            JavaText::Text(text) => match parse_input(&text) {
                Ok(input) => input,
                Err(_) => return PassResult::failed(),
            },
        };
        let provided = ProvidedInputs::install(store, input);
        let mut result = pass(&config_dir);
        for _ in 1..MAX_PASSES {
            match &result {
                Ok(done) if done.more && !done.delegated => result = pass(&config_dir),
                _ => break,
            }
        }
        drop(provided);
        let outcome = outcome_of(&result);
        if let Err(error) = &result {
            eprintln!("background sync: {error}");
        }
        let discovery_names = if outcome == PassOutcome::Unreachable {
            names(&config_dir).unwrap_or_else(|error| {
                eprintln!("background sync discovery names: {error}");
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let phone_notices = match outcome {
            PassOutcome::Synced | PassOutcome::Idle | PassOutcome::Delegated => {
                notices(&config_dir)
            }
            PassOutcome::Unreachable | PassOutcome::Failed => None,
        };
        PassResult {
            outcome,
            discovery_names,
            phone_notices,
        }
    }));
    match run {
        Ok(result) => result.to_json(),
        Err(payload) => {
            // A panic payload can itself panic on drop. Keep unwinding out of JNI.
            std::mem::forget(payload);
            PassResult::failed().to_json()
        }
    }
}

/// The stack of the thread one background pass runs on, the 2 MiB a desktop Tokio worker gets.
/// A spawned pass measured in debug needs about 1.25 MiB, more than the roughly 1 MiB a JNI
/// WorkManager thread may have on Android, where an overflow aborts the process.
const PASS_THREAD_STACK_BYTES: usize = 2 * 1024 * 1024;

/// Runs `pass` on a dedicated thread with [`PASS_THREAD_STACK_BYTES`] of stack and waits for
/// it, so the pass never depends on the caller's stack. A thread that cannot start, or a pass
/// that panics, is reported as an error; the panic payload is forgotten rather than dropped, so
/// a panicking destructor never unwinds into the caller.
#[cfg(any(target_os = "android", test))]
fn on_pass_thread<T: Send>(pass: impl FnOnce() -> Result<T, String> + Send) -> Result<T, String> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("ganbaru-background-sync".to_string())
            .stack_size(PASS_THREAD_STACK_BYTES)
            .spawn_scoped(scope, pass)
            .map_err(|error| format!("start the background pass thread: {error}"))?;
        thread.join().unwrap_or_else(|payload| {
            std::mem::forget(payload);
            Err("the background pass panicked".to_string())
        })
    })
}

/// [`run_pass_with`] against the process input store.
#[cfg(target_os = "android")]
fn run_pass_json(
    config_dir: JavaText,
    input: JavaText,
    pass: impl FnMut(&Path) -> Result<HeadlessPass, String>,
    names: impl FnOnce(&Path) -> Result<Vec<String>, String>,
    notices: impl FnOnce(&Path) -> Option<crate::notifications::phone::PhoneNotices>,
) -> String {
    run_pass_with(&PROVIDED, config_dir, input, pass, names, notices)
}

/// The phone notifications after a pass, collected on a pass thread. A failure is logged and
/// leaves the result without them.
#[cfg(target_os = "android")]
fn collect_phone_notices(config_dir: &Path) -> Option<crate::notifications::phone::PhoneNotices> {
    let config_dir = config_dir.to_path_buf();
    on_pass_thread(move || {
        tauri::async_runtime::block_on(crate::notifications::phone::collect(&config_dir))
    })
    .map_err(|error| eprintln!("phone notifications: {error}"))
    .ok()
}

/// The discovery names of the coordinator pinned in `config_dir`, read through the pairing
/// manager this process shares with the app runtime.
#[cfg(target_os = "android")]
fn pinned_discovery_names(config_dir: &Path) -> Result<Vec<String>, String> {
    let managers = crate::vault::process_managers::process_managers();
    managers.load_pairing(config_dir)?;
    Ok(managers
        .pairing()
        .coordinator_pin()?
        .map(|pin| discovery_names(&published_keys(&pin), &pin, unix_now()))
        .unwrap_or_default())
}

/// Reads a Java string argument, refusing one longer than `max_bytes` UTF-8 bytes. The length
/// is checked in UTF-16 units before copying, and again in bytes after.
#[cfg(target_os = "android")]
fn read_java_text(
    env: &mut jni::JNIEnv<'_>,
    value: &jni::objects::JString<'_>,
    max_bytes: usize,
) -> JavaText {
    if value.is_null() {
        return JavaText::Null;
    }
    let units = env
        .call_method(value, "length", "()I", &[])
        .and_then(|length| length.i());
    match units {
        Ok(units) if usize::try_from(units).is_ok_and(|units| units <= max_bytes) => {}
        _ => return JavaText::TooLong,
    }
    match env.get_string(value) {
        Ok(text) => {
            let text = String::from(text);
            if text.len() > max_bytes {
                JavaText::TooLong
            } else {
                JavaText::Text(text)
            }
        }
        Err(_) => JavaText::TooLong,
    }
}

/// JNI entry of Kotlin's static `SyncNative.runPass(String, String?): String?`. It runs one
/// headless pass for the app config directory and returns the JSON [`PassResult`], or `null`
/// when the result string cannot be created.
#[cfg(target_os = "android")]
// SAFETY: The unique symbol matches Kotlin's static runPass(String, String): String in
// org.opengrimoire.ganbaru.mobile.sync.SyncNative per the JNI naming rules. The parameters and
// result use the jni crate's transparent wrappers for JNIEnv*, jclass, jstring, and jstring, so
// the ABI matches the JNI signature. Local references are used only during this call. Every
// panic, including a panic-on-drop payload, is contained before returning to Java.
#[unsafe(export_name = "Java_org_opengrimoire_ganbaru_mobile_sync_SyncNative_runPass")]
pub extern "system" fn native_sync_run_pass<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    config_dir: jni::objects::JString<'local>,
    records: jni::objects::JString<'local>,
) -> jni::sys::jstring {
    let result = catch_unwind(AssertUnwindSafe(|| {
        crate::runtime::vault_pools();
        let config_dir = read_java_text(&mut env, &config_dir, MAX_CONFIG_DIR_BYTES);
        let records = read_java_text(&mut env, &records, MAX_RECORDS_BYTES);
        let json = run_pass_json(
            config_dir,
            records,
            |config_dir| {
                let config_dir = config_dir.to_path_buf();
                on_pass_thread(move || {
                    tauri::async_runtime::block_on(super::service::headless_pass(config_dir))
                })
            },
            pinned_discovery_names,
            collect_phone_notices,
        );
        env.new_string(json)
            .map(jni::objects::JString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }));
    match result {
        Ok(json) => json,
        Err(payload) => {
            // A panic payload can itself panic on drop. Keep unwinding out of JNI.
            std::mem::forget(payload);
            std::ptr::null_mut()
        }
    }
}

/// JNI entry of Kotlin's static `SyncNative.registerKeystore(SyncKeystore)`. It keeps the
/// Kotlin object that seals device-local key files with the Android Keystore, so the app and a
/// background pass reach the same platform key.
#[cfg(target_os = "android")]
// SAFETY: The unique symbol matches Kotlin's static registerKeystore(SyncKeystore): Unit in
// org.opengrimoire.ganbaru.mobile.sync.SyncNative per the JNI naming rules. The parameters use
// the jni crate's transparent wrappers for JNIEnv*, jclass, and jobject, and the function
// returns nothing, so the ABI matches the JNI signature. The object is kept only through a
// global reference the jni crate creates. Every panic, including a panic-on-drop payload, is
// contained before returning to Java.
#[unsafe(export_name = "Java_org_opengrimoire_ganbaru_mobile_sync_SyncNative_registerKeystore")]
pub extern "system" fn native_sync_register_keystore<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    keystore: jni::objects::JObject<'local>,
) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if let Err(error) = crate::vault::key_protection::android::register(&mut env, &keystore) {
            eprintln!("background sync: register the key store: {error}");
        }
    }));
    if let Err(payload) = result {
        // A panic payload can itself panic on drop. Keep unwinding out of JNI.
        std::mem::forget(payload);
    }
}

/// The scheduling state the background sync plugin needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BackgroundConfig {
    /// This device syncs the active vault with a coordinator, so background work is scheduled.
    pub(crate) enrolled: bool,
    /// Local changes wait to be exchanged.
    pub(crate) pending: bool,
    /// The sync space uses a relay, so relay passes run on any connected network.
    pub(crate) relay: bool,
    pub(crate) config_dir: PathBuf,
}

impl BackgroundConfig {
    /// The state for a device whose enrollment is `enrolled` and whose status is `view`. Relay work
    /// is scheduled while the last pass ran a relay step, which an unpaused pass of an enabled
    /// space whose server configuration names a relay does.
    pub(crate) fn of(enrolled: bool, view: &SyncStatusView, config_dir: PathBuf) -> Self {
        Self {
            enrolled,
            pending: view.pending_local_changes > 0,
            relay: view.relay.is_some(),
            config_dir,
        }
    }
}

/// The latest state the app wants the plugin to hold.
#[cfg(target_os = "android")]
static DESIRED_CONFIG: Mutex<Option<BackgroundConfig>> = Mutex::new(None);
/// The state the plugin last accepted. Its lock also orders deliveries.
#[cfg(target_os = "android")]
static DELIVERED_CONFIG: Mutex<Option<BackgroundConfig>> = Mutex::new(None);

/// Stores `next` and reports whether it differs from what `desired` held.
fn take_change(desired: &Mutex<Option<BackgroundConfig>>, next: BackgroundConfig) -> bool {
    let Ok(mut desired) = desired.lock() else {
        return false;
    };
    if desired.as_ref() == Some(&next) {
        return false;
    }
    *desired = Some(next);
    true
}

/// Sends the latest desired state when the plugin does not hold it yet, so deliveries that run
/// out of order never leave an older state in place. A failed send clears the desired state, so
/// the next status publication retries.
fn deliver_latest(
    desired: &Mutex<Option<BackgroundConfig>>,
    delivered: &Mutex<Option<BackgroundConfig>>,
    send: impl FnOnce(&BackgroundConfig) -> Result<(), String>,
) -> Result<(), String> {
    let mut delivered = delivered
        .lock()
        .map_err(|_| "background sync delivery state is unavailable".to_string())?;
    let latest = desired
        .lock()
        .map_err(|_| "background sync desired state is unavailable".to_string())?
        .clone();
    let Some(latest) = latest else {
        return Ok(());
    };
    if delivered.as_ref() == Some(&latest) {
        return Ok(());
    }
    match send(&latest) {
        Ok(()) => {
            *delivered = Some(latest);
            Ok(())
        }
        Err(error) => {
            if let Ok(mut desired) = desired.lock()
                && desired.as_ref() == Some(&latest)
            {
                *desired = None;
            }
            Err(error)
        }
    }
}

/// Tells the background sync plugin the state at startup, before the service publishes a status,
/// so a device that is no longer enrolled cancels work scheduled by an earlier process.
#[cfg(target_os = "android")]
pub(crate) fn configure_background_at_start<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    configure_background(app, &SyncStatusView::default());
}

/// Tells the background sync plugin the enrollment state, whether changes are pending, and the app
/// config directory, when any of them changed since the last call. The plugin call blocks on the
/// Android main thread, so it runs on the blocking pool.
#[cfg(target_os = "android")]
pub(crate) fn configure_background<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    view: &SyncStatusView,
) {
    use super::host::SyncHost;
    use ganbaru_mobile_sync::MobileSyncExt;
    let host = super::host::AppHost::of(app);
    let config = match (host.sync_enabled(), host.config_dir()) {
        (Ok(enrolled), Ok(config_dir)) => BackgroundConfig::of(enrolled, view, config_dir),
        (Err(error), _) | (_, Err(error)) => {
            eprintln!("background sync configuration: {error}");
            return;
        }
    };
    if !take_change(&DESIRED_CONFIG, config) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let delivered = deliver_latest(&DESIRED_CONFIG, &DELIVERED_CONFIG, |config| {
            app.mobile_sync()
                .ok_or_else(|| "the background sync plugin is not registered".to_string())?
                .configure(
                    config.enrolled,
                    config.pending,
                    config.relay,
                    &config.config_dir,
                )
        });
        if let Err(error) = delivered {
            eprintln!("{error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::status::{SyncPhase, SyncStatusView};

    fn store() -> PassInputs {
        PassInputs::new()
    }

    fn pass(state: SyncState, role: Option<SyncRole>, delegated: bool) -> HeadlessPass {
        let mut status = SyncStatusView::default();
        status.set_phase(match state {
            SyncState::Off => SyncPhase::Off,
            SyncState::Idle => SyncPhase::Idle,
            SyncState::Syncing => SyncPhase::Syncing,
            SyncState::Paused => SyncPhase::Paused,
            SyncState::WaitingForIdentity => SyncPhase::WaitingForIdentity,
            SyncState::Offline => SyncPhase::offline("unreachable"),
            SyncState::Error => SyncPhase::error("failed", None),
        });
        status.role = role;
        HeadlessPass {
            status,
            delegated,
            more: false,
        }
    }

    fn config_dir() -> JavaText {
        JavaText::Text("/data/user/0/org.opengrimoire.ganbaru/files".to_string())
    }

    fn pin() -> CoordinatorPin {
        CoordinatorPin {
            device_id: "coordinator".to_string(),
            device_label: None,
            endpoint: "192.168.1.20:43821".to_string(),
            vault_id: "vault".to_string(),
            certificate_fingerprint: "ab".repeat(32),
            last_endpoint: None,
            reported_endpoints: Vec::new(),
            charter: None,
        }
    }

    /// The vault's discovery key in these tests, 32 bytes of 7.
    fn keys() -> Vec<DiscoveryKey> {
        vec![DiscoveryKey::from_bytes([7; 32])]
    }

    fn run(records: JavaText, result: Result<HeadlessPass, String>) -> serde_json::Value {
        let mut result = Some(result);
        let json = run_pass_with(
            &store(),
            config_dir(),
            records,
            |_| result.take().expect("one pass"),
            |_| Ok(vec!["name".to_string()]),
            |_| None,
        );
        serde_json::from_str(&json).expect("result JSON")
    }

    fn outcome(records: JavaText, result: Result<HeadlessPass, String>) -> String {
        run(records, result)["outcome"]
            .as_str()
            .expect("outcome")
            .to_string()
    }

    #[test]
    fn pass_states_map_to_the_outcomes_the_worker_acts_on() {
        let cases = [
            (
                pass(SyncState::Idle, Some(SyncRole::Client), false),
                "synced",
            ),
            (pass(SyncState::Idle, Some(SyncRole::Hub), false), "idle"),
            (pass(SyncState::Off, None, false), "idle"),
            (
                pass(SyncState::Paused, Some(SyncRole::Client), false),
                "idle",
            ),
            (
                pass(SyncState::WaitingForIdentity, Some(SyncRole::Client), false),
                "idle",
            ),
            (
                pass(SyncState::Offline, Some(SyncRole::Client), false),
                "unreachable",
            ),
            (
                pass(SyncState::Error, Some(SyncRole::Client), false),
                "failed",
            ),
            (
                pass(SyncState::Idle, Some(SyncRole::Client), true),
                "delegated",
            ),
            (
                pass(SyncState::Offline, Some(SyncRole::Client), true),
                "unreachable",
            ),
            (
                pass(SyncState::Error, Some(SyncRole::Client), true),
                "failed",
            ),
        ];
        for (result, expected) in cases {
            assert_eq!(outcome(JavaText::Null, Ok(result)), expected);
        }
        assert_eq!(
            outcome(JavaText::Null, Err("vault is busy".to_string())),
            "failed"
        );
    }

    #[test]
    fn only_an_unreachable_coordinator_carries_discovery_names() {
        let unreachable = run(
            JavaText::Null,
            Ok(pass(SyncState::Offline, Some(SyncRole::Client), false)),
        );
        assert_eq!(
            unreachable,
            serde_json::json!({ "outcome": "unreachable", "discoveryNames": ["name"] })
        );
        let synced = run(
            JavaText::Null,
            Ok(pass(SyncState::Idle, Some(SyncRole::Client), false)),
        );
        assert_eq!(
            synced,
            serde_json::json!({ "outcome": "synced", "discoveryNames": [] })
        );
        let unnamed = run_pass_with(
            &store(),
            config_dir(),
            JavaText::Null,
            |_| Ok(pass(SyncState::Offline, Some(SyncRole::Client), false)),
            |_| Err("pairing state is unreadable".to_string()),
            |_| None,
        );
        assert_eq!(unnamed, r#"{"outcome":"unreachable","discoveryNames":[]}"#);
    }

    #[test]
    fn phone_notices_ride_only_on_passes_that_read_the_vault() {
        let with_notices = |result: Result<HeadlessPass, String>| {
            let mut result = Some(result);
            let json = run_pass_with(
                &store(),
                config_dir(),
                JavaText::Null,
                |_| result.take().expect("one pass"),
                |_| Ok(Vec::new()),
                |_| {
                    Some(crate::notifications::phone::PhoneNotices {
                        channel_name: "Messages".to_string(),
                        ..Default::default()
                    })
                },
            );
            serde_json::from_str::<serde_json::Value>(&json).expect("result JSON")
        };
        for result in [
            Ok(pass(SyncState::Idle, Some(SyncRole::Client), false)),
            Ok(pass(SyncState::Idle, Some(SyncRole::Client), true)),
        ] {
            let json = with_notices(result);
            assert_eq!(json["phoneNotices"]["channelName"], "Messages");
            assert_eq!(json["phoneNotices"]["items"], serde_json::json!([]));
        }
        for result in [
            Ok(pass(SyncState::Offline, Some(SyncRole::Client), false)),
            Err("failed".to_string()),
        ] {
            assert!(with_notices(result).get("phoneNotices").is_none());
        }
    }

    #[test]
    fn passes_continue_a_bounded_exchange_up_to_the_pass_limit() {
        let continuing = |delegated| HeadlessPass {
            more: true,
            ..pass(SyncState::Idle, Some(SyncRole::Client), delegated)
        };
        let mut calls = 0;
        let json = run_pass_with(
            &store(),
            config_dir(),
            JavaText::Null,
            |_| {
                calls += 1;
                Ok(continuing(false))
            },
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(calls, MAX_PASSES);
        assert_eq!(json, r#"{"outcome":"synced","discoveryNames":[]}"#);

        let mut calls = 0;
        run_pass_with(
            &store(),
            config_dir(),
            JavaText::Null,
            |_| {
                calls += 1;
                Ok(if calls == 2 {
                    pass(SyncState::Idle, Some(SyncRole::Client), false)
                } else {
                    continuing(false)
                })
            },
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(calls, 2);

        let mut calls = 0;
        let json = run_pass_with(
            &store(),
            config_dir(),
            JavaText::Null,
            |_| {
                calls += 1;
                Ok(continuing(true))
            },
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(calls, 1);
        assert_eq!(json, r#"{"outcome":"delegated","discoveryNames":[]}"#);
    }

    #[test]
    fn invalid_config_directories_fail_without_running_a_pass() {
        let too_long = format!("/{}", "a".repeat(MAX_CONFIG_DIR_BYTES));
        for config_dir in [
            JavaText::Null,
            JavaText::TooLong,
            JavaText::Text(String::new()),
            JavaText::Text("relative/config".to_string()),
            JavaText::Text("/data/../etc".to_string()),
            JavaText::Text("/data/\0config".to_string()),
            JavaText::Text(too_long),
        ] {
            let json = run_pass_with(
                &store(),
                config_dir,
                JavaText::Null,
                |_| panic!("an invalid config directory must not run a pass"),
                |_| Ok(Vec::new()),
                |_| None,
            );
            assert_eq!(json, r#"{"outcome":"failed","discoveryNames":[]}"#);
        }
        let longest = format!("/{}", "a".repeat(MAX_CONFIG_DIR_BYTES - 1));
        assert!(parse_config_dir(&longest).is_ok());
    }

    #[test]
    fn records_beyond_their_bounds_or_shape_fail_without_running_a_pass() {
        let record = r#"{"instanceName":"tag","port":43821,"addresses":["192.168.1.20"]}"#;
        let too_many = format!("[{}]", vec![record; MAX_RECORDS + 1].join(","));
        let too_large = format!(
            r#"[{{"instanceName":"tag","port":1,"addresses":[],"version":"{}"}}]"#,
            "v".repeat(MAX_RECORDS_BYTES)
        );
        for records in [
            JavaText::TooLong,
            JavaText::Text(too_many),
            JavaText::Text(too_large),
            JavaText::Text("{}".to_string()),
            JavaText::Text("[1]".to_string()),
            JavaText::Text(r#"[{"instanceName":"tag","port":70000,"addresses":[]}]"#.to_string()),
            JavaText::Text(
                r#"[{"instanceName":"tag","port":1,"addresses":[],"extra":true}]"#.to_string(),
            ),
        ] {
            let json = run_pass_with(
                &store(),
                config_dir(),
                records,
                |_| panic!("invalid records must not run a pass"),
                |_| Ok(Vec::new()),
                |_| None,
            );
            assert_eq!(json, r#"{"outcome":"failed","discoveryNames":[]}"#);
        }
        let most = format!("[{}]", vec![record; MAX_RECORDS].join(","));
        assert_eq!(parse_records(&most).expect("records").len(), MAX_RECORDS);
    }

    #[test]
    fn records_with_invalid_fields_are_dropped_and_unparsable_addresses_skipped() {
        let records = parse_records(
            r#"[
                {"instanceName":"","port":1,"addresses":["192.168.1.20"]},
                {"instanceName":"tag","port":0,"addresses":["192.168.1.20"]},
                {"instanceName":"tag\u0007","port":1,"addresses":["192.168.1.20"]},
                {"instanceName":"tag","port":1,"addresses":["192.168.1.20"],"version":"vvvvvvvvvvvvvvvvv"},
                {"instanceName":"tag","port":1,"addresses":["1.1.1.1","1.1.1.2","1.1.1.3","1.1.1.4","1.1.1.5","1.1.1.6","1.1.1.7","1.1.1.8","1.1.1.9"]},
                {"instanceName":"kept","port":43821,"addresses":["fe80::1%wlan0","not an address","10.0.0.4"],"version":"1"}
            ]"#,
        )
        .expect("records");
        assert_eq!(
            records,
            vec![DiscoveredRecord {
                instance_name: "kept".to_string(),
                port: 43_821,
                addresses: vec!["10.0.0.4".parse().expect("address")],
                version: Some("1".to_string()),
            }]
        );
        let long_name = format!(
            r#"[{{"instanceName":"{}","port":1,"addresses":[]}}]"#,
            "a".repeat(MAX_INSTANCE_NAME_BYTES + 1)
        );
        assert!(parse_records(&long_name).expect("records").is_empty());
    }

    #[test]
    fn provided_records_reach_the_dialer_only_during_the_pass() {
        let store = store();
        let pin = pin();
        let now = unix_now();
        let name = discovery_names(&keys(), &pin, now)[1].clone();
        let records = format!(
            r#"[
                {{"instanceName":"{name}","port":43821,"addresses":["192.168.1.30"],"version":"1"}},
                {{"instanceName":"stranger","port":43821,"addresses":["192.168.1.40"],"version":"1"}}
            ]"#
        );
        let mut seen = Vec::new();
        run_pass_with(
            &store,
            config_dir(),
            JavaText::Text(records),
            |_| {
                seen = provided_endpoints_in(&store, &keys(), &pin, now);
                Ok(pass(SyncState::Idle, Some(SyncRole::Client), false))
            },
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(seen, vec!["192.168.1.30:43821".parse().expect("endpoint")]);
        assert!(store.records.lock().expect("store").is_empty());
        assert!(provided_endpoints_in(&store, &keys(), &pin, now).is_empty());
    }

    #[test]
    fn a_relay_run_shows_its_network_to_the_pass_only_while_it_runs() {
        let store = store();
        for (input, expected) in [
            (r#"{"relay":{"metered":true}}"#, Some(true)),
            (r#" {"relay":{"metered":false}}"#, Some(false)),
            ("[]", None),
        ] {
            let mut seen = None;
            let json = run_pass_with(
                &store,
                config_dir(),
                JavaText::Text(input.to_string()),
                |_| {
                    seen = *store.metered.lock().expect("metered");
                    Ok(pass(SyncState::Idle, Some(SyncRole::Client), false))
                },
                |_| Ok(Vec::new()),
                |_| None,
            );
            assert_eq!(json, r#"{"outcome":"synced","discoveryNames":[]}"#);
            assert_eq!(seen, expected, "{input}");
            assert_eq!(*store.metered.lock().expect("metered"), None);
        }
    }

    #[test]
    fn malformed_relay_inputs_refuse_the_pass() {
        for input in [
            r#"{"relay":{}}"#.to_string(),
            r#"{"relay":{"metered":"yes"}}"#.to_string(),
            r#"{"relay":{"metered":true,"extra":1}}"#.to_string(),
            r#"{"relay":{"metered":true},"records":[]}"#.to_string(),
            r#"{"metered":true}"#.to_string(),
            format!(
                r#"{{"relay":{{"metered":true}}}}{}"#,
                " ".repeat(MAX_RECORDS_BYTES)
            ),
        ] {
            let json = run_pass_with(
                &store(),
                config_dir(),
                JavaText::Text(input),
                |_| panic!("an invalid relay input must not run a pass"),
                |_| Ok(Vec::new()),
                |_| None,
            );
            assert_eq!(json, r#"{"outcome":"failed","discoveryNames":[]}"#);
        }
    }

    #[test]
    fn without_published_keys_no_provided_record_matches() {
        let store = store();
        let pin = pin();
        let name = discovery_names(&keys(), &pin, unix_now())[1].clone();
        *store.records.lock().expect("store") = vec![DiscoveredRecord {
            instance_name: name,
            port: 43_821,
            addresses: vec!["192.168.1.30".parse().expect("address")],
            version: Some("1".to_string()),
        }];
        assert!(discovery_names(&[], &pin, unix_now()).is_empty());
        assert!(provided_endpoints_in(&store, &[], &pin, unix_now()).is_empty());
    }

    #[test]
    fn a_rotated_key_still_matches_the_previous_one_while_browsed() {
        let store = store();
        let pin = pin();
        let now = unix_now();
        let previous = discovery_names(&keys(), &pin, now)[1].clone();
        *store.records.lock().expect("store") = vec![DiscoveredRecord {
            instance_name: previous,
            port: 43_821,
            addresses: vec!["192.168.1.30".parse().expect("address")],
            version: Some("1".to_string()),
        }];
        let current = DiscoveryKey::from_bytes([8; 32]);
        assert!(
            provided_endpoints_in(&store, std::slice::from_ref(&current), &pin, now).is_empty()
        );
        let both = [current, DiscoveryKey::from_bytes([7; 32])];
        assert_eq!(
            provided_endpoints_in(&store, &both, &pin, now),
            vec!["192.168.1.30:43821".parse().expect("endpoint")]
        );
    }

    #[test]
    fn discovery_names_are_the_tags_the_coordinator_advertises() {
        let pin = pin();
        let hour_start = 478_000 * 3600;
        let names = discovery_names(&keys(), &pin, hour_start);
        let fingerprint =
            decode_certificate_fingerprint(&pin.certificate_fingerprint).expect("fingerprint");
        let advertised = discovery::advertisement(
            &DiscoveryKey::from_bytes([7; 32]),
            &fingerprint,
            43_821,
            &[],
            hour_start,
        );
        assert_eq!(names.len(), 3);
        assert_eq!(names[1], advertised.instance_name);
    }

    #[test]
    fn a_pass_thread_returns_the_result_and_reports_a_panic_as_an_error() {
        assert_eq!(on_pass_thread(|| Ok::<_, String>(7)), Ok(7));
        assert_eq!(
            on_pass_thread(|| Err::<u8, _>("refused".to_string())),
            Err("refused".to_string())
        );
        let panicked = on_pass_thread(|| -> Result<u8, String> { panic!("pass failed") });
        assert_eq!(panicked, Err("the background pass panicked".to_string()));
        let large = on_pass_thread(|| {
            // A frame larger than the 1 MiB some JNI threads have fits the pass thread.
            // The frame is touched through a reference so a debug build does not copy it.
            let mut frame = [1_u8; 1280 * 1024];
            let frame = std::hint::black_box(&mut frame);
            Ok::<_, String>(frame.iter().map(|byte| usize::from(*byte)).sum::<usize>())
        });
        assert_eq!(large, Ok(1280 * 1024));
    }

    #[test]
    fn panics_and_panicking_payload_destructors_report_failed() {
        struct PanicOnDrop;
        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                panic!("payload destructor must not run across JNI");
            }
        }
        let failed = r#"{"outcome":"failed","discoveryNames":[]}"#;
        let store = store();
        let json = run_pass_with(
            &store,
            config_dir(),
            JavaText::Text("[]".to_string()),
            |_| panic!("pass failed"),
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(json, failed);
        let json = run_pass_with(
            &store,
            config_dir(),
            JavaText::Null,
            |_| std::panic::panic_any(PanicOnDrop),
            |_| Ok(Vec::new()),
            |_| None,
        );
        assert_eq!(json, failed);
        let json = run_pass_with(
            &store,
            config_dir(),
            JavaText::Null,
            |_| Ok(pass(SyncState::Offline, Some(SyncRole::Client), false)),
            |_| panic!("names failed"),
            |_| None,
        );
        assert_eq!(json, failed);
        assert!(store.records.lock().expect("store").is_empty());
    }

    #[test]
    fn relay_work_is_scheduled_only_while_passes_find_a_relay() {
        let without = SyncStatusView::default();
        let mut with = SyncStatusView::default();
        with.relay = Some(crate::sync::status::RelayDeliveryView::failed(
            crate::sync::status::RelayProblem::Unreachable,
            1,
            None,
        ));
        assert!(!BackgroundConfig::of(true, &without, PathBuf::from("/config")).relay);
        assert!(BackgroundConfig::of(true, &with, PathBuf::from("/config")).relay);
        let desired = Mutex::new(None);
        assert!(take_change(
            &desired,
            BackgroundConfig::of(true, &without, PathBuf::from("/config"))
        ));
        assert!(take_change(
            &desired,
            BackgroundConfig::of(true, &with, PathBuf::from("/config"))
        ));
    }

    #[test]
    fn deliveries_send_the_latest_state_once_and_retry_after_a_failure() {
        let desired = Mutex::new(None);
        let delivered = Mutex::new(None);
        let view = SyncStatusView::default();
        let enrolled = BackgroundConfig::of(true, &view, PathBuf::from("/config"));
        let unenrolled = BackgroundConfig::of(false, &view, PathBuf::from("/config"));
        let mut sent = Vec::new();

        assert_eq!(
            deliver_latest(&desired, &delivered, |_| panic!("nothing to send")),
            Ok(())
        );
        assert!(take_change(&desired, enrolled.clone()));
        assert!(take_change(&desired, unenrolled.clone()));
        deliver_latest(&desired, &delivered, |config| {
            sent.push(config.clone());
            Ok(())
        })
        .expect("first delivery");
        deliver_latest(&desired, &delivered, |_| panic!("already delivered"))
            .expect("second delivery");
        assert_eq!(sent, vec![unenrolled.clone()]);

        assert!(take_change(&desired, enrolled.clone()));
        let failed = deliver_latest(&desired, &delivered, |_| Err("plugin failed".to_string()));
        assert_eq!(failed, Err("plugin failed".to_string()));
        assert_eq!(*delivered.lock().expect("delivered"), Some(unenrolled));
        assert!(take_change(&desired, enrolled.clone()));
        deliver_latest(&desired, &delivered, |config| {
            sent.push(config.clone());
            Ok(())
        })
        .expect("retried delivery");
        assert_eq!(sent.last(), Some(&enrolled));
    }

    #[test]
    fn background_configuration_is_sent_only_when_it_changes() {
        let sent = Mutex::new(None);
        let mut view = SyncStatusView::default();
        let dir = PathBuf::from("/config");
        assert!(take_change(
            &sent,
            BackgroundConfig::of(true, &view, dir.clone())
        ));
        view.set_phase(SyncPhase::Syncing);
        assert!(!take_change(
            &sent,
            BackgroundConfig::of(true, &view, dir.clone())
        ));
        view.pending_local_changes = 3;
        assert!(take_change(
            &sent,
            BackgroundConfig::of(true, &view, dir.clone())
        ));
        view.pending_local_changes = 5;
        assert!(!take_change(
            &sent,
            BackgroundConfig::of(true, &view, dir.clone())
        ));
        assert!(take_change(&sent, BackgroundConfig::of(false, &view, dir)));
        assert!(take_change(
            &sent,
            BackgroundConfig::of(false, &view, PathBuf::from("/other"))
        ));
    }
}
