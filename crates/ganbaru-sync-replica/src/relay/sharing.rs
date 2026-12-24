//! The relay a vault delivers to other people through.

use super::RelayTarget;
use ganbaru_sync::AuthorizationView;
use ganbaru_sync_contracts::{Server, ServerMode};

/// The relay for sharing of the personal log `personal`, as a shared space names it: the relay
/// the log names, or the companion of the anchor it names. `None` when the vault has neither.
///
/// The answer goes to other people as it is, so it holds only what they use of a companion and
/// never the addresses or the certificate of the full copy. The personal space itself syncs
/// through [`RelayTarget::of`], which a companion never answers.
pub fn relay_for_sharing(personal: &AuthorizationView) -> Option<Server> {
    let server = personal.server.as_ref()?;
    match server.mode {
        ServerMode::Relay => Some(server.clone()),
        ServerMode::Anchor => server.companion.as_ref().map(|companion| Server {
            mode: ServerMode::Relay,
            endpoints: companion.endpoints.clone(),
            certificate_fingerprint: companion.certificate_fingerprint,
            companion: None,
        }),
    }
}

impl RelayTarget {
    /// Where [`relay_for_sharing`] listens.
    pub fn for_sharing(personal: &AuthorizationView) -> Option<Self> {
        relay_for_sharing(personal)
            .as_ref()
            .and_then(Self::of_server)
    }
}
