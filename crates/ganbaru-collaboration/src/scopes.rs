//! The scope kinds that may be shared.
//!
//! A kind joins the list only when its domain is ready to replicate inside a shared space. The
//! released list is empty, so a release build neither offers nor accepts any invitation. Notes
//! pages stay closed while a forged Create of a row it did not see can rewrite another
//! person's comment, and Notes folders also need their project, which no space carries. Both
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

#[cfg(all(feature = "test-child-spaces", not(debug_assertions)))]
compile_error!(
    "the test-child-spaces feature opens child space founding for tests and is refused in release builds"
);

/// Whether this build founds a space inside a shared space.
///
/// The switch is separate from [`ShareableScopes`], so opening a scope kind never opens child
/// founding. Every build founds none: a child bound in the parent's log would move rows away
/// from the parent's other members before their devices can be enrolled into the child, and a
/// parent member could no longer purge the parent. Both the command layer and the sync
/// runtime's child founding request check it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildSpaces {
    open: bool,
}

impl ChildSpaces {
    /// The released switch, which founds no child space.
    pub const fn released() -> Self {
        Self { open: false }
    }

    /// A switch that founds child spaces, for tests only: this crate's, and other crates'
    /// through the `test-child-spaces` feature, which a release build refuses.
    #[cfg(any(test, feature = "test-child-spaces"))]
    pub const fn open_for_tests() -> Self {
        Self { open: true }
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
    fn released_child_spaces_stay_closed_whatever_kinds_are_shareable() {
        assert!(!ChildSpaces::released().is_open());
        let open_kinds = ShareableScopes::for_tests(&[ScopeKind::Project, ScopeKind::NotesFolder]);
        assert!(open_kinds.allows(ScopeKind::NotesFolder));
        assert!(!ChildSpaces::released().is_open());
        assert!(ChildSpaces::open_for_tests().is_open());
    }
}
