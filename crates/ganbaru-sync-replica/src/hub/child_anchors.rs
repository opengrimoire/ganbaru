//! Where the desktops that anchor member-founded child spaces listen, as the hub of their
//! parent space heard it.
//!
//! A member who founds a private conversation anchors its child space on their own desktop,
//! which the other members of the project have never dialed. That desktop names its member
//! listener endpoints in the sync hellos of the parent space, and the parent's hub reports them
//! in that space's sync states, so the members reach the child's anchor directly over the same
//! networks they reach the project's anchor on, with no relay; the parent's anchor dials them
//! itself. The hub keeps the endpoints in memory only, takes them only from a live device the
//! parent's log points a bound child at, its founder or an admin's desktop that took it, and
//! reports them only to live devices of the parent, never to a held one. Which certificate
//! an endpoint must present always comes from the log, so a stale endpoint can at worst make a
//! dial fail.

use crate::peers::book::PeerEndpoints;
use ganbaru_sync::local;
use ganbaru_sync_contracts::SpaceId;
use ganbaru_sync_network::protocol::MemberEndpoint;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The child anchor endpoints a hub heard, by parent space.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChildAnchors(Arc<Mutex<HashMap<SpaceId, PeerEndpoints>>>);

impl ChildAnchors {
    /// Records that `device_id` announced listening on `endpoints` in a hello of `parent`,
    /// received at `received_ms`. A device that founded no child the parent binds is ignored,
    /// and an announcement with no endpoint forgets the device's earlier ones.
    pub(crate) async fn observe(
        &self,
        conn: &mut SqliteConnection,
        parent: SpaceId,
        device_id: &str,
        endpoints: &[String],
        received_ms: u64,
    ) -> Result<(), String> {
        let founds = local::bound_children(conn, parent)
            .await
            .map_err(|error| format!("read the children of a shared space: {error}"))?
            .iter()
            .any(|child| child.anchor_device_id.as_deref() == Some(device_id));
        let mut spaces = self
            .0
            .lock()
            .map_err(|_| "child anchor endpoints are unavailable".to_string())?;
        let known = spaces.entry(parent).or_default();
        known.forget(device_id);
        if founds {
            known.observe(device_id, endpoints, received_ms);
        }
        if known.is_empty() {
            spaces.remove(&parent);
        }
        Ok(())
    }

    /// The endpoints a sync state of `parent` reports to `requester`, leaving out its own.
    pub(crate) fn report(&self, parent: &SpaceId, requester: &str) -> Vec<MemberEndpoint> {
        let Ok(spaces) = self.0.lock() else {
            return Vec::new();
        };
        spaces
            .get(parent)
            .map(|known| {
                known
                    .report()
                    .into_iter()
                    .filter(|member| member.device_id != requester)
                    .collect()
            })
            .unwrap_or_default()
    }
}
