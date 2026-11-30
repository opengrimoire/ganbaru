//! The scope kinds that may be shared.
//!
//! A kind joins the list only when its domain is ready to replicate inside a shared space. A
//! release build shares Notes pages, projects, Chat channels, and Chat conversations: a forged
//! Create of a comment, thread, suggestion, task history row, or Chat timeline row under another
//! person's key is held, since the row's key commits to its creator, and a project share keeps
//! external working folders, reminders, and the Focus playlist, environment, and blocker choices
//! personal. A Chat share carries the timeline, memberships, and published agents with their
//! grants, while agent instructions, work assignments, remembered approvals, and executing state
//! stay personal; a private channel or direct conversation holds its rows in a child space that
//! reaches only the people it lists. Notes folders stay closed, because a folder row references
//! its project, which a folder share does not carry. Both the command layer that creates an
//! invitation and the acceptance of a received one check the same list.

use ganbaru_sync_contracts::ScopeKind;

#[cfg(all(feature = "test-shareable-scopes", not(debug_assertions)))]
compile_error!(
    "the test-shareable-scopes feature opens shareable scopes for tests and is refused in release builds"
);

/// The scope kinds a release build may share.
pub const RELEASED_SHAREABLE_SCOPE_KINDS: &[ScopeKind] = &[
    ScopeKind::NotesPage,
    ScopeKind::Project,
    ScopeKind::ChatChannel,
    ScopeKind::ChatConversation,
];

/// The scope kinds this build offers and accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareableScopes {
    kinds: Vec<ScopeKind>,
}

impl ShareableScopes {
    /// The released list.
    pub fn released() -> Self {
        Self {
            kinds: RELEASED_SHAREABLE_SCOPE_KINDS.to_vec(),
        }
    }

    /// A list that opens `kinds`, for tests only: this crate's, and other crates' through the
    /// `test-shareable-scopes` feature, which a release build refuses.
    #[cfg(any(test, feature = "test-shareable-scopes"))]
    pub fn for_tests(kinds: &[ScopeKind]) -> Self {
        Self {
            kinds: kinds.to_vec(),
        }
    }

    /// Whether a space of `kind` may be shared.
    pub fn allows(&self, kind: ScopeKind) -> bool {
        self.kinds.contains(&kind)
    }
}

/// Whether this build founds a space inside a shared space.
///
/// The switch is separate from [`ShareableScopes`], so opening a scope kind never opens child
/// founding and closing child founding never closes a kind. The released switch founds child
/// spaces: the parent's anchor enrolls each member's device into a child the parent's log binds
/// on that device's request over the parent's channel or the relay, refusing a person a child
/// with its own member list does not list, and sends the child's checkpoint to each enrolled
/// device.
///
/// The known gaps that remain are reviewed as limiting availability, never confidentiality or
/// authority: a child can leave a device without rows it should hold, or end a grant a bounded
/// number of passes late, but never shows a row to a person the child does not count or lets
/// anyone write beyond their grant. The tests record that classification, which is updated when
/// a gap is added; the behavior itself is covered by the enrollment, forge, and removal tests in
/// `ganbaru-sync` and `ganbaru-sync-replica`.
/// Both the command layer and the sync runtime's child founding request check the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildSpaces {
    open: bool,
}

impl ChildSpaces {
    /// The released switch, which founds child spaces.
    pub const fn released() -> Self {
        Self { open: true }
    }

    /// A switch that founds no child space: a shared root that would become one is refused
    /// before anything is asked.
    pub const fn closed() -> Self {
        Self { open: false }
    }

    /// Whether a space inside a shared space may be founded.
    pub const fn is_open(self) -> bool {
        self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a remaining child space gap costs. Only availability limits and bounded delays are
    /// accepted with released kinds; a gap of another effect blocks every release.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[expect(
        dead_code,
        reason = "the breaking effects classify a gap that must never be accepted"
    )]
    enum GapEffect {
        /// A device the child should reach holds none of its rows until the gap closes.
        Availability,
        /// A narrowing the log already holds takes effect a bounded number of passes late.
        BoundedDelay,
        /// A row reaches a device of a person the child does not count.
        Confidentiality,
        /// A writer acts beyond what the log grants at its revision.
        Authority,
    }

    /// The reviewed classification of the known child space gaps accepted with the released
    /// kinds, each with what it costs. It records a review rather than observing behavior, so a
    /// new gap is added here with its effect, and the behavior tests in `ganbaru-sync` and
    /// `ganbaru-sync-replica` pin what each gap does.
    const ACCEPTED_CHILD_GAPS: &[(&str, GapEffect)] = &[
        (
            "a device without the person key cannot certify itself, so it never enrolls in a child",
            GapEffect::Availability,
        ),
        (
            "a device linked to the parent's anchor never asks to enroll in a child, which misses \
             a child founded before an anchor handover outside the founder's personal log",
            GapEffect::Availability,
        ),
        (
            "relay enrollment needs a relay named on the child, a desktop anchor, a contact of \
             the anchoring person, a LAN exchange to confirm, and spaced requests",
            GapEffect::Availability,
        ),
        (
            "the founder's other linked devices are enrolled by the founding but receive no \
             delivery of the child's charter and rows",
            GapEffect::Availability,
        ),
        (
            "a project member's device learns of an earlier share adopted into the project only \
             by asking the project's anchor on the LAN, so a device that reaches that anchor \
             only through the relay never enrolls in it through the project",
            GapEffect::Availability,
        ),
        (
            "a person with both a direct and an inherited grant whom the parent removes has the \
             direct grant ended once the mirror has removed the inherited one, a bounded number \
             of mirror passes later",
            GapEffect::BoundedDelay,
        ),
    ];

    #[test]
    fn the_child_space_switch_stands_apart_from_the_shareable_kinds() {
        assert!(ChildSpaces::released().is_open());
        assert!(!ChildSpaces::closed().is_open());
        let released = ShareableScopes::released();
        assert!(!released.allows(ScopeKind::NotesFolder));
        assert!(
            ChildSpaces::released().is_open(),
            "a closed kind leaves the switch open"
        );
        let open_kinds = ShareableScopes::for_tests(&[ScopeKind::Project, ScopeKind::NotesFolder]);
        assert!(open_kinds.allows(ScopeKind::NotesFolder));
        assert!(
            !ChildSpaces::closed().is_open(),
            "an open kind leaves a closed switch closed"
        );
    }

    #[test]
    fn a_release_shares_notes_pages_projects_and_chat_alone() {
        let released = ShareableScopes::released();
        for kind in ScopeKind::ALL {
            assert_eq!(
                released.allows(kind),
                matches!(
                    kind,
                    ScopeKind::NotesPage
                        | ScopeKind::Project
                        | ScopeKind::ChatChannel
                        | ScopeKind::ChatConversation
                ),
                "{kind:?}: a folder references its project, which a folder share does not carry"
            );
        }
    }

    #[test]
    fn released_kinds_with_child_spaces_open_accept_only_availability_gaps() {
        assert!(ChildSpaces::released().is_open());
        assert!(!ShareableScopes::released().kinds.is_empty());
        for (gap, effect) in ACCEPTED_CHILD_GAPS {
            assert!(
                matches!(effect, GapEffect::Availability | GapEffect::BoundedDelay),
                "{gap}: a gap that shows rows to a person the child does not count, or lets a \
                 writer act beyond the log, blocks every released kind"
            );
        }
        assert_eq!(
            ACCEPTED_CHILD_GAPS
                .iter()
                .filter(|(_, effect)| *effect == GapEffect::BoundedDelay)
                .count(),
            1,
            "a new delay is reviewed before it is accepted"
        );
    }
}
