//! The anchor of a Chat channel space moving between its admins.
//!
//! An admin of a private channel is a person a current admin granted
//! [`ganbaru_sync_contracts::Capabilities::CHANNEL_ADMIN`] to, and every desktop in a channel
//! offers its admin key of the space in its device key entry. The anchor moves in two cases:
//!
//! - The owner steps down: the desktop that anchors the channel keeps the admin its person named
//!   at [`crate::writer::SpaceFiles::step_down_path`] and sequences the promotion of that admin's
//!   offering desktop; the promoted desktop takes the anchor with the key it offered, and the
//!   previous owner's device then proposes its person's leave.
//! - The owner left the project: the channel is orphaned, and the desktop the engine names as
//!   its successor, of the first admin in key order whose admin grant never ends, takes the
//!   anchor with the key it offered.
//!
//! Nobody else ever takes, so a channel whose admins all lost their desktops stays frozen.

use super::{SpacePass, SpaceState, read_head};
use crate::service::host::SyncHost;
use crate::service::{SpaceProposal, acquire, blocking};
use crate::{authority, now_ms, outbox};
use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync::{AuthorizationView, ChannelAdmins};
use ganbaru_sync_contracts::{DeviceRole, Entry, PersonRemove};

impl<H: SyncHost> SpacePass<'_, '_, H> {
    /// Moves the anchor of a Chat channel space between its admins, see the module
    /// documentation. Returns whether an entry was sealed.
    pub(super) async fn run_channel_admins(&self, state: &mut SpaceState) -> Result<bool, String> {
        let session = self.session;
        let Some(view) = read_head(session).await?.view else {
            return Ok(false);
        };
        let admins = {
            let mut conn = acquire(&session.pool).await?;
            session
                .engine
                .channel_admins(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read the channel admins: {error}"))?
        };
        let Some(admins) = admins else {
            return Ok(false);
        };
        let Some(own_person) = self.personal_view.map(|personal| personal.owner) else {
            return Ok(false);
        };
        if !self.moves_operations(state)
            || !self.may_sequence
            || view.frozen_at.is_some()
            || view.closed_revision.is_some()
        {
            return Ok(false);
        }
        if self.step_down(state, &view, &admins, &own_person).await? {
            return Ok(true);
        }
        self.take_channel(state, &view, &admins, &own_person).await
    }

    /// Acts on the step-down this device's person asked for: on the anchor, promotes the
    /// named admin's offering desktop; once the log names another owner, proposes this
    /// person's leave and forgets the step-down. Returns whether an entry was sealed.
    async fn step_down(
        &self,
        state: &mut SpaceState,
        view: &AuthorizationView,
        admins: &ChannelAdmins,
        own_person: &PersonPublicKey,
    ) -> Result<bool, String> {
        let session = self.session;
        let files = session.space_files.clone();
        let Some(successor) = blocking(move || files.read_step_down()).await? else {
            return Ok(false);
        };
        if view.owner != *own_person {
            let leave = SpaceProposal::Sign(Entry::PersonRemove(PersonRemove {
                person_key: *own_person,
            }));
            let placed = super::enrollment::place_requested(session, view, vec![leave]).await?;
            if placed.iter().all(Result::is_ok) {
                let files = session.space_files.clone();
                blocking(move || files.remove_step_down()).await?;
            }
            return Ok(false);
        }
        if view.anchor_device_id != self.own_device_id || !admins.candidates.contains(&successor) {
            return Ok(false);
        }
        let Some((device_id, offer)) = admins
            .offered
            .iter()
            .find(|(_, offer)| offer.person == successor)
        else {
            return Ok(false);
        };
        let promoted = view.devices.iter().any(|device| {
            device.device_id == *device_id && device.role == DeviceRole::Admin(offer.key)
        });
        if promoted || !session.anchors_here(self.manager).await? {
            return Ok(false);
        }
        let admin = session.admin_key().await?;
        if !authority::is_admin(view, self.own_device_id, &admin.public_key()) {
            return Ok(false);
        }
        let entry = authority::promote_entry(device_id, offer.key);
        Ok(self
            .sequence_entry(state, &admin, view, entry)
            .await?
            .is_ok())
    }

    /// Takes the anchor of the channel on this desktop with the admin key it offered, when the
    /// owner promoted it or left the project and the engine names it as the successor. A
    /// promoted desktop takes once this pass left it current with the anchor; an orphaned
    /// channel's anchor is gone, so the take covers what this device stores and what the old
    /// anchor last reported storing. Returns whether the handover was sealed.
    async fn take_channel(
        &self,
        state: &mut SpaceState,
        view: &AuthorizationView,
        admins: &ChannelAdmins,
        own_person: &PersonPublicKey,
    ) -> Result<bool, String> {
        let session = self.session;
        if view.anchor_device_id == self.own_device_id
            || view.owner == *own_person
            || !admins.candidates.contains(own_person)
        {
            return Ok(false);
        }
        let admin = session.admin_key().await?;
        let key = admin.public_key();
        if admins
            .offered
            .get(self.own_device_id)
            .map(|offer| offer.key)
            != Some(key)
        {
            return Ok(false);
        }
        let reported = state
            .peers
            .get(&view.anchor_device_id)
            .and_then(|peer| peer.anchor_stored.clone());
        let vector = if authority::is_admin(view, self.own_device_id, &key) {
            // A planned step-down: the anchor is still there, so the take waits to be current.
            let Some(reported) = reported else {
                return Ok(false);
            };
            Some(reported)
        } else if admins.orphaned && admins.successor.as_deref() == Some(self.own_device_id) {
            reported
        } else {
            return Ok(false);
        };
        let Some(active) = state.writer.as_mut() else {
            return Ok(false);
        };
        let sealed = {
            let mut conn = acquire(&session.pool).await?;
            let mut stored = session
                .engine
                .stored_vector(&mut conn, &session.ctx)
                .await
                .map_err(|error| format!("read sync stored vector: {error}"))?;
            if let Some(vector) = &vector {
                stored.merge(vector);
            }
            authority::seal_handover_here(
                &session.engine,
                &mut conn,
                &session.ctx,
                &admin,
                &mut active.local(),
                Some(stored),
                now_ms()?,
            )
            .await
        };
        // The seal may have committed before a later step failed, so the writer record follows
        // what was sealed either way.
        session.record_commit(active).await?;
        match sealed? {
            Ok(revision) => {
                eprintln!(
                    "sync: took the anchor of channel space {} at authorization revision {revision}",
                    session.ctx.space.to_hex()
                );
                Ok(true)
            }
            Err(rejection) if !outbox::is_final(rejection) => Ok(false),
            Err(rejection) => {
                eprintln!(
                    "sync: channel space {} refused the take of its anchor: {rejection}",
                    session.ctx.space.to_hex()
                );
                Ok(false)
            }
        }
    }
}
