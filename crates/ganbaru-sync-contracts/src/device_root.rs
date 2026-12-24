//! Device root secret: the one 32-byte secret an installation keeps per vault, from which the
//! writer key and the admin key it uses in each space derive.
//!
//! Keys derive with HKDF-SHA256 over the root, an empty salt, and an info string of a purpose
//! label, a zero byte, the space id, and a big-endian 64-bit index, so every space and every
//! writer generation gets an independent key and the key store holds one entry however many
//! spaces the device is in. Writer keys use [`DEVICE_WRITER_INFO`] with the index the writer
//! record names; admin keys use [`DEVICE_ADMIN_INFO`] with [`DEVICE_ADMIN_INDEX`]. Root and
//! derived bytes are zeroized on drop.

use crate::ids::SpaceId;
use crate::keys::{AdminKeyPair, KeyError, SEED_BYTES};
use crate::signing::{WriterKeyError, WriterKeyPair};
use ring::hkdf::{HKDF_SHA256, Salt};
use ring::rand::{SecureRandom, SystemRandom};
use std::fmt;
use zeroize::Zeroizing;

/// HKDF info label of a derived writer key.
pub const DEVICE_WRITER_INFO: &[u8] = b"ganbaru-sync/device-writer/v1";
/// HKDF info label of a derived admin key.
pub const DEVICE_ADMIN_INFO: &[u8] = b"ganbaru-sync/device-admin/v1";
/// Index of the admin key of a space. A device keeps one admin key per space.
pub const DEVICE_ADMIN_INDEX: u64 = 0;

/// A device root secret that cannot be generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceRootError;

impl fmt::Display for DeviceRootError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("secure random source failed")
    }
}

impl std::error::Error for DeviceRootError {}

/// The root secret of one installation in one vault. Its bytes are zeroized on drop, it has no
/// `PartialEq` and no serde form, and its debug form never shows them.
#[derive(Clone)]
pub struct DeviceRootSecret(Zeroizing<[u8; SEED_BYTES]>);

impl DeviceRootSecret {
    /// Generates a fresh root from the secure random source.
    pub fn generate() -> Result<Self, DeviceRootError> {
        let mut root = Zeroizing::new([0u8; SEED_BYTES]);
        SystemRandom::new()
            .fill(root.as_mut())
            .map_err(|_| DeviceRootError)?;
        Ok(Self(root))
    }

    /// Wraps raw root bytes read from a key store.
    pub fn from_bytes(bytes: [u8; SEED_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Raw root bytes, for the key store that keeps them.
    pub fn as_bytes(&self) -> &[u8; SEED_BYTES] {
        &self.0
    }

    /// Derives 32 bytes for the purpose `label` in `space` at `index`. The label must be unique
    /// to its purpose and version.
    pub fn derive(&self, label: &[u8], space: &SpaceId, index: u64) -> Zeroizing<[u8; SEED_BYTES]> {
        let index = index.to_be_bytes();
        let info: [&[u8]; 4] = [label, &[0u8], space.as_bytes(), &index];
        let mut output = Zeroizing::new([0u8; SEED_BYTES]);
        // HKDF-SHA256 can expand up to 8,160 bytes, so a 32-byte output never fails.
        Salt::new(HKDF_SHA256, &[])
            .extract(self.0.as_slice())
            .expand(&info, HKDF_SHA256)
            .and_then(|okm| okm.fill(output.as_mut()))
            .unwrap_or_else(|_| unreachable!("HKDF-SHA256 expands 32 bytes"));
        output
    }

    /// The writer key of `space` at `index`.
    pub fn writer_key(&self, space: &SpaceId, index: u64) -> Result<WriterKeyPair, WriterKeyError> {
        WriterKeyPair::from_seed(&self.derive(DEVICE_WRITER_INFO, space, index))
    }

    /// The admin key this device signs proposals of `space` with.
    pub fn admin_key(&self, space: &SpaceId) -> Result<AdminKeyPair, KeyError> {
        AdminKeyPair::from_seed(&self.derive(DEVICE_ADMIN_INFO, space, DEVICE_ADMIN_INDEX))
    }
}

/// A fresh writer key index from the secure random source. A writer record names the index of
/// its key, and a random index keeps a device that lost the record from deriving a writer key
/// it already sealed with, which a counter that starts over would repeat.
pub fn generate_writer_index() -> Result<u64, DeviceRootError> {
    let mut index = [0u8; 8];
    SystemRandom::new()
        .fill(&mut index)
        .map_err(|_| DeviceRootError)?;
    Ok(u64::from_be_bytes(index))
}

impl fmt::Debug for DeviceRootSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceRootSecret(..)")
    }
}
