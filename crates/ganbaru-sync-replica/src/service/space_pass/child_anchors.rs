//! Direct reach of the desktops that anchor member-founded child spaces.
//!
//! A member who founds a private conversation anchors its child space on their own desktop. That
//! desktop names its member listener endpoints in the sync hellos of the parent space, the
//! parent's anchor reports them in the parent's sync states (see `crate::hub::child_anchors`),
//! and each member keeps the last report of the parent's anchor in a file of the parent space.
//! A member then links the founder's desktop as it links any shared anchor: at the reported
//! endpoints, under the dial policy, pinned to the certificate the parent's log enrolled for
//! that desktop. Two members on one network therefore enroll in and sync a private
//! conversation one of them founded without any relay.

use super::super::host::SyncHost;
use super::super::{Session, acquire, blocking};
use crate::hub::child_anchors::ChildAnchors;
use crate::now_ms;
use crate::peers::admission::fingerprint_hex;
use crate::peers::book::{PeerBook, PeerEndpoints};
use crate::writer::SpaceFiles;
use ganbaru_sync::{AuthorizationView, EnrolledDevice, SpaceContext, local};
use ganbaru_sync_contracts::{DeviceKind, SpaceId};
use ganbaru_sync_network::protocol::MemberEndpoint;
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet};

/// The parent spaces in `contexts` that bind a child space this device founded and holds, in
/// whose hellos this device names where it listens.
pub(super) async fn founded_parents(
    conn: &mut SqliteConnection,
    contexts: &[SpaceContext],
    own_device_id: &str,
) -> Result<BTreeSet<SpaceId>, String> {
    let held: BTreeSet<SpaceId> = contexts.iter().map(|ctx| ctx.space).collect();
    let mut parents = BTreeSet::new();
    for ctx in contexts {
        let children = local::bound_children(conn, ctx.space)
            .await
            .map_err(|error| format!("read the children of a shared space: {error}"))?;
        if children.iter().any(|child| {
            child.anchor_device_id.as_deref() == Some(own_device_id) && held.contains(&child.space)
        }) {
            parents.insert(ctx.space);
        }
    }
    Ok(parents)
}

/// The live desktops of the views in `views` this device is live in that founded a child
/// space the view's space binds, by device id and certificate fingerprint, other than this
/// device and the devices in `enrolled`.
pub(super) async fn founders_of<H: SyncHost>(
    personal: &Session<'_, H>,
    views: &[(SpaceId, AuthorizationView)],
    own_device_id: &str,
    enrolled: &BTreeSet<String>,
) -> Result<BTreeSet<(String, String)>, String> {
    let mut conn = acquire(&personal.pool).await?;
    let mut all = BTreeSet::new();
    for (space, view) in views {
        if crate::hub::log_refusal(view, own_device_id).is_some() {
            continue;
        }
        let founders: BTreeSet<String> = local::bound_children(&mut conn, *space)
            .await
            .map_err(|error| format!("read the children of a shared space: {error}"))?
            .into_iter()
            .filter_map(|child| child.anchor_device_id)
            .filter(|founder| founder != own_device_id && !enrolled.contains(founder))
            .collect();
        all.extend(
            live_desktops(view)
                .filter(|device| founders.contains(&device.device_id))
                .map(|device| {
                    (
                        device.device_id.clone(),
                        fingerprint_hex(&device.tls_fingerprint),
                    )
                }),
        );
    }
    Ok(all)
}

/// Keeps what the anchor of the space behind `files` reported of where child anchors listen,
/// limited to the live desktops of `view`, in place of the last report.
pub(super) async fn keep_report(
    files: SpaceFiles,
    view: &AuthorizationView,
    reported: &[MemberEndpoint],
) -> Result<(), String> {
    let live: BTreeSet<String> = live_desktops(view)
        .map(|device| device.device_id.clone())
        .collect();
    let mut endpoints = PeerEndpoints::default();
    endpoints.observe_reported(reported, &live, now_ms()?);
    let path = files.child_anchors_path();
    blocking(move || {
        let mut book = PeerBook::load(&path).unwrap_or_else(|error| {
            eprintln!("sync: replace the child anchor endpoints: {error}");
            PeerBook::empty(&path)
        });
        book.store(endpoints)
    })
    .await
}

/// The endpoints the anchors of `spaces` last reported for child anchors, and those this
/// device's own hubs heard in hellos of `spaces` it anchors, merged by device id. The anchor of a
/// parent space is reported nothing by anyone, so it reaches a child's anchor through what its
/// hub heard, as when the child's log removed it and its relay credential ended. A file that
/// cannot be read is reported and skipped.
pub(super) async fn reported<H: SyncHost>(
    personal: &Session<'_, H>,
    spaces: &[SpaceId],
    (heard, own_device_id): (&ChildAnchors, &str),
) -> BTreeMap<String, Vec<String>> {
    let paths: Vec<_> = spaces
        .iter()
        .map(|space| personal.files.space(space).child_anchors_path())
        .collect();
    let books = blocking(move || {
        Ok(paths
            .iter()
            .filter_map(|path| match PeerBook::load(path) {
                Ok(book) => Some(book),
                Err(error) => {
                    eprintln!("sync: read the child anchor endpoints: {error}");
                    None
                }
            })
            .collect::<Vec<_>>())
    })
    .await
    .unwrap_or_default();
    let mut merged: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for book in &books {
        for device_id in book.endpoints().devices() {
            let known = merged.entry(device_id.clone()).or_default();
            for endpoint in book.endpoints().endpoints(&device_id) {
                if !known.contains(&endpoint) {
                    known.push(endpoint);
                }
            }
        }
    }
    for space in spaces {
        for member in heard.report(space, own_device_id) {
            let known = merged.entry(member.device_id).or_default();
            if !known.contains(&member.endpoint) {
                known.push(member.endpoint);
            }
        }
    }
    merged
}

/// The desktops of `view` its log enrolled and did not remove.
fn live_desktops(view: &AuthorizationView) -> impl Iterator<Item = &EnrolledDevice> {
    view.devices
        .iter()
        .filter(|device| device.removed_revision.is_none() && device.kind == DeviceKind::Desktop)
}
