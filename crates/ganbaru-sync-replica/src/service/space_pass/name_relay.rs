//! Naming the sharer's relay on a shared space: while the vault has a relay for sharing, see
//! [`relay_for_sharing`], the desktop that anchors a shared space with no server claims the
//! space on that relay on the authority of the personal space, then sequences the server
//! configuration that names it. The pass that founds a space runs this right after, and every
//! later pass runs it for a space that still names no server, so a claim that failed leaves the
//! space direct and is tried again.
//!
//! The claim and the configuration are two steps, and a pass that stops between them leaves a
//! claimed space the log does not name. The next claim is then refused as already claimed, and
//! the space is named only after the relay proved it holds this space's access key and this
//! desktop's admin key.

use super::{SpacePass, SpaceState, SpaceStatus, read_head};
use crate::authority;
use crate::now_ms;
use crate::outbox;
use crate::relay::{
    Claimant, RelayError, RelayProblem, RelayTarget, claim_space_authorized, holds_claim,
    live_admin_keys, relay_admin_set, relay_for_sharing,
};
use crate::service::host::SyncHost;
use crate::service::{RELAY_LOOPBACK, acquire};
use ganbaru_sync::{AuthorizationView, RelayKeys};
use ganbaru_sync_contracts::{Entry, Server, ServerConfig, SpaceKey};
use std::time::{Duration, Instant};

/// How long a fault that may pass on its own, such as an unreachable relay, holds the next
/// attempt back.
const FAULT_WAIT: Duration = Duration::from_secs(60);
/// How long a refusal that lasts until someone changes the relay holds the next attempt back.
const REFUSAL_WAIT: Duration = Duration::from_secs(60 * 60);

/// Why a shared space could not name the sharer's relay. The space stays direct meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayNamingProblem {
    /// The relay could not be used or a local step failed, with the fault.
    Fault(RelayProblem),
    /// The personal space already claimed as many spaces as the relay allows one claimant.
    ClaimLimit,
    /// The relay does not know this desktop as an admin of a space that may claim others.
    NotClaimant,
    /// The relay holds the space under a claim this desktop does not share.
    TakenByOther,
    /// The relay refuses the claim for another reason.
    Refused,
    /// The space's log refuses the server configuration.
    NotSequenced,
}

impl RelayNamingProblem {
    fn of_claim(problem: RelayProblem) -> Self {
        match problem {
            RelayProblem::ClaimLimit => Self::ClaimLimit,
            RelayProblem::AdminRefused => Self::NotClaimant,
            // The relay holds the space without accepting a key of it.
            RelayProblem::AccessRefused | RelayProblem::AlreadyClaimed => Self::TakenByOther,
            RelayProblem::Refused
            | RelayProblem::RelayNeedsUpdate
            | RelayProblem::DeviceNeedsUpdate => Self::Refused,
            other => Self::Fault(other),
        }
    }

    fn wait(self) -> Duration {
        match self {
            Self::Fault(problem) => problem.hold_ms().map_or(FAULT_WAIT, Duration::from_millis),
            Self::ClaimLimit
            | Self::NotClaimant
            | Self::TakenByOther
            | Self::Refused
            | Self::NotSequenced => REFUSAL_WAIT,
        }
    }
}

/// Where naming the relay on one space stands.
#[derive(Default)]
pub(super) enum RelayNaming {
    /// The next pass that may name the relay tries.
    #[default]
    Due,
    /// An attempt on the relay with this certificate failed. The same relay is not asked again
    /// before `until`; another relay is asked at once.
    Waiting {
        problem: RelayNamingProblem,
        relay: [u8; 32],
        until: Instant,
    },
}

impl RelayNaming {
    fn due(&self, server: &Server, now: Instant) -> bool {
        match self {
            Self::Due => true,
            Self::Waiting { relay, until, .. } => {
                *relay != server.certificate_fingerprint || now >= *until
            }
        }
    }

    pub(super) fn set(&mut self, naming: Self, status: &mut SpaceStatus) {
        status.relay_naming = match naming {
            Self::Due => None,
            Self::Waiting { problem, .. } => Some(problem),
        };
        *self = naming;
    }
}

/// A failed attempt: what it reports and the text the log keeps.
struct NamingError {
    problem: RelayNamingProblem,
    detail: String,
}

impl From<String> for NamingError {
    fn from(detail: String) -> Self {
        Self {
            problem: RelayNamingProblem::Fault(RelayProblem::Failed),
            detail,
        }
    }
}

impl From<RelayError> for NamingError {
    fn from(error: RelayError) -> Self {
        Self {
            problem: RelayNamingProblem::of_claim(error.problem),
            detail: error.detail,
        }
    }
}

/// The key a claim registers: the key of the log's epoch `key_epoch`, only while it is also the
/// newest one opened. An epoch behind the log's would claim the space under a key removed
/// devices may hold, and a newer one shows that the log moved since it was read.
pub(super) fn claim_key(keys: &RelayKeys, key_epoch: u32) -> Option<&SpaceKey> {
    keys.key(key_epoch)
        .filter(|key| keys.newest_epoch() == Some(key.epoch()))
}

/// The relay the shared space `view` should name: the relay for sharing of the personal log
/// `personal`, while `own_device_id` anchors the space, both logs take entries, no removal waits
/// for its key epoch, since a removed device holds the current one, and the space names no
/// server. A space that already names a server keeps it, since members that reach only that
/// server would not learn of another one.
pub(super) fn wanted_relay(
    personal: &AuthorizationView,
    view: &AuthorizationView,
    own_device_id: &str,
) -> Option<Server> {
    let takes_entries =
        |log: &AuthorizationView| log.closed_revision.is_none() && log.frozen_at.is_none();
    (view.anchor_device_id == own_device_id
        && view.server.is_none()
        && view.pending_removal.is_none()
        && takes_entries(view)
        && takes_entries(personal))
    .then(|| relay_for_sharing(personal))
    .flatten()
}

impl<H: SyncHost> SpacePass<'_, '_, H> {
    /// Names the sharer's relay on the space when it is due, see the module docs. A failure is
    /// kept in the space's state and never fails the pass. `relay_silent` carries an unreachable
    /// relay to the other spaces of the pass, so they do not each wait for it. Returns whether
    /// the configuration was sequenced.
    pub(super) async fn name_relay(&mut self, state: &mut SpaceState) -> Result<bool, String> {
        if !self.relay
            || !self.may_sequence
            || !self.moves_operations(state)
            || self.runtime.stopping(self.session.ctx.space)
        {
            return Ok(false);
        }
        let Some(view) = read_head(self.session).await?.view else {
            return Ok(false);
        };
        let Some((personal, server)) = self.personal_view.and_then(|personal| {
            wanted_relay(personal, &view, self.own_device_id).map(|server| (personal, server))
        }) else {
            state.naming.set(RelayNaming::Due, &mut state.status);
            return Ok(false);
        };
        if self.relay_silent || !state.naming.due(&server, Instant::now()) {
            return Ok(false);
        }
        match Box::pin(self.claim_and_name(state, personal, &view, &server)).await {
            Ok(named) => {
                state.naming.set(RelayNaming::Due, &mut state.status);
                Ok(named)
            }
            Err(NamingError { problem, detail }) => {
                eprintln!(
                    "sync: name the relay on space {}: {detail}",
                    self.session.ctx.space.to_hex()
                );
                self.relay_silent = problem == RelayNamingProblem::Fault(RelayProblem::Unreachable);
                let waiting = RelayNaming::Waiting {
                    problem,
                    relay: server.certificate_fingerprint,
                    until: Instant::now() + problem.wait(),
                };
                state.naming.set(waiting, &mut state.status);
                Ok(false)
            }
        }
    }

    /// Claims the space on the relay `server` and sequences the configuration that names it.
    /// Returns `false` without dialing while this desktop is not a live admin of both spaces.
    async fn claim_and_name(
        &self,
        state: &mut SpaceState,
        personal: &AuthorizationView,
        view: &AuthorizationView,
        server: &Server,
    ) -> Result<bool, NamingError> {
        let session = self.session;
        let Some(claimant) = self.personal.stored_admin_key().await? else {
            return Ok(false);
        };
        let Some(admin) = session.stored_admin_key().await? else {
            return Ok(false);
        };
        if !live_admin_keys(personal).contains(&claimant.public_key())
            || !live_admin_keys(view).contains(&admin.public_key())
        {
            return Ok(false);
        }
        let Some(active) = state.writer.as_mut() else {
            return Ok(false);
        };
        let keys = {
            let holder = active.space_keys().ok_or_else(no_keys)?;
            let mut conn = acquire(&session.pool).await?;
            let stored = session
                .engine
                .space_keys(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read sync space keys: {error}"))?;
            RelayKeys::open(session.ctx.space, &stored, holder.as_ref())
        };
        let first = claim_key(&keys, view.key_epoch).ok_or_else(no_keys)?;
        let target = RelayTarget {
            endpoints: server.endpoints.clone(),
            certificate_fingerprint: server.certificate_fingerprint,
        };
        let admins: Vec<_> = relay_admin_set(view).into_iter().collect();
        let claimed = claim_space_authorized(
            &target,
            session.ctx.space,
            RELAY_LOOPBACK,
            &Claimant {
                space: self.personal.ctx.space,
                admin: &claimant,
            },
            first,
            &admin,
            &admins,
        )
        .await;
        match claimed {
            Ok(()) => {}
            Err(error) if error.problem == RelayProblem::AlreadyClaimed => {
                if !holds_claim(&target, &keys, RELAY_LOOPBACK, &admin.public_key()).await? {
                    return Err(NamingError {
                        problem: RelayNamingProblem::TakenByOther,
                        detail: error.detail,
                    });
                }
            }
            Err(error) => return Err(error.into()),
        }
        #[cfg(test)]
        cut::after_claim(&session.ctx.space)?;
        let now = now_ms()?;
        let proposal = authority::propose(
            session.ctx.space,
            view.charter,
            &admin,
            Entry::ServerConfig(ServerConfig {
                server: Some(server.clone()),
            }),
            now,
        )?;
        let outcome = {
            let mut conn = acquire(&session.pool).await?;
            authority::sequence(
                &session.engine,
                &mut conn,
                &session.ctx,
                &mut active.local(),
                &proposal,
                now,
            )
            .await?
        };
        session.record_commit(active).await?;
        match outcome {
            Ok(_) => Ok(true),
            Err(rejection) => {
                let detail = format!("sequence the server configuration: {rejection}");
                Err(if outbox::is_final(rejection) {
                    NamingError {
                        problem: RelayNamingProblem::NotSequenced,
                        detail,
                    }
                } else {
                    detail.into()
                })
            }
        }
    }
}

fn no_keys() -> NamingError {
    NamingError {
        problem: RelayNamingProblem::Fault(RelayProblem::NoKeys),
        detail: "this device does not hold the space's current key epoch yet".to_string(),
    }
}

/// The point where a test cuts naming short, as a failure or crash there would.
#[cfg(test)]
pub(in crate::service) mod cut {
    use ganbaru_sync_contracts::SpaceId;
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    /// Spaces whose naming stops after the claim and before the configuration is sequenced.
    pub(in crate::service) static AFTER_CLAIM: Mutex<BTreeSet<SpaceId>> =
        Mutex::new(BTreeSet::new());

    pub(super) fn after_claim(space: &SpaceId) -> Result<(), String> {
        let cut = AFTER_CLAIM
            .lock()
            .map_err(|_| "naming cut lock poisoned".to_string())?
            .contains(space);
        if cut {
            return Err("the naming was cut short".to_string());
        }
        Ok(())
    }
}
