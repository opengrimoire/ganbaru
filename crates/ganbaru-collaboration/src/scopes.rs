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
