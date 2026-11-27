//! The scope kinds that may be shared.
//!
//! A kind joins the list only when its domain is ready to replicate inside a shared space. The
//! released list is empty, so a release build neither offers nor accepts any invitation. Both
//! the command layer that creates an invitation and the acceptance of a received one check the
//! same list.

use ganbaru_sync_contracts::ScopeKind;

#[cfg(all(feature = "test-shareable-scopes", not(debug_assertions)))]
compile_error!(
    "the test-shareable-scopes feature opens shareable scopes for tests and is refused in release builds"
);

/// The scope kinds a release build may share.
pub const RELEASED_SHAREABLE_SCOPE_KINDS: &[ScopeKind] = &[];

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
/// on that device's request over the parent's channel, refusing a person a child with its own
/// member list does not list, and sends the child's checkpoint to each enrolled device, so a
/// child moves no row away from a member it admits. Both the command layer and the sync
/// runtime's child founding request check it.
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

    #[test]
    fn the_child_space_switch_stands_apart_from_the_shareable_kinds() {
        assert!(ChildSpaces::released().is_open());
        assert!(!ChildSpaces::closed().is_open());
        let none = ShareableScopes::released();
        assert!(!none.allows(ScopeKind::NotesFolder));
        assert!(
            ChildSpaces::released().is_open(),
            "an empty kind list leaves the switch open"
        );
        let open_kinds = ShareableScopes::for_tests(&[ScopeKind::Project, ScopeKind::NotesFolder]);
        assert!(open_kinds.allows(ScopeKind::NotesFolder));
        assert!(
            !ChildSpaces::closed().is_open(),
            "an open kind leaves a closed switch closed"
        );
    }
}
