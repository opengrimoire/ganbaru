//! The way the vault's own devices reach the companion of their anchor server.
//!
//! A shared space names the companion only by the address other people use. A router can hide
//! that address from the devices behind it, which then reach the companion next to the full
//! copy. Only the vault's own log holds that inner address, so it is added when a connection is
//! made and never to a [`RelayTarget`], which is compared, stored, and shared.

use super::RelayTarget;
use crate::companion_setup::inner_endpoints;
use ganbaru_sync_contracts::Server;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};

/// The routes in use, by the certificate fingerprint of the companion.
static ROUTES: LazyLock<Mutex<BTreeMap<[u8; 32], Weak<InnerRoute>>>> =
    LazyLock::new(Mutex::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The inner addresses of one companion. Every connection of this process to the certificate
/// uses them while a holder keeps the route.
#[derive(Debug)]
pub(crate) struct InnerRoute {
    fingerprint: [u8; 32],
    inner: Vec<String>,
    /// The endpoint that answered last, which the next connection asks first.
    last: Mutex<Option<String>>,
}

impl InnerRoute {
    /// Makes `held` the route to the companion of `server`, the server the vault's own log
    /// names. A route that did not change stays, with the address that answered last.
    pub(crate) fn keep(held: &mut Option<Arc<Self>>, server: Option<&Server>) {
        let wanted = server.and_then(|server| {
            let companion = server.companion.as_ref()?;
            let inner = inner_endpoints(server);
            (!inner.is_empty()).then_some((companion.certificate_fingerprint, inner))
        });
        let Some((fingerprint, inner)) = wanted else {
            *held = None;
            return;
        };
        if held
            .as_ref()
            .is_some_and(|route| route.fingerprint == fingerprint && route.inner == inner)
        {
            return;
        }
        let route = Arc::new(Self {
            fingerprint,
            inner,
            last: Mutex::default(),
        });
        let mut routes = lock(&ROUTES);
        routes.retain(|_, route| route.strong_count() > 0);
        routes.insert(fingerprint, Arc::downgrade(&route));
        drop(routes);
        *held = Some(route);
    }

    /// The route to the certificate of `target`, when the vault has one.
    pub(super) fn to(target: &RelayTarget) -> Option<Arc<Self>> {
        lock(&ROUTES)
            .get(&target.certificate_fingerprint)?
            .upgrade()
    }

    /// The endpoints to try for `target`, in order: the one that answered last, then the ones
    /// the target names, then the inner ones.
    pub(super) fn endpoints(&self, target: &RelayTarget) -> Vec<String> {
        let mut endpoints: Vec<String> = target
            .endpoints
            .iter()
            .chain(&self.inner)
            .cloned()
            .collect();
        if let Some(last) = &*lock(&self.last)
            && let Some(position) = endpoints.iter().position(|endpoint| endpoint == last)
        {
            endpoints[..=position].rotate_right(1);
        }
        endpoints
    }

    /// Notes that `endpoint` answered.
    pub(super) fn answered(&self, endpoint: &str) {
        let mut last = lock(&self.last);
        if last.as_deref() != Some(endpoint) {
            *last = Some(endpoint.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_sync_contracts::{Companion, ServerMode};

    fn anchor(fingerprint: u8) -> Server {
        Server {
            mode: ServerMode::Anchor,
            endpoints: vec![
                "192.168.1.20:43823".to_string(),
                "203.0.113.9:43823".to_string(),
            ],
            certificate_fingerprint: [1; 32],
            companion: Some(Companion {
                endpoints: vec!["203.0.113.9:43824".to_string()],
                certificate_fingerprint: [fingerprint; 32],
                port: 43824,
            }),
        }
    }

    fn target(server: &Server) -> RelayTarget {
        let companion = server.companion.as_ref().expect("companion");
        RelayTarget {
            endpoints: companion.endpoints.clone(),
            certificate_fingerprint: companion.certificate_fingerprint,
        }
    }

    #[test]
    fn the_address_that_answered_last_is_asked_first() {
        const PUBLIC: &str = "203.0.113.9:43824";
        const INNER: &str = "192.168.1.20:43824";
        let server = anchor(201);
        let target = target(&server);
        let mut held = None;
        InnerRoute::keep(&mut held, Some(&server));
        let route = InnerRoute::to(&target).expect("a route");
        assert_eq!(route.endpoints(&target), [PUBLIC, INNER]);
        route.answered(INNER);
        assert_eq!(route.endpoints(&target), [INNER, PUBLIC]);
        // Reading the same log again forgets nothing.
        InnerRoute::keep(&mut held, Some(&server));
        let route = InnerRoute::to(&target).expect("a route");
        assert_eq!(route.endpoints(&target), [INNER, PUBLIC]);
        route.answered(PUBLIC);
        assert_eq!(route.endpoints(&target), [PUBLIC, INNER]);
    }

    #[test]
    fn a_route_ends_with_the_companion_the_log_names() {
        let server = anchor(202);
        let target = target(&server);
        let mut held = None;
        InnerRoute::keep(&mut held, Some(&server));
        assert!(InnerRoute::to(&target).is_some());
        let off = Server {
            companion: None,
            ..server.clone()
        };
        InnerRoute::keep(&mut held, Some(&off));
        assert!(InnerRoute::to(&target).is_none());
        InnerRoute::keep(&mut held, Some(&server));
        assert!(InnerRoute::to(&target).is_some());
        drop(held.take());
        assert!(InnerRoute::to(&target).is_none());
        InnerRoute::keep(&mut held, None);
        assert!(held.is_none());
    }
}
