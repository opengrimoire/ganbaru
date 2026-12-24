//! The relay step of a sync pass: one pass against the relay a space's server configuration
//! names, how large an asset file it moves on the current network, and how its outcome is
//! recorded in the sync status. The personal space records it in the status view; each shared
//! space records it in its own space status.

use super::host::SyncHost;
use super::status::{RelayDeliveryView, SyncStatusView};
use super::{RELAY_LOOPBACK, ServiceState, Session, acquire, blocking};
use crate::assets::AssetStore;
use crate::now_ms;
use crate::peer_builds::RelayBuildNote;
use crate::quarantine::Quarantine;
use crate::records::RecordExchange;
use crate::relay::{
    METERED_MAX_ASSET_BYTES, ProposalRole, RelayError, RelayHold, RelayLimits, RelayPass,
    RelayProblem, RelaySession, RelayTarget, RelayedProposal, UNMETERED_MAX_ASSET_BYTES,
};
use crate::writer::ActiveWriter;
use std::sync::Arc;

/// The largest asset file a relay pass of `host` moves: large files only on a network the host
/// does not report as metered.
fn relay_asset_bound<H: SyncHost>(host: &H) -> u32 {
    if host.relay_metered() {
        METERED_MAX_ASSET_BYTES
    } else {
        UNMETERED_MAX_ASSET_BYTES
    }
}

/// The relay status a pass `outcome` leaves. A failure stays a present relay status, which
/// keeps the Android relay worker scheduled while the space names a relay. `previous` is the
/// status of the pass before this one. Returns the status and the log text behind its problem.
fn relay_outcome(
    outcome: Result<RelayPass, RelayError>,
    previous: Option<&RelayDeliveryView>,
) -> (RelayDeliveryView, Option<String>) {
    let (now, clock) = match now_ms() {
        Ok(now) => (now, None),
        Err(error) => (0, Some(RelayError::from(error))),
    };
    match (outcome, clock) {
        (Ok(pass), None) => (RelayDeliveryView::of(&pass, now, previous), pass.detail),
        (Err(error), _) | (Ok(_), Some(error)) => (
            RelayDeliveryView::failed(error.problem, now, previous),
            Some(error.detail),
        ),
    }
}

/// What one relay step of a space left.
pub(super) struct RelayStep {
    /// The relay status, `None` when the space names no relay.
    pub(super) status: Option<RelayDeliveryView>,
    /// Whether the relay holds more to move.
    pub(super) more: bool,
    /// The proposals the relay served this device as the anchor.
    #[cfg_attr(mobile, allow(dead_code))]
    pub(super) proposals: Vec<RelayedProposal>,
    /// What the pass learned about the relay build.
    pub(super) build: RelayBuildNote,
}

/// Runs one relay pass of the session's space while its server configuration names a relay,
/// with `writer`, the active writer of that space. Every relay fault, local or remote, is
/// reported in the returned status rather than failing the pass, so LAN exchange continues and
/// the relay status stays present while a relay is configured. `previous` is the status of the
/// pass before this one. While `hold` holds the relay, the step leaves it alone and keeps
/// `previous`.
pub(super) async fn relay_step<H: SyncHost>(
    session: &Session<'_, H>,
    records: &RecordExchange,
    writer: &Option<ActiveWriter>,
    previous: Option<&RelayDeliveryView>,
    hold: &mut RelayHold,
    proposals: ProposalRole,
) -> RelayStep {
    let target = match relay_target(session).await {
        Ok(Some(target)) => target,
        Ok(None) => {
            return RelayStep {
                status: None,
                more: false,
                proposals: Vec::new(),
                build: RelayBuildNote::Unconfigured,
            };
        }
        Err(error) => {
            let (status, detail) = relay_outcome(Err(error.into()), previous);
            if let Some(detail) = detail {
                eprintln!("sync relay: {detail}");
            }
            return RelayStep {
                status: Some(status),
                more: false,
                proposals: Vec::new(),
                build: RelayBuildNote::Unknown,
            };
        }
    };
    if let Some(previous) = previous
        && hold.holds(&target, now_ms().unwrap_or(0))
    {
        return RelayStep {
            status: Some(previous.clone()),
            more: false,
            proposals: Vec::new(),
            build: RelayBuildNote::Unknown,
        };
    }
    let mut pass = RelayPass::default();
    let outcome = run_relay(session, records, writer, &target, proposals, &mut pass).await;
    let proposals = std::mem::take(&mut pass.proposals);
    let more = outcome.is_ok() && pass.more;
    // A relay that authenticated reports its version even when the pass failed later; one
    // that completed without a version runs a build that has none.
    let build = match pass.server_version.clone() {
        Some(version) => RelayBuildNote::Reached {
            fingerprint: target.certificate_fingerprint,
            version: Some(version),
        },
        None if outcome.is_ok() => RelayBuildNote::Reached {
            fingerprint: target.certificate_fingerprint,
            version: None,
        },
        None => RelayBuildNote::Unknown,
    };
    let (status, detail) = relay_outcome(outcome.map(|()| pass), previous);
    // A relay that keeps answering with the same problem is logged once.
    if hold.record(&target, status.problem, status.last_pass_at_ms)
        && let Some(detail) = detail
    {
        eprintln!("sync relay: {detail}");
    }
    RelayStep {
        status: Some(status),
        more,
        proposals,
        build,
    }
}

impl ServiceState {
    /// Runs the relay step of the personal space and records what it moved in `view`. Returns
    /// whether the relay holds more to move.
    pub(super) async fn relay_pass<H: SyncHost>(
        &mut self,
        session: &Session<'_, H>,
        view: &mut SyncStatusView,
    ) -> bool {
        // `self.view` still holds the status the previous pass published.
        let previous = self.view.relay.as_ref();
        let step = relay_step(
            session,
            &self.records,
            &self.writer,
            previous,
            &mut self.relay_hold,
            ProposalRole::Idle,
        )
        .await;
        view.relay = step.status;
        view.version_notes.note_relay_build(step.build);
        step.more
    }
}

/// The relay the selected chain names, `None` when the space has no relay.
pub(super) async fn relay_target<H: SyncHost>(
    session: &Session<'_, H>,
) -> Result<Option<RelayTarget>, String> {
    let mut conn = acquire(&session.pool).await?;
    let authorization = session
        .engine
        .authorization(&mut conn, &session.ctx)
        .await
        .map_err(|error| format!("read sync authorization: {error}"))?;
    Ok(authorization.as_ref().and_then(RelayTarget::of))
}

/// Prepares this installation's relay session of the session's space and runs one pass against
/// `target`, which records what it did in `pass` even when it ends in an error.
async fn run_relay<H: SyncHost>(
    session: &Session<'_, H>,
    records: &RecordExchange,
    writer: &Option<ActiveWriter>,
    target: &RelayTarget,
    proposals: ProposalRole,
    pass: &mut RelayPass,
) -> Result<(), RelayError> {
    let holder = writer
        .as_ref()
        .and_then(ActiveWriter::space_keys)
        .ok_or_else(|| {
            RelayError::new(RelayProblem::NoKeys, "this device holds no space keys yet")
        })?;
    let vault_id = session.host.active_vault_id()?;
    let own_device_id = session.host.pairing().device_id()?;
    let admin = session.stored_admin_key().await?;
    let path = session.files.quarantine_path();
    let quarantine = blocking(move || Quarantine::load(&path)).await?;
    let assets: Arc<dyn AssetStore> = session.host.asset_store(&vault_id)?;
    let own_writers = writer
        .as_ref()
        .map(ActiveWriter::own_writers)
        .unwrap_or_default();
    let relay = RelaySession {
        engine: &session.engine,
        pool: &session.pool,
        ctx: &session.ctx,
        own_device_id: &own_device_id,
        records,
        holder: holder.as_ref(),
        admin: admin.as_ref(),
        own_writers: &own_writers,
        quarantined: quarantine.devices(),
        assets: Some(&assets),
        proposals,
        limits: RelayLimits {
            max_bytes: crate::client::MAX_EXCHANGE_BYTES,
            max_asset_bytes: relay_asset_bound(session.host),
            loopback: RELAY_LOOPBACK,
        },
    };
    relay.pass(target, pass).await
}
