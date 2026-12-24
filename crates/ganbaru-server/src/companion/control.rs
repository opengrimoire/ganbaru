//! The messages between the anchor and its companion.
//!
//! A message is a tag, the length of its body, and the body. The length is checked against what
//! its direction allows, [`Message::MAX_BODY_BYTES`], before the body is read, and a body that
//! started must arrive within [`BODY_TIMEOUT`]. Anything else ends the conversation, and with it
//! the companion.

use ganbaru_sync_contracts::{AdminPublicKey, SpaceId};
use ganbaru_sync_network::protocol::relay::MAX_RELAY_ADMIN_KEYS;
use std::collections::BTreeSet;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};

/// Bytes of a certificate fingerprint.
pub const FINGERPRINT_BYTES: usize = 32;
/// Bytes of a space id.
const SPACE_BYTES: usize = 16;
/// Bytes of an admin public key.
const KEY_BYTES: usize = 32;
/// Longest the rest of a message may take after its first byte.
pub const BODY_TIMEOUT: Duration = Duration::from_secs(5);
/// Bytes before the body: the tag and the length.
const HEADER_BYTES: usize = 3;

const TAG_STOP: u8 = 1;
const TAG_CLAIMANT: u8 = 2;
const TAG_CONFINED: u8 = 64;
const TAG_READY: u8 = 65;
const TAG_REFUSED: u8 = 66;

/// Why a companion did not start. Only the code crosses the socket, so the anchor never repeats
/// text the companion chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The system does not enforce Landlock or seccomp for this process. The kernel may be too
    /// old, built without them, or refuse the calls on behalf of a container profile.
    Unsupported,
    /// The process did not start in the state confinement needs: unexpected descriptors or
    /// threads, or limits that could not be set.
    Setup,
    /// The companion's directory could not be used: its lock, identity, or store.
    Storage,
}

impl Refusal {
    fn code(self) -> u8 {
        match self {
            Self::Unsupported => 1,
            Self::Setup => 2,
            Self::Storage => 3,
        }
    }

    fn of_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Unsupported),
            2 => Some(Self::Setup),
            3 => Some(Self::Storage),
            _ => None,
        }
    }
}

/// The vault whose admins may claim spaces and create mailboxes on the companion, as the anchor
/// reads it from the vault's own authorization log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultClaimant {
    space: SpaceId,
    admins: Vec<AdminPublicKey>,
}

impl VaultClaimant {
    /// The vault `space` with the keys of its live admins. No key at all is valid: then nobody
    /// may claim anything. `None` when there are too many keys or one repeats.
    pub fn new(space: SpaceId, admins: Vec<AdminPublicKey>) -> Option<Self> {
        let repeats = (1..admins.len()).any(|index| admins[..index].contains(&admins[index]));
        (admins.len() <= MAX_RELAY_ADMIN_KEYS && !repeats).then_some(Self { space, admins })
    }

    /// The vault `space` with the keys in `admins`, up to the number a companion accepts.
    pub fn within_limit(space: SpaceId, admins: BTreeSet<AdminPublicKey>) -> Self {
        Self {
            space,
            admins: admins.into_iter().take(MAX_RELAY_ADMIN_KEYS).collect(),
        }
    }

    pub fn space(&self) -> SpaceId {
        self.space
    }

    pub fn admins(&self) -> &[AdminPublicKey] {
        &self.admins
    }

    fn to_body(&self) -> Vec<u8> {
        let keys = self.admins.iter().flat_map(|key| *key.as_bytes());
        self.space.as_bytes().iter().copied().chain(keys).collect()
    }

    fn of_body(body: &[u8]) -> Option<Self> {
        let (space, keys) = body.split_first_chunk::<SPACE_BYTES>()?;
        let (keys, rest) = keys.as_chunks::<KEY_BYTES>();
        if !rest.is_empty() {
            return None;
        }
        let admins = keys
            .iter()
            .copied()
            .map(AdminPublicKey::from_bytes)
            .collect();
        Self::new(SpaceId::from_bytes(*space), admins)
    }
}

/// A message the anchor sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToCompanion {
    /// Who may claim from now on, in place of what an earlier message said. The first one comes
    /// before the companion serves anything.
    Claimant(VaultClaimant),
    /// End after the store is closed.
    Stop,
}

/// A message the companion sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromCompanion {
    /// The kernel enforces the confinement. Nothing was read and no connection was accepted.
    Confined,
    /// The relay accepts connections and presents the certificate with this fingerprint.
    Ready {
        fingerprint: [u8; FINGERPRINT_BYTES],
    },
    /// The companion ends without having served anything.
    Refused(Refusal),
}

/// A message one side of the control socket understands.
pub trait Message: Sized {
    /// Largest body of a message in this direction.
    const MAX_BODY_BYTES: usize;

    /// The tag and body of the message.
    fn parts(&self) -> (u8, Vec<u8>);

    /// The message with `tag` and `body`, `None` when it is not one this side accepts.
    fn of_parts(tag: u8, body: &[u8]) -> Option<Self>;

    /// The bytes of the message.
    fn encode(&self) -> Vec<u8> {
        let (tag, body) = self.parts();
        // Every body is built here and stays below the largest of its direction, which fits the
        // length field.
        let length = u16::try_from(body.len()).unwrap_or(u16::MAX);
        let mut bytes = Vec::with_capacity(HEADER_BYTES + body.len());
        bytes.push(tag);
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }
}

impl Message for ToCompanion {
    const MAX_BODY_BYTES: usize = SPACE_BYTES + MAX_RELAY_ADMIN_KEYS * KEY_BYTES;

    fn parts(&self) -> (u8, Vec<u8>) {
        match self {
            Self::Claimant(claimant) => (TAG_CLAIMANT, claimant.to_body()),
            Self::Stop => (TAG_STOP, Vec::new()),
        }
    }

    fn of_parts(tag: u8, body: &[u8]) -> Option<Self> {
        match (tag, body) {
            (TAG_CLAIMANT, body) => VaultClaimant::of_body(body).map(Self::Claimant),
            (TAG_STOP, []) => Some(Self::Stop),
            _ => None,
        }
    }
}

impl Message for FromCompanion {
    const MAX_BODY_BYTES: usize = FINGERPRINT_BYTES;

    fn parts(&self) -> (u8, Vec<u8>) {
        match self {
            Self::Confined => (TAG_CONFINED, Vec::new()),
            Self::Ready { fingerprint } => (TAG_READY, fingerprint.to_vec()),
            Self::Refused(refusal) => (TAG_REFUSED, vec![refusal.code()]),
        }
    }

    fn of_parts(tag: u8, body: &[u8]) -> Option<Self> {
        match (tag, body) {
            (TAG_CONFINED, []) => Some(Self::Confined),
            (TAG_READY, body) => Some(Self::Ready {
                fingerprint: body.try_into().ok()?,
            }),
            (TAG_REFUSED, [code]) => Refusal::of_code(*code).map(Self::Refused),
            _ => None,
        }
    }
}

/// Reads the next message, `None` when the other side closed the socket between messages.
/// Waits without a limit for a message to start.
pub async fn receive<M, R>(reader: &mut R) -> Result<Option<M>, String>
where
    M: Message,
    R: AsyncRead + Unpin,
{
    let mut tag = [0u8; 1];
    let read = reader
        .read(&mut tag)
        .await
        .map_err(|error| format!("read control message: {error}"))?;
    if read == 0 {
        return Ok(None);
    }
    tokio::time::timeout(BODY_TIMEOUT, receive_rest(tag[0], reader))
        .await
        .map_err(|_| "a control message did not arrive in time".to_string())?
        .map(Some)
}

async fn receive_rest<M, R>(tag: u8, reader: &mut R) -> Result<M, String>
where
    M: Message,
    R: AsyncRead + Unpin,
{
    let failed = |error| format!("read control message: {error}");
    let mut length = [0u8; HEADER_BYTES - 1];
    reader.read_exact(&mut length).await.map_err(failed)?;
    let length = usize::from(u16::from_be_bytes(length));
    if length > M::MAX_BODY_BYTES {
        return Err(format!("a control message of {length} bytes is too long"));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.map_err(failed)?;
    M::of_parts(tag, &body).ok_or_else(|| format!("control message {tag} is not valid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY_ANSWER: [FromCompanion; 5] = [
        FromCompanion::Confined,
        FromCompanion::Ready {
            fingerprint: [7; FINGERPRINT_BYTES],
        },
        FromCompanion::Refused(Refusal::Unsupported),
        FromCompanion::Refused(Refusal::Setup),
        FromCompanion::Refused(Refusal::Storage),
    ];

    fn claimant(admins: usize) -> VaultClaimant {
        let keys = (0..admins).map(|index| AdminPublicKey::from_bytes([index as u8; KEY_BYTES]));
        VaultClaimant::new(SpaceId::from_bytes([9; SPACE_BYTES]), keys.collect()).unwrap()
    }

    #[tokio::test]
    async fn messages_survive_the_socket_in_order_and_its_end_is_not_an_error() {
        let bytes: Vec<u8> = EVERY_ANSWER.iter().flat_map(Message::encode).collect();
        let mut reader = bytes.as_slice();
        for expected in EVERY_ANSWER {
            assert_eq!(receive(&mut reader).await, Ok(Some(expected)));
        }
        assert_eq!(receive::<FromCompanion, _>(&mut reader).await, Ok(None));
        for sent in [
            ToCompanion::Claimant(claimant(0)),
            ToCompanion::Claimant(claimant(2)),
            ToCompanion::Claimant(claimant(MAX_RELAY_ADMIN_KEYS)),
            ToCompanion::Stop,
        ] {
            assert_eq!(receive(&mut sent.encode().as_slice()).await, Ok(Some(sent)));
        }
    }

    #[tokio::test]
    async fn malformed_messages_are_errors() {
        let oversized = [&[TAG_READY, 0, 33][..], &[0; 33]].concat();
        let longest = [&[TAG_READY, 255, 255][..], &[0; 64]].concat();
        for bytes in [
            // The messages of the other direction.
            ToCompanion::Stop.encode(),
            vec![0, 0, 0],
            vec![200, 0, 0],
            // A body where none belongs, and a short fingerprint.
            vec![TAG_CONFINED, 0, 1, 0],
            vec![TAG_READY, 0, 1, 0],
            // An unknown refusal, and one without its code.
            vec![TAG_REFUSED, 0, 1, 9],
            vec![TAG_REFUSED, 0, 0],
            oversized,
            longest,
            // An end inside the header and inside the body.
            vec![TAG_READY, 0],
            vec![TAG_READY, 0, 32, 1, 2],
        ] {
            assert!(
                receive::<FromCompanion, _>(&mut bytes.as_slice())
                    .await
                    .is_err(),
                "{bytes:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_malformed_claimant_is_an_error() {
        let message = |body: &[u8]| {
            let length = u16::try_from(body.len()).unwrap().to_be_bytes();
            [&[TAG_CLAIMANT][..], &length, body].concat()
        };
        let keys = |count: usize| {
            let keys = (0..count).flat_map(|index| [index as u8; KEY_BYTES]);
            [9; SPACE_BYTES]
                .into_iter()
                .chain(keys)
                .collect::<Vec<u8>>()
        };
        assert_eq!(
            message(&keys(2)),
            ToCompanion::Claimant(claimant(2)).encode()
        );
        for bytes in [
            FromCompanion::Confined.encode(),
            vec![TAG_STOP, 0, 1, 0],
            // No space, half a space, half a key, and a key too many.
            message(&[]),
            message(&[9; SPACE_BYTES - 1]),
            message(&[9; SPACE_BYTES + KEY_BYTES / 2]),
            message(&keys(MAX_RELAY_ADMIN_KEYS + 1)),
            // The same key twice.
            message(&[9; SPACE_BYTES + 2 * KEY_BYTES]),
            // An end inside the keys.
            message(&keys(2))[..60].to_vec(),
        ] {
            assert!(
                receive::<ToCompanion, _>(&mut bytes.as_slice())
                    .await
                    .is_err(),
                "{bytes:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_that_stops_halfway_times_out() {
        let (mut writer, mut reader) = tokio::io::duplex(64);
        tokio::io::AsyncWriteExt::write_all(&mut writer, &[TAG_READY, 0])
            .await
            .unwrap();
        let answer = receive::<FromCompanion, _>(&mut reader).await;
        assert_eq!(
            answer,
            Err("a control message did not arrive in time".to_string())
        );
    }
}
