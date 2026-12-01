//! Rotations as a relay carries them. The credential of an epoch the relay moved past reads the
//! next epoch's entry and nothing else, so a device that lags opens its own envelope of that
//! entry in memory and reads on at the next epoch. A device the rotation left out has no envelope
//! there. A key opened this way only reads: until the chain this device selects yields it, it
//! seals nothing, and no push, deposit, or join rests on it.

use super::{
    Authenticated, Connection, RelayError, RelayPass, RelayProblem, RelaySession, RelayTarget,
    access_key, acquire, unexpected,
};
use crate::records::Peer;
use ganbaru_handoff::protocol::relay::{
    MAX_RELAY_EPOCH_ENTRY_BYTES, RelayAdminCommand, RelayRefusalCode, RelayRequest, RelayResponse,
    decode_relay_bytes, encode_relay_bytes,
};
use ganbaru_sync::{KeyEpochStanding, RelayKeys, SpaceKeyHolder};
use ganbaru_sync_contracts::{
    AdminKeyPair, Content, Entry, Envelope, OperationKind, SpaceId, SpaceKey,
};
use sha2::{Digest, Sha256};

/// What a pass that catches up reads at the epoch it reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CatchUpRead {
    /// The authorization lane.
    Authorization,
    /// The authorization lane and the operation records.
    Records,
}

/// How far catching up came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaughtUp {
    /// The selected chain yields a newer key than the pass authenticated with.
    Advanced,
    /// The relay's entry for the next epoch is provably not one of this space.
    Forged,
    /// The relay holds nothing that takes this device further.
    Stopped,
}

impl RelaySession<'_> {
    /// Follows the relay's rotations past `epoch` on `connection`, authenticated there, and reads
    /// `read` at its current epoch with keys opened in memory.
    pub(super) async fn catch_up(
        &self,
        target: &RelayTarget,
        relay: &Peer,
        (mut connection, epoch): (Box<Connection>, u32),
        read: CatchUpRead,
        pass: &mut RelayPass,
    ) -> Result<CaughtUp, RelayError> {
        let mut keys = self.open_keys().await?;
        let mut at = epoch;
        for _ in 0..super::MAX_EPOCH_STEPS {
            let next = at
                .checked_add(1)
                .ok_or_else(|| "the key epoch is at its limit".to_string())?;
            let Some(entry) = self.relay_epoch_entry(&mut connection, next).await? else {
                return Ok(CaughtUp::Stopped);
            };
            if self.entry_standing(&entry, next).await? == KeyEpochStanding::Forged {
                return Ok(CaughtUp::Forged);
            }
            self.admit_epoch(&entry, pass).await?;
            if self.open_keys().await?.newest_epoch() > Some(epoch) {
                return Ok(CaughtUp::Advanced);
            }
            let Some(key) = open_entry(self.holder, &self.ctx.space, next, &entry) else {
                return Ok(CaughtUp::Stopped);
            };
            keys.insert(key);
            let (reached, current) = match self.authenticate(target, &keys, next).await? {
                Authenticated::Session {
                    connection,
                    current,
                } => (connection, current),
                _ => return Ok(CaughtUp::Stopped),
            };
            connection = reached;
            if current == next {
                self.pull_authorization(&mut connection, &keys, relay, pass)
                    .await?;
                if read == CatchUpRead::Records {
                    self.pull(&mut connection, &keys, pass).await?;
                }
                let advanced = self.open_keys().await?.newest_epoch() > Some(epoch);
                return Ok(if advanced {
                    CaughtUp::Advanced
                } else {
                    CaughtUp::Stopped
                });
            }
            at = next;
        }
        Ok(CaughtUp::Stopped)
    }

    /// Whether this device repairs the relay's registration past `held`, whose entry is provably
    /// forged: it is a live admin and its chain names no key epoch past `held`. An entry whose
    /// chain this device has not stored may be a real rotation it lags behind, and a repair
    /// would roll the relay back below it, so only a forged one gets here.
    pub(super) async fn repairs_squat(&self, held: u32) -> Result<bool, RelayError> {
        Ok(self.is_live_admin().await? && self.view().await?.key_epoch <= held)
    }

    async fn entry_standing(
        &self,
        entry: &[u8],
        epoch: u32,
    ) -> Result<KeyEpochStanding, RelayError> {
        let mut conn = acquire(self.pool).await?;
        self.engine
            .key_epoch_standing(&mut conn, self.ctx, entry, epoch)
            .await
            .map_err(|error| format!("check the relay's key epoch record: {error}").into())
    }

    /// Offers a key epoch record of the relay to the record store, which stores what admission
    /// accepts; the authority walk then decides whether a check-valid chain admits it.
    async fn admit_epoch(&self, entry: &[u8], pass: &mut RelayPass) -> Result<(), RelayError> {
        let now_ms = crate::now_ms()?;
        let mut conn = acquire(self.pool).await?;
        let admitted = self
            .engine
            .admit_records(&mut conn, self.ctx, &[entry.to_vec()], now_ms)
            .await;
        if let Err(error) = admitted {
            pass.note(
                RelayProblem::RecordRefused,
                format!("this device refused a relay key epoch record: {error}"),
            );
        }
        Ok(())
    }

    /// The record the relay serves for `epoch`, bounded before it is decoded.
    async fn relay_epoch_entry(
        &self,
        connection: &mut Connection,
        epoch: u32,
    ) -> Result<Option<Vec<u8>>, RelayError> {
        let after = epoch.saturating_sub(1);
        let entries = match connection.request(&RelayRequest::Epochs { after }).await? {
            RelayResponse::Epochs { entries, .. } => entries,
            other => return Err(unexpected("Epochs", &other)),
        };
        entries
            .iter()
            .find(|entry| entry.epoch == epoch)
            .map(|entry| {
                decode_relay_bytes(
                    "relay epoch entry",
                    &entry.entry,
                    MAX_RELAY_EPOCH_ENTRY_BYTES,
                )
            })
            .transpose()
            .map_err(RelayError::from)
    }

    /// Puts the record that opened `epoch` on the relay when it holds none or another one for its
    /// current epoch, on a connection authenticated there. A repair that brings back an access
    /// key travels before authentication, where a record does not fit, and whoever registers an
    /// epoch may name a wrong record. Returns whether the relay changed, which ends the session.
    pub(super) async fn heal_epoch_entry(
        &self,
        connection: &mut Connection,
        (keys, epoch): (&RelayKeys, u32),
        pass: &mut RelayPass,
    ) -> Result<bool, RelayError> {
        let Some(admin) = self.admin else {
            return Ok(false);
        };
        if epoch == 1 || !self.is_live_admin().await? {
            return Ok(false);
        }
        let Some(entry) = self.own_epoch_entry(epoch).await? else {
            return Ok(false);
        };
        let held = match connection.request(&RelayRequest::State).await? {
            RelayResponse::State { entry_digest, .. } => entry_digest,
            RelayResponse::Refused {
                code: RelayRefusalCode::StaleEpoch,
                ..
            } => return Ok(true),
            other => return Err(unexpected("State", &other)),
        };
        if held == Some(encode_relay_bytes(&Sha256::digest(&entry))) {
            return Ok(false);
        }
        match self
            .set_epoch_entry(connection, admin, (keys, epoch), &entry, 0)
            .await
        {
            Ok(()) => Ok(true),
            Err(error) if error.problem == RelayProblem::AdminRefused => {
                pass.note(
                    RelayProblem::AdminRefused,
                    format!("the relay refused a key epoch record: {}", error.detail),
                );
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    /// Revokes every credential through epoch `through` on the relay at once, before its window
    /// ends. This device must be an admin of the relay and hold its current epoch, which is past
    /// `through`. Members still at a revoked epoch then need a direct connection.
    pub async fn revoke_epochs(
        &self,
        target: &RelayTarget,
        through: u32,
    ) -> Result<(), RelayError> {
        let Some(admin) = self.admin else {
            return Err("this device holds no admin key".to_string().into());
        };
        let keys = self.open_keys().await?;
        let epoch = keys.newest_epoch().unwrap_or(0);
        if through >= epoch {
            return Err("only an epoch before the newest one is revoked"
                .to_string()
                .into());
        }
        let mut connection = match self.authenticate(target, &keys, epoch).await? {
            Authenticated::Session {
                connection,
                current,
            } if current == epoch => connection,
            _ => {
                return Err(RelayError::new(
                    RelayProblem::EpochUnsettled,
                    "the relay is not at this device's newest key epoch",
                ));
            }
        };
        let entry = self.epoch_entry(epoch).await?;
        self.set_epoch_entry(&mut connection, admin, (&keys, epoch), &entry, through)
            .await
    }

    async fn set_epoch_entry(
        &self,
        connection: &mut Connection,
        admin: &AdminKeyPair,
        (keys, epoch): (&RelayKeys, u32),
        entry: &[u8],
        revoked_through: u32,
    ) -> Result<(), RelayError> {
        let access_key = access_key(keys, epoch)?.public_key();
        let command = RelayAdminCommand::RelayEpochRepair {
            epoch,
            access_key: &access_key,
            entry: Some(entry),
            revoked_through,
        };
        connection.admin(admin, 1, &command).await.map(|_| ())
    }
}

/// The key of `epoch` that `entry` seals to this installation, while the record is a key epoch
/// record of `space` for that epoch and names the access key the opened key derives.
pub(crate) fn open_entry(
    holder: &dyn SpaceKeyHolder,
    space: &SpaceId,
    epoch: u32,
    entry: &[u8],
) -> Option<SpaceKey> {
    let envelope = Envelope::decode(entry).ok()?;
    if envelope.space != *space
        || OperationKind::from_u8(envelope.kind) != Some(OperationKind::Authorization)
    {
        return None;
    }
    let Content::Authorization(record) = envelope.operation().ok()?.content else {
        return None;
    };
    let proposal = record.proposal.proposal;
    let Entry::KeyEpoch(key_epoch) = proposal.entry else {
        return None;
    };
    if proposal.space != *space || key_epoch.key_epoch != epoch {
        return None;
    }
    key_epoch
        .envelopes
        .iter()
        .find_map(|envelope| holder.open(space, epoch, envelope))
        .filter(|key| {
            key.relay_access_key(space)
                .is_ok_and(|access| access.public_key() == key_epoch.relay_access_key)
        })
}
