//! The space key a checkpoint brings to the device it is sealed to.
//!
//! The log seals epoch keys only to devices that published an encryption key, which a joining
//! device does once its join is confirmed, and every lane of a relay opens under an epoch key.
//! The builder therefore adds the current epoch's key, sealed to the encryption key the log
//! certifies for the recipient, to a checkpoint it may build anyway. The key counts only while
//! the selected chain opens its epoch with the same relay access key, which an anchor the chain
//! accepts signed, so a builder cannot make the recipient seal under a key of its own.

use ganbaru_sync_contracts::{
    Content, EncryptionKeyPair, EncryptionPublicKey, Entry, Envelope, KeyEnvelope, SpaceId,
    SpaceKey,
};
use sqlx::{Connection, SqliteConnection};

use super::CheckpointRefusal;
use crate::error::{SyncResult, corrupt};
use crate::relay::{RelayKeys, open_space_keys};
use crate::{Engine, SpaceContext, SpaceKeyHolder};

/// A space key as a checkpoint carries it.
#[derive(Clone)]
pub(crate) struct CarriedKey {
    pub(crate) epoch: u32,
    pub(crate) envelope: KeyEnvelope,
}

impl CarriedKey {
    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = self.epoch.to_be_bytes().to_vec();
        bytes.extend_from_slice(&self.envelope.to_bytes());
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (epoch, envelope) = bytes.split_first_chunk::<4>()?;
        Some(Self {
            epoch: u32::from_be_bytes(*epoch),
            envelope: KeyEnvelope::from_slice(envelope)?,
        })
    }
}

/// Keeps `carried` for the space until it holds an envelope of its own.
async fn store(
    conn: &mut SqliteConnection,
    space: SpaceId,
    carried: &CarriedKey,
) -> SyncResult<()> {
    sqlx::query(
        "INSERT INTO sync_checkpoint_keys (space_id, epoch, envelope) VALUES (?, ?, ?)
         ON CONFLICT (space_id) DO UPDATE
         SET epoch = excluded.epoch, envelope = excluded.envelope",
    )
    .bind(space.as_bytes().as_slice())
    .bind(i64::from(carried.epoch))
    .bind(carried.envelope.to_bytes().to_vec())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn load(conn: &mut SqliteConnection, space: SpaceId) -> SyncResult<Option<CarriedKey>> {
    let row: Option<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT epoch, envelope FROM sync_checkpoint_keys WHERE space_id = ?")
            .bind(space.as_bytes().as_slice())
            .fetch_optional(&mut *conn)
            .await?;
    row.map(|(epoch, envelope)| {
        Ok(CarriedKey {
            epoch: u32::try_from(epoch).map_err(|_| corrupt("checkpoint key epoch"))?,
            envelope: KeyEnvelope::from_slice(&envelope)
                .ok_or_else(|| corrupt("checkpoint key envelope does not decode"))?,
        })
    })
    .transpose()
}

/// Whether the key epoch entry the selected chain holds for `key`'s epoch announces its relay
/// access key.
async fn announced(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    key: &SpaceKey,
) -> SyncResult<bool> {
    let Some(bytes) = engine.key_epoch_entry(conn, ctx, key.epoch()).await? else {
        return Ok(false);
    };
    let operation = Envelope::decode(&bytes)
        .ok()
        .and_then(|envelope| envelope.operation().ok())
        .ok_or_else(|| corrupt("a stored key epoch entry does not decode"))?;
    let Content::Authorization(record) = operation.content else {
        return Ok(false);
    };
    let Entry::KeyEpoch(entry) = &record.proposal.proposal.entry else {
        return Ok(false);
    };
    let access = key
        .relay_access_public_key(&ctx.space)
        .map_err(crate::SyncError::Crypto)?;
    Ok(entry.key_epoch == key.epoch() && entry.relay_access_key == access)
}

/// The key a checkpoint carries to `recipient`: `key`, while it is of the selected chain's
/// current epoch, so a removal that rotated after the recipient was read never hands it out.
pub(super) async fn carry(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    key: Option<&SpaceKey>,
    recipient: &EncryptionPublicKey,
) -> SyncResult<Option<CarriedKey>> {
    let Some(key) = key else {
        return Ok(None);
    };
    if !current(engine, conn, ctx, key.epoch()).await? {
        return Ok(None);
    }
    let envelope =
        KeyEnvelope::seal(&ctx.space, key, recipient).map_err(crate::SyncError::Crypto)?;
    Ok(Some(CarriedKey {
        epoch: key.epoch(),
        envelope,
    }))
}

/// Keeps the key an accepted import carried, which must open for `recipient` and be the one the
/// selected chain announces for its current epoch.
pub(super) async fn receive(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    carried: &CarriedKey,
    recipient: &EncryptionKeyPair,
) -> SyncResult<()> {
    let key = carried
        .envelope
        .open(&ctx.space, carried.epoch, recipient)
        .map_err(|_| CheckpointRefusal::Key)?;
    if !current(engine, conn, ctx, carried.epoch).await?
        || !announced(engine, conn, ctx, &key).await?
    {
        return Err(CheckpointRefusal::Key.into());
    }
    store(conn, ctx.space, carried).await
}

/// Whether `epoch` is the current key epoch of the selected chain.
async fn current(
    engine: &Engine,
    conn: &mut SqliteConnection,
    ctx: &SpaceContext,
    epoch: u32,
) -> SyncResult<bool> {
    let stored = engine.space_keys(conn, ctx).await?;
    Ok(stored.last().is_some_and(|newest| newest.epoch == epoch))
}

impl Engine {
    /// The keys this device seals and opens relay records of the space with: those of its own
    /// envelopes, or, while they end before it, the key a checkpoint brought and the epochs its
    /// chain links reach. The key a checkpoint brought is checked against the chain selected now.
    pub async fn relay_keys(
        &self,
        conn: &mut SqliteConnection,
        ctx: &SpaceContext,
        holder: &dyn SpaceKeyHolder,
    ) -> SyncResult<RelayKeys> {
        let mut tx = conn.begin().await?;
        let mut stored = self.space_keys(&mut tx, ctx).await?;
        let own = open_space_keys(&ctx.space, &stored, holder)
            .last_key_value()
            .map_or(0, |(epoch, _)| *epoch);
        if let Some(carried) = load(&mut tx, ctx.space).await?
            && carried.epoch > own
            && let Some(key) = holder.open(&ctx.space, carried.epoch, &carried.envelope)
            && announced(self, &mut tx, ctx, &key).await?
            && let Some(epoch) = stored.iter_mut().find(|keys| keys.epoch == carried.epoch)
        {
            epoch.own_envelope = Some(carried.envelope);
        }
        tx.commit().await?;
        Ok(RelayKeys::open(ctx.space, &stored, holder))
    }
}
