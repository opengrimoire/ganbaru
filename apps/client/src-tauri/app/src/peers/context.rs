//! The contexts that sync, contacts, and collaboration services work in.
//!
//! A host builds [`Collaboration`] once from [`PeersHost`]. Each context adds to the one it
//! dereferences to: [`Collaboration`] to [`SyncServices`], and [`SyncServices`] to [`PeersStore`].
//! A service takes the narrowest one it needs, and passes it on without naming each step. Clones
//! are cheap and share their state.

use super::background::BackgroundJobs;
use super::host::{PeersEvent, PeersEvents, PeersPlatform};
use super::vault_copies::VaultCopies;
#[cfg(desktop)]
use crate::collaboration::CollaborationPass;
use crate::sync::SyncRuntime;
use crate::sync::domains::{AppliedReactions, SyncDomains};
#[cfg(desktop)]
use crate::sync::lan::CoordinatorLifecycle;
use crate::sync::lan::MemberListenerLifecycle;
#[cfg(desktop)]
use crate::sync::lan::enrollment_approval::EnrollmentApprovals;
use crate::sync::lan::receiver::ReceiverLifecycle;
use ganbaru_chat_services::context::AgentRuns;
use ganbaru_people::identity::LocalPerson;
#[cfg(desktop)]
use ganbaru_pomodoro::SharedFocusPhases;
use ganbaru_sync::DeviceNames;
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_vault::access::VaultAccess;
use ganbaru_vault::participants::TransitionParticipants;
use ganbaru_vault::preferences::Preferences;
#[cfg(desktop)]
use ganbaru_vault::quiescence::{
    RunningTerminals, SnapshotQuiescence, begin_reserved_quiescence, reserve_vault_transition,
};
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

/// What a host supplies to run sync, contacts, and collaboration.
pub(crate) struct PeersHost {
    pub(crate) vault: VaultAccess,
    pub(crate) person: LocalPerson,
    pub(crate) preferences: Preferences,
    #[cfg(desktop)]
    pub(crate) focus: SharedFocusPhases,
    /// Where changes for the views go.
    pub(crate) events: Arc<dyn PeersEvents>,
    pub(crate) platform: Arc<dyn PeersPlatform>,
    pub(crate) copies: Arc<dyn VaultCopies>,
    /// The version of the application, which paired devices compare.
    pub(crate) app_version: String,
    /// The port that the coordinator and the member listener use.
    pub(crate) coordinator_port: u16,
    /// The device pairing, loaded before the contexts exist.
    pub(crate) pairing: PairingManager,
    pub(crate) participants: TransitionParticipants,
    pub(crate) domains: &'static SyncDomains,
    pub(crate) reactions: Arc<dyn AppliedReactions>,
}

/// Rows, identity, and events: what a service needs that neither syncs nor dials.
#[derive(Clone)]
pub(crate) struct PeersStore(Arc<StoreParts>);

struct StoreParts {
    vault: VaultAccess,
    person: LocalPerson,
    preferences: Preferences,
    #[cfg(desktop)]
    focus: SharedFocusPhases,
    events: Arc<dyn PeersEvents>,
    app_version: String,
}

impl PeersStore {
    pub(crate) fn vault(&self) -> &VaultAccess {
        &self.0.vault
    }

    pub(crate) fn person(&self) -> &LocalPerson {
        &self.0.person
    }

    pub(crate) fn preferences(&self) -> &Preferences {
        &self.0.preferences
    }

    /// The current Focus phase, which holds back invitation notices.
    #[cfg(desktop)]
    pub(crate) fn focus(&self) -> &SharedFocusPhases {
        &self.0.focus
    }

    /// Tells the views of a committed change.
    pub(crate) fn emit(&self, event: PeersEvent<'_>) {
        self.0.events.emit(event);
    }

    pub(crate) fn app_version(&self) -> &str {
        &self.0.app_version
    }
}

/// The sync service, its listeners, and device pairing.
#[derive(Clone)]
pub(crate) struct SyncServices(Arc<SyncParts>);

struct SyncParts {
    store: PeersStore,
    runtime: SyncRuntime,
    pairing: PairingManager,
    #[cfg(desktop)]
    coordinator: CoordinatorLifecycle,
    member_listener: MemberListenerLifecycle,
    receiver: ReceiverLifecycle,
    #[cfg(desktop)]
    approvals: EnrollmentApprovals,
    coordinator_port: u16,
    #[cfg_attr(mobile, allow(dead_code))]
    participants: TransitionParticipants,
    domains: &'static SyncDomains,
    reactions: Arc<dyn AppliedReactions>,
    platform: Arc<dyn PeersPlatform>,
    copies: Arc<dyn VaultCopies>,
    background: BackgroundJobs,
    chat: OnceLock<AgentRuns>,
}

impl Deref for SyncServices {
    type Target = PeersStore;

    fn deref(&self) -> &PeersStore {
        &self.0.store
    }
}

impl SyncServices {
    /// The sync passes and their status.
    pub(crate) fn runtime(&self) -> &SyncRuntime {
        &self.0.runtime
    }

    pub(crate) fn pairing(&self) -> &PairingManager {
        &self.0.pairing
    }

    #[cfg(desktop)]
    pub(crate) fn coordinator(&self) -> &CoordinatorLifecycle {
        &self.0.coordinator
    }

    pub(crate) fn member_listener(&self) -> &MemberListenerLifecycle {
        &self.0.member_listener
    }

    /// The vault copy that this device receives.
    pub(crate) fn receiver(&self) -> &ReceiverLifecycle {
        &self.0.receiver
    }

    /// The enrollments that wait for the user of this coordinator.
    #[cfg(desktop)]
    pub(crate) fn approvals(&self) -> &EnrollmentApprovals {
        &self.0.approvals
    }

    pub(crate) fn coordinator_port(&self) -> u16 {
        self.0.coordinator_port
    }

    pub(crate) fn domains(&self) -> &'static SyncDomains {
        self.0.domains
    }

    /// What the running app does after a pass applied rows.
    pub(crate) fn reactions(&self) -> &dyn AppliedReactions {
        &*self.0.reactions
    }

    pub(crate) fn platform(&self) -> &Arc<dyn PeersPlatform> {
        &self.0.platform
    }

    pub(crate) fn copies(&self) -> &dyn VaultCopies {
        &*self.0.copies
    }

    pub(crate) fn background(&self) -> &BackgroundJobs {
        &self.0.background
    }

    /// The names of the devices of this person.
    pub(crate) fn device_names(&self) -> Result<DeviceNames, String> {
        Ok(ganbaru_sync_replica::service::devices::read_with(
            self.vault().device_id()?,
            self.pairing(),
        ))
    }

    /// Pauses every owner of the vault for a snapshot, while Chat terminals go on.
    #[cfg(desktop)]
    pub(crate) async fn begin_snapshot_quiescence(&self) -> Result<SnapshotQuiescence, String> {
        begin_reserved_quiescence(
            self.vault(),
            &self.0.participants,
            reserve_vault_transition()?,
            RunningTerminals::Continue,
        )
        .await
    }

    /// Serves the running agents of `runs` to the other devices. Chat composes after sync and
    /// asks sync for remote live work, so each keeps the other for the life of the process. A
    /// second call does nothing.
    pub(crate) fn serve_chat(&self, runs: AgentRuns) {
        let _ = self.0.chat.set(runs);
    }

    /// The running agents, or `None` while no Chat is composed.
    pub(crate) fn chat(&self) -> Option<&AgentRuns> {
        self.0.chat.get()
    }
}

/// Sharing with other people, on top of sync.
#[derive(Clone)]
pub(crate) struct Collaboration(Arc<CollaborationParts>);

struct CollaborationParts {
    sync: SyncServices,
    #[cfg(desktop)]
    pass: CollaborationPass,
}

impl Deref for Collaboration {
    type Target = SyncServices;

    fn deref(&self) -> &SyncServices {
        &self.0.sync
    }
}

impl Collaboration {
    /// Builds the contexts from what `host` supplies. A host does this once for each process.
    pub(crate) fn new(host: PeersHost) -> Self {
        let store = PeersStore(Arc::new(StoreParts {
            vault: host.vault,
            person: host.person,
            preferences: host.preferences,
            #[cfg(desktop)]
            focus: host.focus,
            events: host.events,
            app_version: host.app_version,
        }));
        let sync = SyncServices(Arc::new(SyncParts {
            store,
            runtime: SyncRuntime::default(),
            pairing: host.pairing,
            #[cfg(desktop)]
            coordinator: CoordinatorLifecycle::default(),
            member_listener: MemberListenerLifecycle::default(),
            receiver: ReceiverLifecycle::default(),
            #[cfg(desktop)]
            approvals: EnrollmentApprovals::default(),
            coordinator_port: host.coordinator_port,
            participants: host.participants,
            domains: host.domains,
            reactions: host.reactions,
            platform: host.platform,
            copies: host.copies,
            background: BackgroundJobs::default(),
            chat: OnceLock::new(),
        }));
        Self(Arc::new(CollaborationParts {
            sync,
            #[cfg(desktop)]
            pass: CollaborationPass::default(),
        }))
    }

    pub(crate) fn sync(&self) -> &SyncServices {
        &self.0.sync
    }

    /// The pass that polls the person mailbox.
    #[cfg(desktop)]
    pub(crate) fn pass(&self) -> &CollaborationPass {
        &self.0.pass
    }
}
