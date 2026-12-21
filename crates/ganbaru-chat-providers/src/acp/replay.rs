//! Replay hooks for the ACP driver: a driver over a replay connection and the reader check.

use super::driver::AcpProviderDriver;
use super::executable::AcpProviderAbout;
use super::profile::AcpProfile;
use super::transport::{AcpRpcConnection, read_bounded_line};
use crate::ProviderDriver;
use crate::models::*;
use crate::replay::runner::{ReplayConnection, ReplaySetup, one_shot, organizational_mcp};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tokio::io::BufReader;

/// An ACP driver of `profile` whose next session runs over `connection`, reporting the
/// transcript's CLI version as the probed one.
pub(crate) fn replay_driver(
    profile: &'static AcpProfile,
    setup: &ReplaySetup<'_>,
    connection: ReplayConnection,
) -> ChatResult<Box<dyn ProviderDriver>> {
    let mut driver = AcpProviderDriver::new(profile, replay_configuration(profile, setup))?;
    let version = setup.cli_version.to_string();
    let take = one_shot(AcpRpcConnection::from_test_io(
        connection.reader,
        connection.writer,
    ));
    driver.set_connection_factory(Arc::new(move |_| {
        Ok((
            take()?,
            AcpProviderAbout {
                version: version.clone(),
                account_label: None,
                authenticated: Some(true),
            },
        ))
    }));
    Ok(Box::new(driver))
}

/// An ACP driver of `profile` that spawns `executable` with `environment`, for recording a real
/// CLI through the fake CLI's record mode.
pub(crate) fn recording_driver(
    profile: &'static AcpProfile,
    setup: &ReplaySetup<'_>,
    executable: &Path,
    environment: BTreeMap<String, String>,
) -> ChatResult<Box<dyn ProviderDriver>> {
    let mut configuration = replay_configuration(profile, setup);
    configuration.executable = executable.to_string_lossy().into_owned();
    configuration.environment.extend(environment);
    Ok(Box::new(AcpProviderDriver::new(profile, configuration)?))
}

/// The instance a replay of `profile` runs: Grok signs in with its cached token rather than an
/// API key from the test process, the other vendors with the sign-in their CLI saved, and a generic agent offers no authentication method.
fn replay_configuration(
    profile: &'static AcpProfile,
    setup: &ReplaySetup<'_>,
) -> ProviderInstanceConfig {
    let mut configuration = match profile.family.id {
        "grok" => {
            let mut configuration = super::tests::support::configuration(setup.home);
            configuration.instance_id = ProviderInstanceId::new("grok-instance-1".to_string())
                .expect("the replay instance id is valid");
            configuration.label = "Grok".to_string();
            configuration
                .environment
                .insert("XAI_API_KEY".to_string(), String::new());
            configuration
        }
        "google" => super::tests::support::google_configuration(setup.home),
        "github" => super::tests::support::github_configuration(setup.home),
        "kiro" => super::tests::support::kiro_configuration(setup.home),
        "meta" => super::tests::support::meta_configuration(setup.home),
        _ => super::tests::support::generic_configuration(setup.home, None),
    };
    if setup.organizational {
        configuration.internal_mcp = Some(organizational_mcp());
    }
    configuration
}

/// Every frame the ACP JSON Lines reader splits out of `bytes`, parsed.
pub(crate) async fn read_jsonl_frames(bytes: &[u8]) -> Vec<Value> {
    let mut reader = BufReader::new(bytes);
    let mut frames = Vec::new();
    while let Ok(Some(line)) = read_bounded_line(&mut reader).await {
        frames.push(serde_json::from_slice(&line).expect("each line is one JSON frame"));
    }
    frames
}
