//! Replay hooks for the Pi driver.

use super::PiProviderDriver;
use super::transport::PiRpcConnection;
use crate::ProviderDriver;
use crate::models::*;
use crate::replay::runner::{ReplayConnection, ReplaySetup, one_shot, organizational_mcp};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// The value that the extension repeats in every transcript.
const READY_NONCE: &str = "nonce-1";

/// A Pi driver whose next session runs over `connection`.
pub(crate) fn replay_driver(
    setup: &ReplaySetup<'_>,
    connection: ReplayConnection,
) -> ChatResult<Box<dyn ProviderDriver>> {
    let mut configuration = super::tests::configuration(setup.home);
    if setup.organizational {
        configuration.internal_mcp = Some(organizational_mcp());
    }
    let mut driver = PiProviderDriver::new(configuration)?;
    let take = one_shot(PiRpcConnection::from_test_io(
        connection.reader,
        connection.writer,
    ));
    driver.set_connection_factory(Arc::new(move |_| Ok((take()?, READY_NONCE.to_string()))));
    Ok(Box::new(driver))
}

/// A Pi driver that spawns `executable` with `environment`, for recording a real CLI through the
/// fake CLI's record mode.
pub(crate) fn recording_driver(
    setup: &ReplaySetup<'_>,
    executable: &Path,
    environment: BTreeMap<String, String>,
) -> ChatResult<Box<dyn ProviderDriver>> {
    let mut configuration = super::tests::configuration(setup.home);
    configuration.executable = executable.to_string_lossy().into_owned();
    configuration.environment = environment;
    if setup.organizational {
        configuration.internal_mcp = Some(organizational_mcp());
    }
    Ok(Box::new(PiProviderDriver::new(configuration)?))
}
