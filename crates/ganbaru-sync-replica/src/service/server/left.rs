//! Telling a full copy that the log stopped naming it.
//!
//! A server dials nobody, and devices stop dialing one the log does not name. A full copy that
//! delivers to other people would then keep its port open, as the last log it read says. So each
//! device that knew it brings it the newer log once.

use crate::anchor_link::ServerTarget;
use ganbaru_sync_contracts::Server;

/// How many passes try to reach a server that left. One that is gone for good costs no more.
const TRIES: u8 = 3;

/// The full copy that delivers to other people, and one that did until the log stopped naming it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::service) struct Deliveries {
    named: Option<ServerTarget>,
    left: Option<Left>,
}

/// A server that has not heard yet that it left.
#[derive(Debug, PartialEq, Eq)]
struct Left {
    target: ServerTarget,
    tries: u8,
}

impl Deliveries {
    /// Takes in the server the selected log names now.
    pub(super) fn follow(&mut self, server: Option<&Server>) {
        let target = server.and_then(ServerTarget::of_server);
        let is_named = |known: &ServerTarget| {
            target.as_ref().is_some_and(|target| {
                target.certificate_fingerprint == known.certificate_fingerprint
            })
        };
        // The usual exchange tells a named server everything.
        self.left.take_if(|left| is_named(&left.target));
        if let Some(known) = self.named.take_if(|known| !is_named(known)) {
            self.left = Some(Left {
                target: known,
                tries: TRIES,
            });
        }
        let delivers = server.is_some_and(|server| server.companion.is_some());
        self.named = target.filter(|_| delivers);
    }

    /// The server to tell in this pass, which uses up one try.
    pub(super) fn next_to_tell(&mut self) -> Option<ServerTarget> {
        let left = self.left.as_mut()?;
        let target = left.target.clone();
        left.tries -= 1;
        self.left.take_if(|left| left.tries == 0);
        Some(target)
    }

    /// The server heard it.
    pub(super) fn told(&mut self) {
        self.left = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync_contracts::{Companion, ServerMode};

    fn full_copy(certificate: u8, delivers: bool) -> Server {
        Server {
            mode: ServerMode::Anchor,
            endpoints: vec![format!("192.0.2.{certificate}:43823")],
            certificate_fingerprint: [certificate; 32],
            companion: delivers.then(|| Companion {
                endpoints: vec!["share.example.org:43824".to_string()],
                certificate_fingerprint: [0xc0; 32],
                port: 43824,
            }),
        }
    }

    /// The certificates told in the passes that follow the logs in `servers`, one log per pass.
    fn told(servers: &[Option<Server>]) -> Vec<Option<u8>> {
        let mut deliveries = Deliveries::default();
        servers
            .iter()
            .map(|server| {
                deliveries.follow(server.as_ref());
                deliveries
                    .next_to_tell()
                    .map(|target| target.certificate_fingerprint[0])
            })
            .collect()
    }

    #[test]
    fn a_removed_or_replaced_server_is_told_a_few_times() {
        let named = Some(full_copy(1, true));
        let removed = [named.clone(), named.clone(), None, None, None, None];
        assert_eq!(
            told(&removed),
            [None, None, Some(1), Some(1), Some(1), None]
        );
        let other = Some(full_copy(2, true));
        assert_eq!(
            told(&[named, other.clone(), other]),
            [None, Some(1), Some(1)]
        );
    }

    #[test]
    fn a_server_that_never_delivered_or_is_still_named_is_not_told() {
        let quiet = Some(full_copy(1, false));
        let named = Some(full_copy(1, true));
        assert_eq!(told(&[None, quiet.clone(), None]), [None; 3]);
        assert_eq!(told(&[named.clone(), quiet, None]), [None; 3]);
        assert_eq!(told(&[named.clone(), None, named]), [None, Some(1), None]);
    }

    #[test]
    fn a_server_that_heard_it_is_left_alone() {
        let mut deliveries = Deliveries::default();
        deliveries.follow(Some(&full_copy(1, true)));
        deliveries.follow(None);
        assert!(deliveries.next_to_tell().is_some());
        deliveries.told();
        deliveries.follow(None);
        assert_eq!(deliveries.next_to_tell(), None);
    }
}
