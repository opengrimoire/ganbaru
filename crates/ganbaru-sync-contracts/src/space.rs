//! What a space holds: the personal space of a vault, or a shared space that hangs from one
//! scope root inside a parent space.
//!
//! Scope kinds name the rows that may root a shared space. Their wire codes and their SQL names
//! in `sync_spaces` and `sync_scopes` are stable; a code this build does not know decodes as
//! malformed, so a space of an unknown kind is never held.

use crate::codec::{CodecError, Reader, Writer};
use crate::ids::{RowKey, SpaceId};

/// The kind of row a shared space hangs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScopeKind {
    /// A project and everything under it.
    Project,
    /// A Notes folder and everything under it.
    NotesFolder,
    /// A Notes page with its blocks and subpages.
    NotesPage,
    /// A Chat channel with its conversation.
    ChatChannel,
    /// A direct conversation inside a shared project.
    ChatConversation,
}

impl ScopeKind {
    /// Every scope kind, in wire code order.
    pub const ALL: [Self; 5] = [
        Self::Project,
        Self::NotesFolder,
        Self::NotesPage,
        Self::ChatChannel,
        Self::ChatConversation,
    ];

    /// Stable wire code.
    pub fn code(self) -> u8 {
        match self {
            Self::Project => 1,
            Self::NotesFolder => 2,
            Self::NotesPage => 3,
            Self::ChatChannel => 4,
            Self::ChatConversation => 5,
        }
    }

    /// The scope kind of a wire code, `None` for a code this build does not know.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    /// Stable name stored in `sync_scopes.scope_kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::NotesFolder => "notes_folder",
            Self::NotesPage => "notes_page",
            Self::ChatChannel => "chat_channel",
            Self::ChatConversation => "chat_conversation",
        }
    }

    /// The scope kind of a stored name, `None` for a name this build does not know.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

/// The row a shared space hangs from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeRoot {
    /// Kind of the root row.
    pub kind: ScopeKind,
    /// Row key of the root row.
    pub key: RowKey,
}

impl ScopeRoot {
    /// Appends the canonical encoding: scope kind code (1) | root key length (1) and key.
    pub(crate) fn encode_into(&self, writer: &mut Writer) {
        writer.u8(self.kind.code());
        writer.bytes_u8(self.key.as_str().as_bytes());
    }

    /// Reads one scope root, refusing unknown scope kinds and invalid root keys.
    pub(crate) fn decode_from(reader: &mut Reader<'_>) -> Result<Self, CodecError> {
        let kind = ScopeKind::from_code(reader.u8()?).ok_or(CodecError::Malformed("scope kind"))?;
        let key = reader.bytes_u8(crate::bounds::MAX_ROW_KEY_BYTES, "scope root key")?;
        let key = std::str::from_utf8(key)
            .ok()
            .and_then(|key| RowKey::new(key).ok())
            .ok_or(CodecError::Malformed("scope root key"))?;
        Ok(Self { kind, key })
    }
}

/// Who belongs to a child space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpaceMembership {
    /// The child's own member list.
    Explicit,
    /// The parent's members plus the child's own.
    Inherit,
}

impl SpaceMembership {
    /// Wire value.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Explicit => 0,
            Self::Inherit => 1,
        }
    }

    /// Membership for a wire value, `None` for a value this build does not know.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Explicit),
            1 => Some(Self::Inherit),
            _ => None,
        }
    }

    /// Stable name stored in `sync_spaces.membership`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Inherit => "inherit",
        }
    }
}

/// Whether a space is the personal space of a vault or a shared space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceKind {
    /// The personal space, whose id derives from the vault id.
    Personal,
    /// A shared space carved out of `parent` at `root`, whose id derives from its charter.
    Shared {
        /// The space the root belonged to when the space was founded.
        parent: SpaceId,
        /// The row the space hangs from.
        root: ScopeRoot,
    },
}

impl SpaceKind {
    /// Stable name stored in `sync_spaces.kind`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Shared { .. } => "shared",
        }
    }

    /// Appends the canonical encoding: a tag, then for a shared space its parent, scope kind,
    /// and root key.
    pub(crate) fn encode_into(&self, writer: &mut Writer) {
        match self {
            Self::Personal => writer.u8(PERSONAL_TAG),
            Self::Shared { parent, root } => {
                writer.u8(SHARED_TAG);
                writer.raw(parent.as_bytes());
                root.encode_into(writer);
            }
        }
    }

    /// Reads one space kind, refusing unknown tags and scope kinds and invalid root keys.
    pub(crate) fn decode_from(reader: &mut Reader<'_>) -> Result<Self, CodecError> {
        match reader.u8()? {
            PERSONAL_TAG => Ok(Self::Personal),
            SHARED_TAG => {
                let parent = SpaceId::from_bytes(reader.array()?);
                let root = ScopeRoot::decode_from(reader)?;
                Ok(Self::Shared { parent, root })
            }
            _ => Err(CodecError::Malformed("space kind")),
        }
    }
}

const PERSONAL_TAG: u8 = 0;
const SHARED_TAG: u8 = 1;
