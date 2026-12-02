//! What a person may do in a space: a capability mask and the access levels built from it.
//!
//! A mask is 32 bits, big endian on the wire. Seven bits are known; the others are kept byte for
//! byte so a replica forwards a mask from a later build unchanged, and they grant nothing.

use std::fmt;

/// A set of capabilities a person holds in a space.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Capabilities(u32);

impl Capabilities {
    /// Comments and suggestions.
    pub const COMMENT: Self = Self(1 << 0);
    /// Creating and editing tasks.
    pub const EDIT_TASKS: Self = Self(1 << 1);
    /// Creating and editing notes.
    pub const EDIT_NOTES: Self = Self(1 << 2);
    /// Creating and changing channels.
    pub const MANAGE_CHANNELS: Self = Self(1 << 3);
    /// Inviting people at most at the inviter's own capabilities.
    pub const INVITE: Self = Self(1 << 4);
    /// Changing and removing other people.
    pub const MANAGE_MEMBERS: Self = Self(1 << 5);
    /// Changing the space itself: its parent and whether it is closed.
    pub const MANAGE_SPACE: Self = Self(1 << 6);
    /// No capability.
    pub const NONE: Self = Self(0);
    /// What makes a person an admin of a Chat channel space: managing the channel, its people,
    /// and its settings. A channel admin whose grant never ends may take the channel's anchor.
    pub const CHANNEL_ADMIN: Self = Self(
        Self::MANAGE_CHANNELS.0 | Self::INVITE.0 | Self::MANAGE_MEMBERS.0 | Self::MANAGE_SPACE.0,
    );
    /// Every capability this build knows.
    pub const ALL: Self = Self(
        Self::COMMENT.0
            | Self::EDIT_TASKS.0
            | Self::EDIT_NOTES.0
            | Self::MANAGE_CHANNELS.0
            | Self::INVITE.0
            | Self::MANAGE_MEMBERS.0
            | Self::MANAGE_SPACE.0,
    );

    /// A mask from its wire value, unknown bits kept.
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// Wire value, unknown bits included.
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// The capabilities this build knows; unknown bits dropped.
    pub const fn known(self) -> Self {
        Self(self.0 & Self::ALL.0)
    }

    /// Whether the mask carries bits this build does not know.
    pub const fn has_unknown(self) -> bool {
        self.0 & !Self::ALL.0 != 0
    }

    /// Whether the mask grants every capability of `required`. Unknown bits grant nothing, so a
    /// requirement that names an unknown bit is never granted.
    pub const fn grants(self, required: Self) -> bool {
        !required.has_unknown() && self.known().0 & required.0 == required.0
    }

    /// Whether every bit of `self`, unknown bits included, is also in `other`. A grant checked
    /// this way never passes on a bit the granter does not hold, even one a later build knows.
    pub const fn within(self, other: Self) -> bool {
        self.0 & !other.0 == 0
    }

    /// The union of two masks, unknown bits included.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The bits both masks hold, unknown bits included.
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// `self` without the capabilities of `other`.
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl fmt::Debug for Capabilities {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Capabilities({:#010x})", self.0)
    }
}

/// An access level: a named preset of capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessLevel {
    /// Reads only.
    CanView,
    /// Reads and comments.
    CanComment,
    /// Comments and edits tasks and notes.
    CanEdit,
    /// Every capability.
    FullAccess,
    /// Every capability, held by the space's owner and changed only by a transfer.
    Owner,
}

impl AccessLevel {
    /// Every level, from the narrowest.
    pub const ALL: [Self; 5] = [
        Self::CanView,
        Self::CanComment,
        Self::CanEdit,
        Self::FullAccess,
        Self::Owner,
    ];

    /// The capabilities the level grants.
    pub const fn capabilities(self) -> Capabilities {
        match self {
            Self::CanView => Capabilities::NONE,
            Self::CanComment => Capabilities::COMMENT,
            Self::CanEdit => Capabilities::COMMENT
                .union(Capabilities::EDIT_TASKS)
                .union(Capabilities::EDIT_NOTES),
            Self::FullAccess | Self::Owner => Capabilities::ALL,
        }
    }

    /// The level a person who is not the owner holds with `capabilities`, or `None` for a custom
    /// mask. Unknown bits are ignored.
    pub fn preset(capabilities: Capabilities) -> Option<Self> {
        let known = capabilities.known();
        [
            Self::CanView,
            Self::CanComment,
            Self::CanEdit,
            Self::FullAccess,
        ]
        .into_iter()
        .find(|level| level.capabilities() == known)
    }
}
