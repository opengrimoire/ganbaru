//! Who keeps a relay's epochs when they disagree with the chain. A device that cannot explain the
//! epoch the relay is at may lag behind a removal, and a repair by it would hand the removed
//! device its credential back. So only the device its own chain names the anchor repairs: it
//! opened every epoch there is. Before it does it takes from the relay's admin set the keys its
//! chain took away and takes the epochs at its authorization epoch, which a later anchor outranks.
//! Every other device stops and pushes nothing.

use super::epoch::RelayAdmins;
use super::{
    Connection, RelayError, RelayKeys, RelayPass, RelayProblem, RelaySession, RelayTarget,
    access_key, live_admin_keys, relay_admin_set,
};
use ganbaru_sync::{AuthorizationView, KeyEpochStanding};
use ganbaru_sync_contracts::{AdminKeyPair, AdminPublicKey, DeviceRole};
use ganbaru_sync_network::protocol::relay::{RelayAdminCommand, RelayRepairDirection};
use std::collections::BTreeSet;

/// What a device met at the relay that its own chain does not explain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unexplained {
    /// The relay is at a later epoch whose entry does not take this device there, or closed this
    /// device's.
    Ahead,
    /// The next epoch has no entry or a forged one.
    Disputed,
    /// The relay holds another access key for the epoch.
    KeyMismatch,
}

/// Whether the pass may go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(super) enum Settled {
    /// The relay's epoch may be another one now, so the pass authenticates again.
    Retry,
    /// The pass ends and pushes nothing.
    Stop,
}

impl RelaySession<'_> {
    /// The admin key and the state of this device while its chain names it the live anchor.
    pub(super) async fn anchoring(
        &self,
    ) -> Result<Option<(&AdminKeyPair, AuthorizationView)>, RelayError> {
        let Some(admin) = self.admin else {
            return Ok(None);
        };
        let view = self.view().await?;
        let key = admin.public_key();
        let anchors = view.anchor_device_id == self.own_device_id
            && view.frozen_at.is_none()
            && view.closed_revision.is_none()
            && view.devices.iter().any(|device| {
                device.device_id == self.own_device_id
                    && device.removed_revision.is_none()
                    && device.role == DeviceRole::Admin(key)
            });
        Ok(anchors.then_some((admin, view)))
    }

    /// Decides what follows `met` at `epoch`. Retiring admin keys and taking the epochs come
    /// before any of it, so an admin the chain took away cannot keep the anchor out by moving the
    /// relay first.
    pub(super) async fn settle(
        &self,
        target: &RelayTarget,
        (keys, epoch): (&RelayKeys, u32),
        met: Unexplained,
        pass: &mut RelayPass,
    ) -> Result<Settled, RelayError> {
        let Some((admin, view)) = self.anchoring().await? else {
            return stopped(epoch, met, pass);
        };
        let mut connection = Connection::open(target, self.ctx.space, self.limits.loopback).await?;
        connection.hello().await?;
        let mut state = connection
            .read_epoch(admin, epoch.saturating_add(1))
            .await?;
        // Read before the keys go and the epochs are taken: what stood while others still acted.
        let held_before = state.admins.held_by(&admin.public_key(), view.epoch);
        let holds = self
            .govern(&mut connection, (admin, &view), &mut state.admins, pass)
            .await?;
        if !holds || view.pending_removal.is_some() {
            return stopped(epoch, met, pass);
        }
        if state.current < epoch {
            return Ok(Settled::Retry);
        }
        if state.current == epoch {
            if met == Unexplained::KeyMismatch {
                self.repair(
                    &mut connection,
                    (admin, state.admins.counter),
                    (keys, epoch),
                    RelayRepairDirection::Keep,
                    pass,
                )
                .await?;
            }
            return Ok(Settled::Retry);
        }
        let disputed = match &state.entry {
            None => true,
            Some(entry) => match self.entry_standing(entry, epoch.saturating_add(1)).await? {
                KeyEpochStanding::Forged => true,
                // Members of a later anchor's chain register nothing before that anchor took the
                // epochs, so while this device held them no later chain put the entry there.
                KeyEpochStanding::Undecided => held_before,
                KeyEpochStanding::Authentic => false,
            },
        };
        if !disputed || view.key_epoch != epoch || keys.newest_epoch() != Some(epoch) {
            return stopped(epoch, met, pass);
        }
        self.repair(
            &mut connection,
            (admin, state.admins.counter),
            (keys, epoch),
            RelayRepairDirection::Lower,
            pass,
        )
        .await?;
        pass.epoch = epoch;
        pass.more = true;
        Ok(Settled::Stop)
    }

    /// Retires the admin keys the chain took away and takes the relay's epochs for the anchor.
    /// Returns whether it holds them.
    pub(super) async fn govern(
        &self,
        connection: &mut Connection,
        (admin, view): (&AdminKeyPair, &AuthorizationView),
        admins: &mut RelayAdmins,
        pass: &mut RelayPass,
    ) -> Result<bool, RelayError> {
        self.retire_admin_keys(connection, (admin, view), admins, pass)
            .await?;
        if admins.held_by(&admin.public_key(), view.epoch) {
            return Ok(true);
        }
        let command = RelayAdminCommand::HoldEpochs { term: view.epoch };
        match connection.admin(admin, admins.counter + 1, &command).await {
            Ok(counter) => {
                admins.counter = counter;
                Ok(true)
            }
            Err(error) if error.problem == RelayProblem::AdminRefused => {
                pass.note(
                    RelayProblem::AdminRefused,
                    format!(
                        "another admin holds the relay's epochs or this one left its set: {}",
                        error.detail
                    ),
                );
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// Removes from the relay's admin set every key the selected chain took away: the keys of
    /// removed admin devices and the retired keys, less any key the chain names live again.
    /// A refusal of the relay is noted and the pass goes on, since a lagging chain may hold a
    /// counter or set the relay already moved past.
    pub(super) async fn retire_admin_keys(
        &self,
        connection: &mut Connection,
        (admin, view): (&AdminKeyPair, &AuthorizationView),
        admins: &mut RelayAdmins,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let wanted = relay_admin_set(view);
        let taken = view
            .devices
            .iter()
            .filter(|device| device.removed_revision.is_some())
            .filter_map(|device| match device.role {
                DeviceRole::Admin(key) => Some(key),
                DeviceRole::Member => None,
            })
            .chain(view.retired_admin_keys.iter().copied())
            .filter(|key| admins.held.contains(key) && !wanted.contains(key))
            .collect::<BTreeSet<AdminPublicKey>>();
        for key in taken {
            let command = RelayAdminCommand::RemoveKey(&key);
            match connection.admin(admin, admins.counter + 1, &command).await {
                Ok(next) => {
                    admins.counter = next;
                    admins.held.remove(&key);
                }
                Err(error) if error.problem == RelayProblem::AdminRefused => {
                    pass.note(
                        RelayProblem::AdminRefused,
                        format!("the relay refused to retire an admin key: {}", error.detail),
                    );
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// What a live admin does with the relay's authority on every pass, drained or not: keys its
    /// chain took away leave, and the anchor takes the epochs.
    pub(super) async fn keep_authority(
        &self,
        connection: &mut Connection,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        let Some(admin) = self.admin else {
            return Ok(());
        };
        let view = self.view().await?;
        if !live_admin_keys(&view).contains(&admin.public_key()) {
            return Ok(());
        }
        let Some(mut admins) = super::relay_admins(connection, pass).await? else {
            return Ok(());
        };
        if let Some((admin, view)) = self.anchoring().await? {
            self.govern(connection, (admin, &view), &mut admins, pass)
                .await?;
        } else {
            self.retire_admin_keys(connection, (admin, &view), &mut admins, pass)
                .await?;
        }
        Ok(())
    }

    /// Makes `epoch` with this device's access key the relay's current epoch, which drops
    /// whatever the relay holds above it. The record of the epoch follows once this device
    /// authenticates there, see [`Self::heal_epoch_entry`].
    async fn repair(
        &self,
        connection: &mut Connection,
        (admin, counter): (&AdminKeyPair, u64),
        (keys, epoch): (&RelayKeys, u32),
        direction: RelayRepairDirection,
        pass: &mut RelayPass,
    ) -> Result<(), RelayError> {
        if pass.repaired.is_some() {
            return Err(RelayError::new(
                RelayProblem::EpochUnsettled,
                format!("the relay refused epoch {epoch} again after a repair in this pass"),
            ));
        }
        let access_key = access_key(keys, epoch)?.public_key();
        let command = RelayAdminCommand::RelayEpochRepair {
            epoch,
            access_key: &access_key,
            direction,
            entry: None,
            revoked_through: 0,
        };
        connection.admin(admin, counter + 1, &command).await?;
        pass.repaired = Some(epoch);
        Ok(())
    }
}

/// How a pass that may not repair ends. A device that holds the epoch but not its access key is
/// refused; the others report what they wait for.
fn stopped(epoch: u32, met: Unexplained, pass: &mut RelayPass) -> Result<Settled, RelayError> {
    pass.epoch = epoch;
    match met {
        Unexplained::KeyMismatch => Err(RelayError::new(
            RelayProblem::AccessRefused,
            format!(
                "the relay holds another access key for epoch {epoch}; the anchor repairs it on \
                 its next pass"
            ),
        )),
        Unexplained::Ahead => {
            pass.note(
                RelayProblem::EpochAhead,
                format!("the relay is past epoch {epoch}, which is the newest this device opens"),
            );
            Ok(Settled::Stop)
        }
        Unexplained::Disputed => {
            pass.note(
                RelayProblem::EpochDisputed,
                format!("the relay is past epoch {epoch} without a real record of the next one"),
            );
            Ok(Settled::Stop)
        }
    }
}
