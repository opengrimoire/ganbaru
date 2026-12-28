//! Changes of the active vault, with every native owner drained first.

use crate::access::VaultAccess;
use crate::participants::TransitionParticipants;
use crate::quiescence::{
    self, RunningTerminals, SnapshotQuiescence, VaultTransition, reserve_vault_transition,
};
use crate::{VaultInfo, initialize_vault, select_quiesced_vault_in};
use std::path::PathBuf;

/// Pauses the native owners of one host around changes of its active vault.
#[derive(Clone)]
pub struct VaultTransitions {
    vault: VaultAccess,
    participants: TransitionParticipants,
}

impl VaultTransitions {
    /// Transitions of `vault` that pause and resume `participants`.
    pub fn new(vault: VaultAccess, participants: TransitionParticipants) -> Self {
        Self {
            vault,
            participants,
        }
    }

    /// The vault these transitions change.
    pub fn vault(&self) -> &VaultAccess {
        &self.vault
    }

    /// Drains the native owners before writes are excluded or the active database closes.
    pub async fn begin(
        &self,
        transition: VaultTransition,
        running_terminals: RunningTerminals,
    ) -> Result<SnapshotQuiescence, String> {
        quiescence::begin_reserved_quiescence(
            &self.vault,
            &self.participants,
            transition,
            running_terminals,
        )
        .await
    }

    /// Briefly excludes the central writers while a vault snapshot is created or activated.
    pub async fn begin_snapshot(&self) -> Result<SnapshotQuiescence, String> {
        self.begin(reserve_vault_transition()?, RunningTerminals::Continue)
            .await
    }

    /// Persists the selection of `info` while the caller retains the native and write barriers.
    pub fn select_quiesced(
        &self,
        info: &VaultInfo,
        quiescence: &SnapshotQuiescence,
    ) -> Result<(), String> {
        select_quiesced_vault_in(self.vault.config_dir(), info, quiescence)
    }

    /// Selects `info` only after every native owner has drained, then resumes them.
    pub async fn select(
        &self,
        info: &VaultInfo,
        transition: VaultTransition,
    ) -> Result<(), String> {
        let quiescence = self.begin(transition, RunningTerminals::Continue).await?;
        let transitions = self.clone();
        let info = info.clone();
        self.vault
            .runtime()
            .spawn_blocking(move || {
                let selected = transitions.select_quiesced(&info, &quiescence);
                let resumed = quiescence.finish();
                selected.and(resumed)
            })
            .await
            .map_err(|error| format!("vault selection worker failed: {error}"))?
    }

    /// Creates the vault at `path`, or opens the one that is there, and selects it.
    pub async fn create_and_select(&self, path: PathBuf) -> Result<VaultInfo, String> {
        let transition = reserve_vault_transition()?;
        let creation_transition = transition.clone();
        let info = self
            .vault
            .runtime()
            .spawn_blocking(move || {
                let _transition = creation_transition;
                ganbaru_atomic_files::create_private_directories(&path)
                    .map_err(|error| format!("create Ganbaru folder: {error}"))?;
                initialize_vault(&path)
            })
            .await
            .map_err(|error| format!("vault creation worker failed: {error}"))??;
        self.select(&info, transition).await?;
        Ok(info)
    }
}
