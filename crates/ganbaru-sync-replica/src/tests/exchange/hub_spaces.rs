//! The hub per space: the space handshake, the enrollment check each request of a shared
//! space passes before the hub answers it, and asset reach.

use super::{
    DirectTransport, HUB_DEVICE, PHONE_DEVICE, Replica, TABLET_DEVICE, Unreserved, contact_source,
    device_key, error_code, hub, hub_keys, open_hub, personal_space, png, reference, test_contact,
};
use crate::assets::{ASSET_REFUSED, ASSET_UNAVAILABLE};
use crate::authority::{self, Enrollment};
use crate::checkpoint::{
    BuiltCheckpoint, CHECKPOINT_RESTART, CHECKPOINT_UNAVAILABLE, CheckpointKeys, HubCheckpoints,
};
use crate::client::SyncTransport;
use crate::hub::{HubForwards, HubProposals, SyncHub};
use crate::keys::SpaceKeys;
use crate::peers::admission::MemberRefusal;
use crate::spaces::{PeerSpace, handshake, head_digest};
use crate::tests::{NOW_MS, VAULT_ID, acquire, add_note, block_on, person};
use crate::wire::{asset_key, asset_to_wire, bytes_to_wire};
use ganbaru_quick_notes::images;
use ganbaru_sync::assets::AssetRef;
use ganbaru_sync::{Engine, LocalWriter, SpaceContext};
use ganbaru_sync_contracts::{
    Charter, DeviceKind, EncryptionKeyPair, RowKey, ScopeKind, ScopeRoot, SignedCertificate,
    SpaceId, SpaceKind, VersionVector, WriterCertificate, WriterKeyPair, sign_certificate,
    sign_charter,
};
use ganbaru_sync_network::protocol::{
    ControlMessage, PROTOCOL_VERSION, SYNC_ASSET_CHUNK_BYTES, SyncAssetKey, SyncSpaceHead,
    encode_sync_proposal,
};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::watch;

/// The key of the writer the hub sequences the shared space rooted at `root` with. A writer
/// key belongs to one space.
fn writer_key(root: &str) -> WriterKeyPair {
    WriterKeyPair::from_seed(&Sha256::digest(root.as_bytes()).into()).expect("writer seed")
}

/// Founds a shared space rooted at the project `root` on the hub replica, anchored by the hub,
/// and enrolls `devices` in it.
async fn share(replica: &Replica, root: &str, devices: &[(&str, u8)]) -> SpaceContext {
    let anchor = hub_keys();
    let founder = person();
    let mut charter = Charter {
        space: replica.ctx.space,
        founder: founder.public_key(),
        kind: SpaceKind::Shared {
            parent: replica.ctx.space,
            root: ScopeRoot {
                kind: ScopeKind::Project,
                key: RowKey::new(root).expect("root key"),
            },
        },
        anchor_device_id: HUB_DEVICE.to_string(),
        anchor_device_key: anchor.device.public_key(),
        anchor_tls_fingerprint: [23; 32],
        anchor_admin_key: anchor.admin.public_key(),
        recovery_admin_key: anchor.recovery.admin,
        discovery_key: [24; 32],
        created_at_ms: i64::try_from(NOW_MS).expect("clock"),
    };
    charter.space = charter.shared_space_id().expect("shared space id");
    let charter = sign_charter(&charter, &founder).expect("sign charter");
    let ctx = SpaceContext {
        space: charter.charter.space,
        person_key: founder.public_key(),
    };
    let mut conn = acquire(&replica.pool).await;
    sqlx::query(
        "INSERT INTO sync_spaces
            (space_id, vault_id, kind, parent_space_id, state, created_at_ms)
         VALUES (?, ?, 'shared', ?, 'active', 1)",
    )
    .bind(ctx.space.as_bytes().as_slice())
    .bind(VAULT_ID)
    .bind(replica.ctx.space.as_bytes().as_slice())
    .execute(&mut *conn)
    .await
    .expect("record shared space");
    // A bind row naming the charter stands in for the personal log's child space entry while
    // the charter installs.
    sqlx::query(
        "INSERT INTO sync_binds
            (space_id, revision, child_space_id, scope_kind, root_key, charter_digest)
         SELECT ?1, COALESCE(MAX(revision), 0) + 1, ?2, 'project', ?3, ?4
         FROM sync_binds WHERE space_id = ?1",
    )
    .bind(replica.ctx.space.as_bytes().as_slice())
    .bind(ctx.space.as_bytes().as_slice())
    .bind(root)
    .bind(charter.hash().as_slice())
    .execute(&mut *conn)
    .await
    .expect("record the bind");
    let installed = replica
        .engine
        .install_charter(&mut conn, &ctx, &charter)
        .await;
    sqlx::query("DELETE FROM sync_binds WHERE space_id = ? AND child_space_id = ?")
        .bind(replica.ctx.space.as_bytes().as_slice())
        .bind(ctx.space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await
        .expect("drop the bind");
    installed.expect("install shared charter");
    let key = writer_key(root);
    let certificate = authority_certificate(&key);
    let mut reservation = Unreserved;
    for (device_id, fingerprint) in devices {
        let mut writer = LocalWriter {
            key: &key,
            certificate: &certificate,
            reservation: &mut reservation,
            keys: None,
        };
        authority::enroll(
            &replica.engine,
            &mut conn,
            &ctx,
            &anchor.admin,
            &mut writer,
            Enrollment {
                device_id: (*device_id).to_string(),
                device_key: device_key(device_id).public_key(),
                tls_fingerprint: [*fingerprint; 32],
                label: (*device_id).to_string(),
                device_kind: DeviceKind::Mobile,
            },
            NOW_MS,
        )
        .await
        .expect("enroll device");
    }
    ctx
}

/// The certificate the hub's device key signs for the authority writer `key`.
fn authority_certificate(key: &WriterKeyPair) -> SignedCertificate {
    let anchor = hub_keys();
    sign_certificate(
        &WriterCertificate {
            writer_key: key.public_key(),
            device_id: HUB_DEVICE.to_string(),
            device_key: anchor.device.public_key(),
            created_at_ms: i64::try_from(NOW_MS).expect("clock"),
            predecessor: None,
        },
        &anchor.device,
    )
    .expect("certify authority writer")
}

/// Removes `device_id` from the shared space `ctx` rooted at `root` on the hub replica.
async fn unshare(replica: &Replica, root: &str, ctx: &SpaceContext, device_id: &str) {
    let anchor = hub_keys();
    let key = writer_key(root);
    let certificate = authority_certificate(&key);
    let mut reservation = Unreserved;
    let mut writer = LocalWriter {
        key: &key,
        certificate: &certificate,
        reservation: &mut reservation,
        keys: None,
    };
    let mut conn = acquire(&replica.pool).await;
    authority::remove(
        &replica.engine,
        &mut conn,
        ctx,
        &anchor.admin,
        &mut writer,
        device_id,
        NOW_MS,
    )
    .await
    .expect("remove device");
}

/// A hub replica holding the removal of `PHONE_DEVICE` from the shared space rooted at `root`
/// without the key epoch the anchor seals after it, as a copy that received the anchor's
/// operations up to the removal holds it, and the context of that space.
async fn departing_phone(label: &str, root: &str) -> (Replica, SpaceContext) {
    let anchor = Replica::new(&format!("{label}-anchor"), HUB_DEVICE).await;
    let ctx = share(&anchor, root, &[(PHONE_DEVICE, 26), (TABLET_DEVICE, 30)]).await;
    let keys = SpaceKeys::new(
        device_key(HUB_DEVICE),
        EncryptionKeyPair::generate().expect("encryption key"),
    );
    let key = writer_key(root);
    let certificate = authority_certificate(&key);
    let mut reservation = Unreserved;
    let mut writer = LocalWriter {
        key: &key,
        certificate: &certificate,
        reservation: &mut reservation,
        keys: Some(&keys),
    };
    let mut conn = acquire(&anchor.pool).await;
    let charter = authority::charter_hash(&anchor.engine, &mut conn, &ctx)
        .await
        .expect("charter");
    let published = authority::device_key_proposal(ctx.space, charter, HUB_DEVICE, &keys, NOW_MS)
        .expect("sign the anchor's device key");
    authority::sequence(
        &anchor.engine,
        &mut conn,
        &ctx,
        &mut writer,
        &published,
        NOW_MS,
    )
    .await
    .expect("sequence")
    .expect("publish the anchor's device key");
    authority::start_key_epochs(
        &anchor.engine,
        &mut conn,
        &ctx,
        &hub_keys().admin,
        &mut writer,
        &hub_keys().recovery,
        NOW_MS,
    )
    .await
    .expect("start the key epochs")
    .expect("the founding kit starts them")
    .expect("a key epoch was sealed");
    authority::remove(
        &anchor.engine,
        &mut conn,
        &ctx,
        &hub_keys().admin,
        &mut writer,
        PHONE_DEVICE,
        NOW_MS,
    )
    .await
    .expect("remove the phone");
    let mut ops = anchor
        .engine
        .ops_after(&mut conn, &ctx, &VersionVector::new(), usize::MAX)
        .await
        .expect("read operations")
        .ops;
    ops.pop().expect("the key epoch after the removal");
    drop(conn);
    anchor.close().await;

    let served = Replica::new(&format!("{label}-served"), HUB_DEVICE).await;
    assert_eq!(share(&served, root, &[]).await, ctx);
    let mut conn = acquire(&served.pool).await;
    served
        .engine
        .store_many(&mut conn, &ctx, &ops, NOW_MS)
        .await
        .expect("store the operations up to the removal");
    assert_eq!(
        served
            .engine
            .pending_removal_devices(&mut conn, &ctx)
            .await
            .expect("pending removal"),
        vec![PHONE_DEVICE.to_string()]
    );
    drop(conn);
    (served, ctx)
}

/// The head digest the hub replica holds of `ctx`.
async fn digest(replica: &Replica, ctx: &SpaceContext) -> String {
    let mut conn = acquire(&replica.pool).await;
    let view = replica
        .engine
        .authorization(&mut conn, ctx)
        .await
        .expect("authorization");
    let stored = replica
        .engine
        .stored_vector(&mut conn, ctx)
        .await
        .expect("stored vector");
    head_digest(&ctx.space, view.as_ref(), &stored)
}

fn hello(space: &SpaceId, device_id: &str) -> ControlMessage {
    ControlMessage::SyncHello {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        manifest_version: Engine::vault().manifest().version,
        stored: Vec::new(),
        probe: None,
        listening: Vec::new(),
        build: None,
    }
}

fn record_get(space: &SpaceId, device_id: &str) -> ControlMessage {
    ControlMessage::SyncRecordGet {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        hashes: Vec::new(),
        writers: Vec::new(),
    }
}

/// Every request a device can name a space in, from `device_id` for `space`.
fn every_request(space: &SpaceId, device_id: &str, replica: &Replica) -> Vec<ControlMessage> {
    let space_id = space.to_hex();
    let device_id = device_id.to_string();
    let writer = replica.writer.id().to_hex();
    let image = png(64, 7);
    let asset = asset_to_wire(&reference(&image));
    vec![
        hello(space, &device_id),
        ControlMessage::SyncPush {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            ops: Vec::new(),
        },
        ControlMessage::SyncPull {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            known: Vec::new(),
            max_bytes: 1_024,
        },
        ControlMessage::SyncWait {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            known: Vec::new(),
        },
        ControlMessage::SyncHashes {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            writer: writer.clone(),
            from_seq: 1,
            limit: 16,
        },
        ControlMessage::SyncForkEvidence {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            writer: writer.clone(),
            evidence: Vec::new(),
        },
        ControlMessage::SyncWriterHead {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            writer,
        },
        ControlMessage::SyncAssetQuery {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            assets: vec![asset.clone()],
        },
        ControlMessage::SyncAssetGet {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            asset: asset.clone(),
            offset: 0,
        },
        ControlMessage::SyncAssetPut {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            asset,
            offset: 0,
            data: bytes_to_wire(&image),
        },
        ControlMessage::SyncPropose {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            proposal: encode_sync_proposal(
                &authority::propose(
                    *space,
                    [0; 32],
                    &hub_keys().admin,
                    authority::remove_entry(TABLET_DEVICE),
                    NOW_MS,
                )
                .expect("sign proposal"),
            ),
        },
        ControlMessage::SyncForward {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            settled: Vec::new(),
        },
        ControlMessage::SyncRecords {
            protocol_version: PROTOCOL_VERSION,
            space_id: space_id.clone(),
            device_id: device_id.clone(),
            cursor: Vec::new(),
            max_bytes: 1_024,
        },
        record_get(space, &device_id),
        ControlMessage::SyncRecordPush {
            protocol_version: PROTOCOL_VERSION,
            space_id,
            device_id,
            records: Vec::new(),
        },
    ]
}

fn offer(spaces: &[(SpaceId, Option<String>)]) -> BTreeMap<SpaceId, Option<String>> {
    spaces.iter().cloned().collect()
}

#[test]
fn a_device_enrolled_in_one_space_is_refused_every_request_of_another() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-refuse", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let closed = share(&hub_replica, "project-closed", &[(TABLET_DEVICE, 30)]).await;
        let (transport, _changes) = hub(&hub_replica);

        for request in every_request(&closed.space, PHONE_DEVICE, &hub_replica) {
            let name = format!("{request:?}");
            assert_eq!(
                error_code(transport.0.respond(request).await),
                "member_unknown",
                "{name}"
            );
        }

        // A valid handshake for the space that enrolls the phone opens no other space.
        let answered = handshake(
            &transport,
            PHONE_DEVICE,
            &offer(&[(open.space, None), (closed.space, None)]),
        )
        .await
        .expect("handshake");
        assert_eq!(
            answered,
            vec![PeerSpace {
                space: open.space,
                in_step: false
            }]
        );
        assert!(matches!(
            transport.0.respond(hello(&open.space, PHONE_DEVICE)).await,
            ControlMessage::SyncState { .. }
        ));
        for request in every_request(&closed.space, PHONE_DEVICE, &hub_replica) {
            let name = format!("{request:?}");
            assert_eq!(
                error_code(transport.0.respond(request).await),
                "member_unknown",
                "{name}"
            );
        }

        // A space the hub does not hold is answered like one that does not enroll the device.
        let absent = SpaceId::personal("vault-absent");
        for request in every_request(&absent, PHONE_DEVICE, &hub_replica) {
            assert_eq!(
                error_code(transport.0.respond(request).await),
                "member_unknown"
            );
        }
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_names_only_offered_spaces_that_enroll_the_device() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-handshake", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let closed = share(&hub_replica, "project-closed", &[(TABLET_DEVICE, 30)]).await;
        let (transport, _changes) = hub(&hub_replica);
        let personal = personal_space();

        // Only the offered space comes back, though the hub also enrolls the phone in another.
        let answered = handshake(&transport, PHONE_DEVICE, &offer(&[(personal, None)]))
            .await
            .expect("handshake");
        assert_eq!(
            answered.iter().map(|peer| peer.space).collect::<Vec<_>>(),
            vec![personal]
        );

        // A device no offered space enrolls learns nothing, not even that the spaces exist.
        for device in ["device-stranger", PHONE_DEVICE] {
            let answered = handshake(
                &transport,
                device,
                &offer(&[
                    (closed.space, None),
                    (SpaceId::personal("vault-absent"), None),
                ]),
            )
            .await
            .expect("handshake");
            assert!(answered.is_empty(), "{device}");
        }
        let stranger = handshake(
            &transport,
            "device-stranger",
            &offer(&[(personal, None), (open.space, None)]),
        )
        .await
        .expect("handshake");
        assert!(stranger.is_empty());
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_handshake_reports_a_space_in_step_only_on_equal_head_digests() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-digest", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let (transport, _changes) = hub(&hub_replica);
        let personal = personal_space();
        let own = digest(&hub_replica, &open).await;
        let stale = head_digest(&open.space, None, &VersionVector::default());
        assert_ne!(own, stale);

        let answered = handshake(
            &transport,
            PHONE_DEVICE,
            &offer(&[
                (personal, Some(stale.clone())),
                (open.space, Some(own.clone())),
            ]),
        )
        .await
        .expect("handshake");
        assert_eq!(
            answered,
            vec![
                PeerSpace {
                    space: personal.min(open.space),
                    in_step: personal > open.space
                },
                PeerSpace {
                    space: personal.max(open.space),
                    in_step: personal < open.space
                },
            ]
        );
        let answered = handshake(
            &transport,
            PHONE_DEVICE,
            &offer(&[(open.space, Some(stale))]),
        )
        .await
        .expect("handshake");
        assert_eq!(
            answered,
            vec![PeerSpace {
                space: open.space,
                in_step: false
            }]
        );
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_answers_a_device_a_shared_space_removed_with_records_only() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-removed", HUB_DEVICE).await;
        let open = share(
            &hub_replica,
            "project-open",
            &[(PHONE_DEVICE, 26), (TABLET_DEVICE, 30)],
        )
        .await;
        unshare(&hub_replica, "project-open", &open, PHONE_DEVICE).await;
        let (transport, _changes) = hub(&hub_replica);

        let response = transport
            .request(ControlMessage::SyncSpaces {
                protocol_version: PROTOCOL_VERSION,
                device_id: PHONE_DEVICE.to_string(),
                spaces: vec![SyncSpaceHead {
                    space_id: open.space.to_hex(),
                    digest: Some(digest(&hub_replica, &open).await),
                }],
            })
            .await
            .expect("handshake");
        assert_eq!(
            response,
            ControlMessage::SyncSpaceList {
                spaces: vec![SyncSpaceHead {
                    space_id: open.space.to_hex(),
                    digest: None,
                }],
            },
            "a removed device gets no head digest"
        );
        assert_eq!(
            error_code(transport.0.respond(hello(&open.space, PHONE_DEVICE)).await),
            "member_removed"
        );
        assert!(matches!(
            transport
                .0
                .respond(record_get(&open.space, PHONE_DEVICE))
                .await,
            ControlMessage::SyncRecordFound { .. }
        ));
        assert!(matches!(
            transport.0.respond(hello(&open.space, TABLET_DEVICE)).await,
            ControlMessage::SyncState { .. }
        ));
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_answers_a_device_a_pending_shared_removal_names_with_records_only() {
    block_on(async {
        let (hub_replica, open) = departing_phone("hub-spaces-departing", "project-open").await;
        let (transport, _changes) = hub(&hub_replica);

        let response = transport
            .request(ControlMessage::SyncSpaces {
                protocol_version: PROTOCOL_VERSION,
                device_id: PHONE_DEVICE.to_string(),
                spaces: vec![SyncSpaceHead {
                    space_id: open.space.to_hex(),
                    digest: Some(digest(&hub_replica, &open).await),
                }],
            })
            .await
            .expect("handshake");
        assert_eq!(
            response,
            ControlMessage::SyncSpaceList {
                spaces: vec![SyncSpaceHead {
                    space_id: open.space.to_hex(),
                    digest: None,
                }],
            },
            "a departing device gets no head digest"
        );
        assert_eq!(
            error_code(transport.0.respond(hello(&open.space, PHONE_DEVICE)).await),
            "member_removed"
        );
        assert!(matches!(
            transport
                .0
                .respond(record_get(&open.space, PHONE_DEVICE))
                .await,
            ControlMessage::SyncRecordFound { .. }
        ));
        assert!(matches!(
            transport.0.respond(hello(&open.space, TABLET_DEVICE)).await,
            ControlMessage::SyncState { .. }
        ));
        hub_replica.close().await;
    });
}

#[test]
fn a_hub_its_shared_space_removed_hides_the_space_from_a_device_it_never_enrolled() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-hub-removed", TABLET_DEVICE).await;
        let open = share(
            &hub_replica,
            "project-open",
            &[(TABLET_DEVICE, 30), (PHONE_DEVICE, 26)],
        )
        .await;
        unshare(&hub_replica, "project-open", &open, TABLET_DEVICE).await;
        let (transport, _changes) = hub(&hub_replica);
        const STRANGER: &str = "device-stranger";
        let absent = SpaceId::personal("vault-absent");

        // The enrolled device learns that the hub was removed.
        assert_eq!(
            error_code(transport.0.respond(hello(&open.space, PHONE_DEVICE)).await),
            crate::hub::HUB_REMOVED
        );
        // A device the space never enrolled gets the answer of a space the hub does not hold.
        let refused = transport.0.respond(hello(&open.space, STRANGER)).await;
        assert_eq!(error_code(refused.clone()), "member_unknown");
        assert_eq!(refused, transport.0.respond(hello(&absent, STRANGER)).await);
        let response = transport
            .request(ControlMessage::SyncSpaces {
                protocol_version: PROTOCOL_VERSION,
                device_id: STRANGER.to_string(),
                spaces: vec![SyncSpaceHead {
                    space_id: open.space.to_hex(),
                    digest: None,
                }],
            })
            .await
            .expect("handshake");
        assert_eq!(
            response,
            ControlMessage::SyncSpaceList { spaces: Vec::new() }
        );
        hub_replica.close().await;
    });
}

fn asset_query(space: &SpaceId, image: &AssetRef) -> ControlMessage {
    ControlMessage::SyncAssetQuery {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: PHONE_DEVICE.to_string(),
        assets: vec![asset_to_wire(image)],
    }
}

fn asset_get(space: &SpaceId, image: &AssetRef) -> ControlMessage {
    ControlMessage::SyncAssetGet {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: PHONE_DEVICE.to_string(),
        asset: asset_to_wire(image),
        offset: 0,
    }
}

fn presence(response: ControlMessage) -> Vec<SyncAssetKey> {
    match response {
        ControlMessage::SyncAssetPresence { held } => held,
        other => panic!("expected the presence answer, got {other:?}"),
    }
}

#[test]
fn the_hub_serves_an_asset_only_in_a_space_that_reaches_it() {
    block_on(async {
        let mut hub_replica = Replica::new("hub-spaces-reach", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let bytes = png(64, 11);
        images::import_image(hub_replica.directory.path(), &bytes).expect("store image");
        let image = reference(&bytes);
        add_note(&mut *acquire(&hub_replica.pool).await, "note-reach").await;
        hub_replica.name_image("note-reach", 0, &image).await;
        hub_replica.seal().await;
        let (transport, _changes) = hub(&hub_replica);
        let personal = personal_space();

        // The personal note reaches the image, so only the personal space serves it, and the
        // shared space answers as if the hub lacked it.
        assert_eq!(
            presence(transport.0.respond(asset_query(&personal, &image)).await),
            vec![asset_key(&image)]
        );
        assert!(matches!(
            transport.0.respond(asset_get(&personal, &image)).await,
            ControlMessage::SyncAssetChunk { .. }
        ));
        assert_eq!(
            presence(transport.0.respond(asset_query(&open.space, &image)).await),
            Vec::new()
        );
        assert_eq!(
            error_code(transport.0.respond(asset_get(&open.space, &image)).await),
            ASSET_UNAVAILABLE
        );

        // A deleted note stops reaching the image, though the file stays until collection.
        sqlx::query("DELETE FROM quick_notes WHERE id = 'note-reach'")
            .execute(&hub_replica.pool)
            .await
            .expect("delete note");
        hub_replica.seal().await;
        assert_eq!(hub_replica.asset_bytes(&image), Some(bytes));
        assert_eq!(
            presence(transport.0.respond(asset_query(&personal, &image)).await),
            Vec::new()
        );
        assert_eq!(
            error_code(transport.0.respond(asset_get(&personal, &image)).await),
            ASSET_UNAVAILABLE
        );
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_takes_shared_space_uploads_only_from_its_writers_without_revealing_held_files() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-uploads", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let bytes = png(64, 12);
        images::import_image(hub_replica.directory.path(), &bytes).expect("store image");
        let image = reference(&bytes);
        let (transport, _changes) = hub(&hub_replica);
        let put = |space: &SpaceId, data: &[u8]| ControlMessage::SyncAssetPut {
            protocol_version: PROTOCOL_VERSION,
            space_id: space.to_hex(),
            device_id: PHONE_DEVICE.to_string(),
            asset: asset_to_wire(&image),
            offset: 0,
            data: bytes_to_wire(data),
        };

        // An enrolled device without a writer of the space uploads nothing to it.
        assert_eq!(
            error_code(transport.0.respond(put(&open.space, &bytes)).await),
            ASSET_REFUSED
        );

        // The hub holds the file, but no row reaches it, so an upload of its first half learns
        // nothing: it gets the answer of an absent file.
        let personal = personal_space();
        let half = bytes.len() / 2;
        assert_eq!(
            transport.0.respond(put(&personal, &bytes[..half])).await,
            ControlMessage::SyncAssetReceived {
                received: u32::try_from(half).expect("half size")
            }
        );
        assert_eq!(
            transport.0.respond(put(&personal, &bytes)).await,
            ControlMessage::SyncAssetReceived {
                received: image.byte_size()
            }
        );
        // Once the device delivered the file, it learns the hub holds it, though no row of the
        // space names it yet.
        assert_eq!(
            presence(transport.0.respond(asset_query(&personal, &image)).await),
            vec![asset_key(&image)]
        );
        assert_eq!(
            transport.0.respond(put(&personal, &bytes[..half])).await,
            ControlMessage::SyncAssetReceived {
                received: image.byte_size()
            }
        );
        hub_replica.close().await;
    });
}

#[test]
fn a_space_closed_by_a_superseded_bind_answers_record_exchange_only() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-closed", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        // An applied bind of the personal space that a later chain selection dropped.
        let mut conn = acquire(&hub_replica.pool).await;
        sqlx::query(
            "INSERT INTO sync_superseded_binds
                (space_id, revision, child_space_id, scope_kind, root_key)
             VALUES (?, 3, ?, 'project', 'project-open')",
        )
        .bind(hub_replica.ctx.space.as_bytes().as_slice())
        .bind(open.space.as_bytes().as_slice())
        .execute(&mut *conn)
        .await
        .expect("supersede bind");
        assert!(
            Engine::vault()
                .space_suspended(&mut conn, open.space)
                .await
                .expect("suspended")
        );
        drop(conn);
        let (transport, _changes) = hub(&hub_replica);

        for request in every_request(&open.space, PHONE_DEVICE, &hub_replica) {
            let name = format!("{request:?}");
            let records = request.is_record_exchange();
            let response = transport.0.respond(request).await;
            if records {
                // Record exchange reaches its own handler, which may still refuse the request
                // itself, such as an empty cursor.
                assert!(
                    !matches!(
                        &response,
                        ControlMessage::Error { code, .. } if code == crate::hub::SPACE_CLOSED
                    ),
                    "{name}: {response:?}"
                );
            } else {
                assert_eq!(error_code(response), crate::hub::SPACE_CLOSED, "{name}");
            }
        }
        let fetched = transport
            .0
            .respond(record_get(&open.space, PHONE_DEVICE))
            .await;
        assert!(
            !matches!(fetched, ControlMessage::Error { .. }),
            "{fetched:?}"
        );
        // The personal space stays open.
        assert!(!matches!(
            transport
                .0
                .respond(hello(&hub_replica.ctx.space, PHONE_DEVICE))
                .await,
            ControlMessage::Error { .. }
        ));
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_refuses_a_proposal_that_names_another_space_than_the_request() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-propose", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let (transport, _changes) = hub(&hub_replica);
        let personal = personal_space();
        for (request_space, proposal_space) in [(open.space, personal), (personal, open.space)] {
            let request = ControlMessage::SyncPropose {
                protocol_version: PROTOCOL_VERSION,
                space_id: request_space.to_hex(),
                device_id: PHONE_DEVICE.to_string(),
                proposal: encode_sync_proposal(
                    &authority::propose(
                        proposal_space,
                        [0; 32],
                        &hub_keys().admin,
                        authority::remove_entry(TABLET_DEVICE),
                        NOW_MS,
                    )
                    .expect("sign proposal"),
                ),
            };
            assert_eq!(
                error_code(transport.0.respond(request).await),
                "invalid_sync_request"
            );
        }
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_hands_shared_proposals_to_the_pass_and_forwards_none() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-assets", HUB_DEVICE).await;
        let open = share(&hub_replica, "project-open", &[(PHONE_DEVICE, 26)]).await;
        let handed: Arc<std::sync::Mutex<Vec<(String, SpaceId)>>> = Arc::default();
        let record = handed.clone();
        let proposals: HubProposals = Arc::new(move |device_id, proposal| {
            let record = record.clone();
            Box::pin(async move {
                record
                    .lock()
                    .expect("proposal record")
                    .push((device_id, proposal.proposal.space));
                Ok(Ok(7))
            })
        });
        // The forwards would hand this proposal, so an empty answer shows the hub never asks
        // for the forwards of a shared space.
        let held = authority::propose(
            open.space,
            [0; 32],
            &hub_keys().admin,
            authority::remove_entry(TABLET_DEVICE),
            NOW_MS,
        )
        .expect("sign proposal");
        let forwards: HubForwards = Arc::new(move |_, _| {
            let held = held.clone();
            Box::pin(async move { Ok(vec![held]) })
        });
        let transport = DirectTransport(
            SyncHub::new(open_hub(&hub_replica), tokio::sync::watch::Sender::new(0))
                .with_contact(contact_source(test_contact()))
                .with_proposals(proposals)
                .with_forwards(forwards),
        );
        for request in every_request(&open.space, PHONE_DEVICE, &hub_replica) {
            match request {
                // The pass of the shared space sequences the proposal or refuses it.
                ControlMessage::SyncPropose { .. } => assert_eq!(
                    transport.0.respond(request).await,
                    crate::wire::proposed_to_wire(Ok(7))
                ),
                ControlMessage::SyncForward { .. } => assert_eq!(
                    transport.0.respond(request).await,
                    ControlMessage::SyncForwarded {
                        proposals: Vec::new()
                    }
                ),
                _ => {}
            }
        }
        assert_eq!(
            *handed.lock().expect("proposal record"),
            vec![(PHONE_DEVICE.to_string(), open.space)]
        );
        hub_replica.close().await;
    });
}

#[test]
fn the_hub_refuses_a_device_enrolled_to_another_vault() {
    block_on(async {
        let hub_replica = Replica::new("hub-spaces-enrolled", HUB_DEVICE).await;
        let (transport, _changes) = hub(&hub_replica);
        let personal = personal_space();
        let handshake = || ControlMessage::SyncSpaces {
            protocol_version: PROTOCOL_VERSION,
            device_id: PHONE_DEVICE.to_string(),
            spaces: vec![SyncSpaceHead {
                space_id: personal.to_hex(),
                digest: None,
            }],
        };
        for request in [hello(&personal, PHONE_DEVICE), handshake()] {
            assert_eq!(
                error_code(transport.0.respond_paired("vault-other", request).await),
                "vault_mismatch"
            );
        }
        assert!(matches!(
            transport
                .0
                .respond_paired(VAULT_ID, hello(&personal, PHONE_DEVICE))
                .await,
            ControlMessage::SyncState { .. }
        ));
        // An enrolled device the log does not name yet is still answered for record exchange.
        assert_eq!(
            transport
                .0
                .respond_paired(
                    VAULT_ID,
                    ControlMessage::SyncSpaces {
                        protocol_version: PROTOCOL_VERSION,
                        device_id: "device-enrolled".to_string(),
                        spaces: vec![SyncSpaceHead {
                            space_id: personal.to_hex(),
                            digest: None,
                        }],
                    }
                )
                .await,
            ControlMessage::SyncSpaceList {
                spaces: vec![SyncSpaceHead {
                    space_id: personal.to_hex(),
                    digest: None,
                }],
            }
        );
        hub_replica.close().await;
    });
}

/// Answers every request with one fixed message.
struct Fixed(ControlMessage);

impl SyncTransport for Fixed {
    async fn request(&self, _message: ControlMessage) -> Result<ControlMessage, String> {
        Ok(self.0.clone())
    }
}

#[test]
fn a_hub_answer_naming_a_space_the_device_did_not_offer_is_refused() {
    block_on(async {
        let offered = SpaceId::personal("vault-offered");
        let other = SpaceId::personal("vault-unoffered");
        for space_id in [other.to_hex(), "not-a-space".to_string()] {
            let peer = Fixed(ControlMessage::SyncSpaceList {
                spaces: vec![SyncSpaceHead {
                    space_id,
                    digest: None,
                }],
            });
            assert!(
                handshake(&peer, PHONE_DEVICE, &offer(&[(offered, None)]))
                    .await
                    .is_err()
            );
        }
        let peer = Fixed(ControlMessage::SyncOps {
            ops: Vec::new(),
            more: false,
        });
        assert!(
            handshake(&peer, PHONE_DEVICE, &offer(&[(offered, None)]))
                .await
                .is_err()
        );
    });
}

#[test]
fn hub_head_digests_separate_spaces_logs_and_stored_operations() {
    let space = SpaceId::personal("vault-digest");
    let empty = VersionVector::default();
    let stored: VersionVector = [(
        ganbaru_sync_contracts::WriterId::from_bytes([9; ganbaru_sync_contracts::ids::ID_BYTES]),
        3,
    )]
    .into_iter()
    .collect();
    let base = head_digest(&space, None, &empty);
    assert_eq!(base, head_digest(&space, None, &empty));
    assert_eq!(
        base.len(),
        ganbaru_sync_network::protocol::SPACE_DIGEST_BYTES * 2
    );
    assert_ne!(
        base,
        head_digest(&SpaceId::personal("vault-other"), None, &empty)
    );
    assert_ne!(base, head_digest(&space, None, &stored));
}

/// A hub serving the replica's vault that builds checkpoints signed with the hub's device key,
/// and the checkpoints it holds.
fn checkpoint_hub(replica: &Replica) -> (DirectTransport, HubCheckpoints) {
    let keys: CheckpointKeys = Arc::new(|_| {
        Box::pin(async {
            let encryption = EncryptionKeyPair::generate().expect("encryption key");
            Ok(SpaceKeys::new(device_key(HUB_DEVICE), encryption))
        })
    });
    let checkpoints = HubCheckpoints::new(keys);
    let hub = SyncHub::new(open_hub(replica), watch::Sender::new(0))
        .with_checkpoints(checkpoints.clone());
    (DirectTransport(hub), checkpoints)
}

fn checkpoint_get(space: &SpaceId, device_id: &str, offset: u64) -> ControlMessage {
    ControlMessage::SyncCheckpointGet {
        protocol_version: PROTOCOL_VERSION,
        space_id: space.to_hex(),
        device_id: device_id.to_string(),
        offset,
    }
}

/// Marks `device_id` held for data, as a frozen anchor handover contest would.
async fn hold_device(replica: &Replica, device_id: &str) {
    let updated = sqlx::query("UPDATE sync_devices SET held = 1 WHERE device_id = ?")
        .bind(device_id)
        .execute(&replica.pool)
        .await
        .expect("hold device")
        .rows_affected();
    assert!(updated >= 1, "{device_id} is enrolled");
}

#[test]
fn a_checkpoint_goes_only_to_an_enrolled_device_of_a_shared_space() {
    block_on(async {
        let hub_replica = Replica::new("hub-checkpoint-refusals", HUB_DEVICE).await;
        let shared = share(&hub_replica, "project-shared", &[(PHONE_DEVICE, 26)]).await;
        let (transport, _checkpoints) = checkpoint_hub(&hub_replica);
        // The personal space has no checkpoint, whoever asks.
        let personal = transport
            .0
            .respond(checkpoint_get(&hub_replica.ctx.space, PHONE_DEVICE, 0))
            .await;
        assert!(
            matches!(&personal, ControlMessage::Error { .. }),
            "{personal:?}"
        );
        // A device the shared log never enrolled, and a space the hub does not hold, get the
        // same answer.
        for (space, device) in [
            (shared.space, TABLET_DEVICE),
            (SpaceId::personal("absent"), PHONE_DEVICE),
        ] {
            assert_eq!(
                error_code(transport.0.respond(checkpoint_get(&space, device, 0)).await),
                MemberRefusal::Unknown.code()
            );
        }
        hub_replica.close().await;
    });
}

#[test]
fn a_held_checkpoint_serves_only_its_recipient_while_the_log_still_admits_it() {
    block_on(async {
        let hub_replica = Replica::new("hub-checkpoint-recipient", HUB_DEVICE).await;
        let shared = share(
            &hub_replica,
            "project-shared",
            &[(PHONE_DEVICE, 26), (TABLET_DEVICE, 30)],
        )
        .await;
        let (transport, checkpoints) = checkpoint_hub(&hub_replica);
        let bytes = vec![9; SYNC_ASSET_CHUNK_BYTES + 5];
        checkpoints.hold(BuiltCheckpoint::new(
            shared.space,
            PHONE_DEVICE.to_string(),
            bytes.clone(),
        ));
        let next = SYNC_ASSET_CHUNK_BYTES as u64;
        match transport
            .0
            .respond(checkpoint_get(&shared.space, PHONE_DEVICE, 0))
            .await
        {
            ControlMessage::SyncCheckpointChunk { size, .. } => {
                assert_eq!(size, bytes.len() as u64);
            }
            other => panic!("expected a checkpoint chunk, got {other:?}"),
        }
        // Another device continuing that fetch reaches no byte of it.
        assert_eq!(
            error_code(
                transport
                    .0
                    .respond(checkpoint_get(&shared.space, TABLET_DEVICE, next))
                    .await
            ),
            CHECKPOINT_RESTART
        );
        // A hold the log gains after the build stops the recipient's fetch.
        hold_device(&hub_replica, PHONE_DEVICE).await;
        assert_eq!(
            error_code(
                transport
                    .0
                    .respond(checkpoint_get(&shared.space, PHONE_DEVICE, next))
                    .await
            ),
            MemberRefusal::Held.code()
        );
        hub_replica.close().await;
    });
}

#[test]
fn a_device_a_pending_removal_names_gets_no_checkpoint() {
    block_on(async {
        let (hub_replica, shared) =
            departing_phone("hub-checkpoint-departing", "project-open").await;
        let (transport, checkpoints) = checkpoint_hub(&hub_replica);
        checkpoints.hold(BuiltCheckpoint::new(
            shared.space,
            PHONE_DEVICE.to_string(),
            vec![9; 16],
        ));
        assert_eq!(
            error_code(
                transport
                    .0
                    .respond(checkpoint_get(&shared.space, PHONE_DEVICE, 0))
                    .await
            ),
            MemberRefusal::Removed.code()
        );
        hub_replica.close().await;
    });
}

#[test]
fn a_hub_without_checkpoints_or_a_space_it_still_joins_builds_none() {
    block_on(async {
        let hub_replica = Replica::new("hub-checkpoint-joining", HUB_DEVICE).await;
        let shared = share(&hub_replica, "project-shared", &[(PHONE_DEVICE, 26)]).await;
        let (plain, _changes) = hub(&hub_replica);
        assert_eq!(
            error_code(
                plain
                    .0
                    .respond(checkpoint_get(&shared.space, PHONE_DEVICE, 0))
                    .await
            ),
            CHECKPOINT_UNAVAILABLE
        );
        sqlx::query(
            "INSERT INTO sync_space_joins (space_id, revision, entry_hash) VALUES (?, 1, ?)",
        )
        .bind(shared.space.as_bytes().as_slice())
        .bind([7_u8; 32].as_slice())
        .execute(&hub_replica.pool)
        .await
        .expect("record the join");
        let (transport, _checkpoints) = checkpoint_hub(&hub_replica);
        for request in every_request(&shared.space, PHONE_DEVICE, &hub_replica)
            .into_iter()
            .chain([checkpoint_get(&shared.space, PHONE_DEVICE, 0)])
        {
            let name = format!("{request:?}");
            let records = request.is_record_exchange();
            let response = transport.0.respond(request).await;
            if records {
                assert!(
                    !matches!(
                        &response,
                        ControlMessage::Error { code, .. } if code == crate::hub::SPACE_JOINING
                    ),
                    "{name}: {response:?}"
                );
            } else {
                assert_eq!(error_code(response), crate::hub::SPACE_JOINING, "{name}");
            }
        }
        hub_replica.close().await;
    });
}
