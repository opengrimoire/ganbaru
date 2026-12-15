//! Sync identifiers, clocks, version vectors, order keys, writer and device certificates, space
//! charters, TLS identity proofs, capabilities, authorization entries, recovery keys, the
//! encrypted backup format, and the signed operation format.
//!
//! The crate has no database or Tauri dependency, so every replica and test decodes and verifies
//! operations with the same code. Encodings are hand-written, bounded, and big endian, with one
//! canonical form per value; golden vectors in the tests freeze them.

pub mod authorization;
pub mod backup;
pub mod bounds;
pub mod capabilities;
pub mod certificate;
pub mod charter;
pub mod chat_agents;
pub mod chat_channel_notes;
pub mod chat_provider_status;
pub mod chat_push_approvals;
pub mod chat_recurrence;
pub mod chat_remembered_approvals;
pub mod chat_usage;
pub mod checkpoint;
pub mod codec;
pub mod compatibility;
pub mod creator_key;
pub mod crypto;
pub mod device_certificate;
pub mod device_id;
pub mod device_root;
pub mod hlc;
pub mod ids;
pub mod json;
pub mod keys;
pub mod mailbox;
pub mod music_root_links;
pub mod notes_people;
pub mod op;
pub mod order_key;
pub mod order_placement;
pub mod recovery;
pub mod relay;
pub mod signing;
pub mod space;
pub mod tls_proof;
pub mod vector;

#[cfg(test)]
mod tests;

pub use authorization::{
    AuthorizationError, AuthorizationRecord, ChildAnchor, ChildAnchorClaim, ChildSpace, DeviceKey,
    DeviceKind, DeviceRole, Enroll, Entry, Handover, KeyEpoch, LateResolution, LateRow,
    MAX_CLAIM_RECORDS, PersonAccess, PersonAdmit, PersonDevice, PersonDeviceRemove, PersonRemoval,
    PersonRemove, Proposal, ProposalRejection, RecoveryKey, Remove, ResolveLate, ScopeBind,
    Sequencing, Server, ServerConfig, ServerMode, SetRole, SignedProposal, SpaceParent, Yield,
    sign_device_proposal, sign_proposal,
};
pub use capabilities::{AccessLevel, Capabilities};
pub use certificate::{
    CertificateError, SignedCertificate, WriterCertificate, sign_certificate, validate_device_id,
};
pub use charter::{Charter, CharterError, SignedCharter, sign_charter};
pub use codec::CodecError;
pub use compatibility::{OlderSide, VersionGap, VersionWindow};
pub use creator_key::{
    CREATOR_TAG_HEX_CHARS, CreatorKeyError, creator_key, creator_tag, key_commits_to,
    key_creator_tag,
};
pub use crypto::{
    ChainLink, CryptoError, EncryptionKeyPair, EncryptionPublicKey, KeyEnvelope, KeyId, SpaceKey,
    Subkey,
};
pub use device_certificate::{
    DeviceCertificate, DeviceCertificateError, SignedDeviceCertificate, sign_device_certificate,
};
pub use device_id::{
    DeviceIdError, device_id_for_fingerprint, device_id_matches, is_derived_device_id,
};
pub use device_root::{DeviceRootError, DeviceRootSecret, generate_writer_index};
pub use hlc::{Hlc, HlcClock};
pub use ids::{
    DEVICE_OWNER_TAG_HEX_CHARS, DerivedKeyError, GroupId, GroupMask, OpId, PENDING_KEY_END,
    PENDING_KEY_PREFIX, RowKey, SCOPE_CONTEXT_KEY_PREFIX, Seq, SpaceId, TableId, WriterId,
    derived_key, device_owner_tag,
};
pub use keys::{
    AdminKeyPair, AdminPublicKey, DeviceKeyPair, DevicePublicKey, KeyError, MailboxOwnerKeyPair,
    MailboxOwnerPublicKey, RelayAccessKeyPair, RelayAccessPublicKey,
};
pub use op::{
    Cause, Change, ChangeAction, Content, Envelope, Field, GroupValue, Header, Operation,
    OperationError, OperationKind, PayloadError, SealedOperation, Value, ends_group,
};
pub use order_key::{OrderKey, OrderKeyError};
pub use order_placement::{OrderPlacementError, OrderedRow};
pub use recovery::{KitCode, RecoveryError, RecoveryPublicKeys, RecoverySeed};
pub use relay::{
    HeadNonce, HeadRequest, LogHead, OpenedRecord, RelayAssetChunk, RelayAssetHeader, RelayAssetId,
    RelayAssetOpener, RelayAuthorizationHeader, RelayAuthorizationId, RelayAuthorizationRecord,
    RelayError, RelayHeadHeader, RelayHeadId, RelayHeadRecord, RelayProposalBody,
    RelayProposalHeader, RelayProposalId, RelayProposalRecord, RelayRecord, RelayRecordHeader,
    SignedHeadRequest, SignedLogHead, relay_asset_chunk_count, seal_relay_asset,
};
pub use signing::{Digest32, WriterKeyError, WriterKeyPair, WriterPublicKey};
pub use space::{ScopeKind, ScopeRoot, SpaceKind, SpaceMembership};
pub use tls_proof::{TlsProofError, sign_tls_proof, tls_fingerprint, verify_tls_proof};
pub use vector::VersionVector;
