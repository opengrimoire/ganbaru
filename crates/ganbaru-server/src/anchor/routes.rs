//! What an anchor answers besides sync: the setup conversation, and snapshot copies for devices
//! that bootstrap from it.
//!
//! Setup is reachable without a client certificate. Nothing happens before the peer proves the
//! setup secret, and a wrong proof costs the peer the connection, not the secret.

use super::activation::{Upload, activate};
use super::host::AnchorHost;
use crate::server::unix_time_ms;
use ganbaru_sync::{AuthorizationView, Engine, SpaceContext, local};
use ganbaru_sync_contracts::{AdminPublicKey, DeviceKind, DeviceRole, SpaceId, device_id_matches};
use ganbaru_sync_network::pairing::{PinnedCharter, certificate_fingerprint};
use ganbaru_sync_network::protocol::anchor::{
    self, AnchorSpace, NO_VAULT_CODE, NOT_ADMIN_CODE, SETUP_REFUSED_CODE,
};
use ganbaru_sync_network::protocol::relay::RelaySetupToken;
use ganbaru_sync_network::protocol::{
    self, BundleMetadata, ControlMessage, decode_certificate_fingerprint, decode_sync_admin_key,
    decode_sync_device_key, encode_sync_admin_key, encode_sync_charter, encode_sync_device_key,
    read_control_limited, relay, validate_identifier, write_control,
};
use ganbaru_sync_replica::anchor_link::local_compatibility;
use ganbaru_sync_replica::authority::{Enrollment, admin_enroll_entry, ensure_admin_key, propose};
use ganbaru_sync_replica::hub::SyncHub;
use ganbaru_sync_replica::peers::admission::MemberRefusal;
use ganbaru_sync_replica::serve::bundles::MemberBundles;
use ganbaru_sync_replica::serve::{
    COORDINATOR_BUSY_CODE, Peer, PreAuthGate, Routes, ServerStream, send_error, timeout_control,
};
use ganbaru_sync_replica::service::{SyncHost, blocking};
use ganbaru_sync_replica::writer::ensure_device_key;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

/// What the server calls itself in the device list.
const DEVICE_LABEL: &str = "Ganbaru server";
/// How long one chunk of an uploaded snapshot may take.
const CHUNK_TIMEOUT: Duration = Duration::from_secs(60);
const UPLOAD_BUSY_CODE: &str = "upload_busy";
const UPLOAD_REFUSED_CODE: &str = "upload_refused";
const WRONG_CODE: &str = "this setup code is wrong, used, or expired";
const NO_VAULT: &str = "this server runs no vault yet";

/// Setup state shared by every connection.
pub struct SetupRoute {
    pub host: AnchorHost,
    pub hub: SyncHub,
    pub commits: Arc<Notify>,
    pub version: &'static str,
    /// Held for one upload, which has fixed staging paths.
    pub upload: tokio::sync::Mutex<()>,
}

/// A desktop's request to join the vault, decoded from a validated [`ControlMessage::AnchorJoin`].
struct JoinRequest {
    enrollment: Enrollment,
    admin_key: AdminPublicKey,
}

impl JoinRequest {
    fn decode(
        device_id: String,
        label: String,
        device_key: &str,
        admin_key: &str,
        tls_fingerprint: &str,
    ) -> Result<Self, String> {
        Ok(Self {
            enrollment: Enrollment {
                device_id,
                device_key: decode_sync_device_key(device_key)?,
                tls_fingerprint: decode_certificate_fingerprint(tls_fingerprint)
                    .ok_or_else(|| "the device fingerprint is malformed".to_string())?,
                label,
                device_kind: DeviceKind::Desktop,
            },
            admin_key: decode_sync_admin_key(admin_key)?,
        })
    }
}

/// The routes of an anchor listener.
#[derive(Clone)]
pub struct AnchorRoutes {
    pub(super) setup: Arc<SetupRoute>,
    pub(super) bundles: MemberBundles,
    #[cfg(target_os = "linux")]
    pub(super) trials: super::companion::Trials,
}

impl AnchorRoutes {
    /// Answers the device `device_id`, which asked for a trial of the companion.
    async fn try_companion(
        &self,
        stream: &mut ServerStream,
        device_id: &str,
    ) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        let outcome = self.trials.start(device_id).await?;
        // Nothing confines a companion on other systems, whoever asks.
        #[cfg(not(target_os = "linux"))]
        let outcome = {
            let _ = device_id;
            Some(anchor::CompanionOutcome::Refused {
                reason: anchor::CompanionReason::Unsupported,
            })
        };
        match outcome {
            Some(outcome) => {
                let answer = ControlMessage::AnchorCompanion { outcome };
                timeout_control(write_control(stream, &answer)).await
            }
            None => {
                let message = "only an admin device can turn sharing through this server on";
                send_error(stream, NOT_ADMIN_CODE, message, false).await
            }
        }
    }
}
impl Routes for AnchorRoutes {
    fn handles(&self, request: &ControlMessage) -> bool {
        matches!(
            request,
            ControlMessage::AnchorHello { .. } | ControlMessage::AnchorCompanionStart { .. }
        ) || MemberBundles::handles(request)
    }

    async fn serve(
        &self,
        stream: &mut ServerStream,
        peer: Peer<'_>,
        request: ControlMessage,
    ) -> Result<(), String> {
        if let ControlMessage::AnchorHello {
            compatibility,
            client_nonce,
            ..
        } = request
        {
            let enrolled = peer.certificate.is_some();
            return self
                .setup
                .converse(stream, enrolled, &compatibility, &client_nonce, None)
                .await;
        }
        let (Some(admission), Some(recheck), Some(certificate)) =
            (peer.admission, peer.admission_source, peer.certificate)
        else {
            return Err("this request needs an enrolled device".to_string());
        };
        let fingerprint = certificate_fingerprint(certificate.as_ref());
        if matches!(request, ControlMessage::AnchorCompanionStart { .. }) {
            let device_id = match admission.certificate(&fingerprint) {
                Ok(_) if admission.is_held(&fingerprint) => Err(MemberRefusal::Held),
                known => known,
            };
            return match device_id {
                Ok(device_id) => self.try_companion(stream, device_id).await,
                Err(refusal) => {
                    let (code, message) = (refusal.code(), refusal.describe());
                    send_error(stream, code, message, refusal.retryable()).await
                }
            };
        }
        self.bundles
            .serve(
                stream,
                peer.manager,
                admission,
                recheck,
                &fingerprint,
                request,
            )
            .await
    }

    async fn serve_unauthenticated(
        &self,
        stream: &mut ServerStream,
        peer: Peer<'_>,
        request: ControlMessage,
        gate: &PreAuthGate,
    ) -> Result<(), String> {
        let ControlMessage::AnchorHello {
            compatibility,
            client_nonce,
            ..
        } = request
        else {
            return self.serve(stream, peer, request).await;
        };
        self.setup
            .converse(stream, false, &compatibility, &client_nonce, Some(gate))
            .await
    }
}

impl SetupRoute {
    /// Answers a setup greeting. An enrolled device that greets is asking which protocol this
    /// server speaks, so it gets the challenge alone, as does a peer that cannot continue.
    ///
    /// A peer without a certificate comes with its `gate`. A proof that holds moves it off the
    /// pre-authentication deadline and budget, or turns it away as busy when the setup budget
    /// is full.
    async fn converse(
        &self,
        stream: &mut ServerStream,
        enrolled: bool,
        compatibility: &protocol::SyncCompatibility,
        client_nonce: &str,
        gate: Option<&PreAuthGate>,
    ) -> Result<(), String> {
        let local = local_compatibility(self.version);
        let server_nonce = anchor::anchor_nonce()?;
        timeout_control(write_control(
            stream,
            &ControlMessage::AnchorChallenge {
                protocol_version: protocol::PROTOCOL_VERSION,
                compatibility: local.clone(),
                server_nonce: relay::encode_relay_bytes(&server_nonce),
            },
        ))
        .await?;
        if enrolled || protocol::ensure_compatible(&local, compatibility).is_err() {
            return Ok(());
        }
        let client_nonce = anchor::decode_anchor_nonce(client_nonce)?;
        let frame = read_control_limited(stream, protocol::MAX_UNAUTHENTICATED_CONTROL_BYTES);
        let (proof, vault_id) = match timeout_control(frame).await {
            Ok(ControlMessage::AnchorProof { proof, vault_id }) => (proof, vault_id),
            // The peer read the challenge and stopped, as a device of another protocol does.
            Ok(_) | Err(_) => return Ok(()),
        };
        let Some(secret) = self.proven_secret(&server_nonce, &client_nonce, &proof)? else {
            return refuse_setup(stream, WRONG_CODE).await;
        };
        if gate.is_some_and(|gate| !gate.setup_proven()) {
            return send_error(
                stream,
                COORDINATOR_BUSY_CODE,
                "this server is handling too many setups; retry shortly",
                true,
            )
            .await;
        }
        let vault_id = match self.proven_vault(&secret, vault_id)? {
            Ok(vault_id) => vault_id,
            Err(NO_VAULT) => return send_error(stream, NO_VAULT_CODE, NO_VAULT, false).await,
            Err(message) => return refuse_setup(stream, message).await,
        };
        let identity = self.identity(&vault_id).await?;
        timeout_control(write_control(stream, &identity)).await?;
        self.after_proof(stream, &vault_id, &secret).await
    }

    /// The live setup secret `proof` proves, `None` when it proves none.
    fn proven_secret(
        &self,
        server_nonce: &[u8; anchor::ANCHOR_NONCE_BYTES],
        client_nonce: &[u8; anchor::ANCHOR_NONCE_BYTES],
        proof: &str,
    ) -> Result<Option<RelaySetupToken>, String> {
        let Ok(proof) = anchor::decode_anchor_proof(proof) else {
            return Ok(None);
        };
        let Some(secret) = super::state::live_setup_secret(self.host.paths(), unix_time_ms())?
        else {
            return Ok(None);
        };
        let fingerprint = self.host.pairing().certificate().map(|certificate| {
            let digest: [u8; 32] = Sha256::digest(certificate.as_ref()).into();
            digest
        })?;
        let holds = anchor::verify_anchor_setup_proof(
            &secret,
            server_nonce,
            client_nonce,
            &fingerprint,
            &proof,
        );
        Ok(holds.then_some(secret))
    }

    /// The vault a peer that proved `secret` talks about, or why it cannot be served. Before
    /// activation the first vault asked for binds the code, and a code bound to another vault
    /// is refused as a wrong one. A peer that asks for no vault, as recovery does, binds nothing.
    fn proven_vault(
        &self,
        secret: &RelaySetupToken,
        asked: Option<String>,
    ) -> Result<Result<String, &'static str>, String> {
        let active = self.host.activation()?;
        Ok(match (asked, active) {
            (Some(asked), Some(active)) if asked != active.vault_id => {
                Err("this server already runs another vault")
            }
            (Some(asked), active) => {
                if validate_identifier("vault id", &asked).is_err() {
                    Err("this vault id is invalid")
                } else if active.is_none() && !self.bind(secret, &asked)? {
                    Err(WRONG_CODE)
                } else {
                    Ok(asked)
                }
            }
            (None, Some(active)) => Ok(active.vault_id),
            (None, None) => Err(NO_VAULT),
        })
    }

    fn bind(&self, secret: &RelaySetupToken, vault_id: &str) -> Result<bool, String> {
        super::state::bind_setup_vault(self.host.paths(), secret, vault_id)
    }

    /// What the server enrolls with, creating its keys for `vault_id` on first use.
    async fn identity(&self, vault_id: &str) -> Result<ControlMessage, String> {
        let keys = self.host.keys();
        let owned_vault_id = vault_id.to_string();
        let (device_key, admin_key) = blocking(move || {
            let device = ensure_device_key(&keys, &owned_vault_id)?;
            let admin =
                ensure_admin_key(&keys, &owned_vault_id, &SpaceId::personal(&owned_vault_id))?;
            Ok((device.public_key(), admin.public_key()))
        })
        .await?;
        Ok(ControlMessage::AnchorIdentity {
            device_id: self.host.own_device_id().to_string(),
            device_label: DEVICE_LABEL.to_string(),
            device_key: encode_sync_device_key(&device_key),
            admin_key: encode_sync_admin_key(&admin_key),
            space: self.active_space().await?,
        })
    }

    /// The space this server runs, `None` before activation.
    async fn active_space(&self) -> Result<Option<AnchorSpace>, String> {
        let Some(active) = self.host.activation()? else {
            return Ok(None);
        };
        let pool = self.host.connect_for_sync().await?;
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("open the vault: {error}"))?;
        let ctx = local::space_context(&mut conn, &active.vault_id)
            .await
            .map_err(|error| format!("read sync space: {error}"))?
            .ok_or_else(|| "this server has no sync space".to_string())?;
        let charter = Engine::vault()
            .charter(&mut conn, &ctx)
            .await
            .map_err(|error| format!("read sync charter: {error}"))?
            .ok_or_else(|| "this server has no charter".to_string())?;
        let view = Engine::vault()
            .authorization(&mut conn, &ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?
            .ok_or_else(|| "this server has no authorization log".to_string())?;
        Ok(Some(AnchorSpace {
            vault_id: active.vault_id,
            charter: encode_sync_charter(&charter),
            person_key: ctx.person_key.to_text(),
            kit_admin_key: encode_sync_admin_key(&view.kit_admin_key),
            recovery_admin_key: encode_sync_admin_key(&view.recovery_admin_key),
        }))
    }

    /// Serves the request that follows a proof, if any: a device often closes after it learned
    /// the server's keys.
    async fn after_proof(
        &self,
        stream: &mut ServerStream,
        vault_id: &str,
        secret: &RelaySetupToken,
    ) -> Result<(), String> {
        let frame = read_control_limited(stream, protocol::MAX_CONTROL_BYTES);
        match timeout_control(frame).await {
            Ok(ControlMessage::AnchorUpload {
                metadata,
                charter,
                person_key,
                take_anchor,
            }) => {
                let charter = PinnedCharter {
                    charter,
                    person_key,
                };
                self.upload(stream, vault_id, secret, metadata, charter, take_anchor)
                    .await
            }
            Ok(ControlMessage::AnchorRecover { proposal }) => {
                self.recover(stream, vault_id, secret, proposal).await
            }
            Ok(ControlMessage::AnchorJoin {
                device_id,
                device_label,
                device_key,
                admin_key,
                tls_fingerprint,
            }) => {
                let request = JoinRequest::decode(
                    device_id,
                    device_label,
                    &device_key,
                    &admin_key,
                    &tls_fingerprint,
                )?;
                self.join(stream, vault_id, secret, request).await
            }
            Ok(_) => {
                send_error(
                    stream,
                    SETUP_REFUSED_CODE,
                    "this request does not follow a setup proof",
                    false,
                )
                .await
            }
            Err(_) => Ok(()),
        }
    }

    async fn upload(
        &self,
        stream: &mut ServerStream,
        vault_id: &str,
        secret: &RelaySetupToken,
        metadata: BundleMetadata,
        charter: PinnedCharter,
        take_anchor: bool,
    ) -> Result<(), String> {
        let Ok(_upload) = self.upload.try_lock() else {
            return send_error(
                stream,
                UPLOAD_BUSY_CODE,
                "another upload is running on this server",
                true,
            )
            .await;
        };
        let local = local_compatibility(self.version);
        let admissible = metadata
            .validate()
            .and_then(|()| protocol::ensure_compatible_served(&local, &metadata.compatibility))
            .and_then(|()| {
                if metadata.vault_id != vault_id {
                    return Err("the snapshot belongs to another vault".to_string());
                }
                if self.host.activation()?.is_some() {
                    return Err("this server already runs a vault".to_string());
                }
                charter.verify(vault_id).map(drop)
            });
        if let Err(message) = admissible {
            return send_error(stream, UPLOAD_REFUSED_CODE, &message, false).await;
        }
        let paths = self.host.paths().clone();
        clear_incoming(&paths)?;
        timeout_control(write_control(
            stream,
            &ControlMessage::ResumeAt { offset: 0 },
        ))
        .await?;
        let digest = receive_archive(stream, &paths.upload_archive(), metadata.archive_bytes).await;
        let digest = match digest {
            Ok(digest) => digest,
            Err(message) => {
                clear_incoming(&paths)?;
                return Err(message);
            }
        };
        let closed =
            timeout_control(read_control_limited(stream, protocol::MAX_CONTROL_BYTES)).await;
        let complete = matches!(
            &closed,
            Ok(ControlMessage::BundleComplete { transfer_id })
                if *transfer_id == metadata.transfer_id
        );
        if !complete || digest != metadata.archive_sha256 {
            clear_incoming(&paths)?;
            return send_error(
                stream,
                UPLOAD_REFUSED_CODE,
                "the snapshot did not arrive intact",
                false,
            )
            .await;
        }
        if !super::state::setup_secret_is(&paths, secret)? {
            clear_incoming(&paths)?;
            return refuse_setup(stream, WRONG_CODE).await;
        }
        let activated = activate(
            &self.host,
            Upload {
                vault_id,
                charter: &charter,
                take_anchor,
            },
        )
        .await;
        clear_incoming(&paths)?;
        if let Err(message) = activated {
            return send_error(stream, UPLOAD_REFUSED_CODE, &message, false).await;
        }
        // A code printed between the check above and activation stays usable; the vault is
        // active either way.
        super::state::consume_setup_secret(&paths, secret)?;
        self.commits.notify_one();
        println!("Activated vault {vault_id}.");
        timeout_control(write_control(
            stream,
            &ControlMessage::AnchorActivated {
                vault_id: vault_id.to_string(),
            },
        ))
        .await
    }

    /// Hands a proposal the recovery admin key signed to the sequencer. The sequencer verifies it
    /// as it verifies any proposal, so the secret only lets a device reach it. An accepted proposal
    /// spends the proven secret, and a code printed since the proof stays usable.
    async fn recover(
        &self,
        stream: &mut ServerStream,
        vault_id: &str,
        secret: &RelaySetupToken,
        proposal: String,
    ) -> Result<(), String> {
        let answer = self
            .hub
            .respond(ControlMessage::SyncPropose {
                protocol_version: protocol::PROTOCOL_VERSION,
                space_id: ganbaru_sync_contracts::SpaceId::personal(vault_id).to_hex(),
                device_id: self.host.own_device_id().to_string(),
                proposal,
            })
            .await;
        if matches!(
            &answer,
            ControlMessage::SyncProposed {
                revision: Some(_),
                ..
            }
        ) {
            super::state::consume_setup_secret(self.host.paths(), secret)?;
        }
        timeout_control(write_control(stream, &answer)).await
    }

    /// Enrolls the desktop that proved the secret as an admin, signed with this server's admin
    /// key. A desktop the selected log already enrolls with the same keys gets the current
    /// revision, so a retry after the anchor collected the proposal succeeds. The secret is spent
    /// once the log enrolls the desktop, and a retry whose code was replaced since is refused.
    async fn join(
        &self,
        stream: &mut ServerStream,
        vault_id: &str,
        secret: &RelaySetupToken,
        request: JoinRequest,
    ) -> Result<(), String> {
        let Some((ctx, view)) = self.authorization(vault_id).await? else {
            return send_error(stream, NO_VAULT_CODE, NO_VAULT, false).await;
        };
        let enrollment = &request.enrollment;
        if !device_id_matches(&enrollment.device_id, &enrollment.tls_fingerprint) {
            return refuse_setup(stream, "the device id does not match its certificate").await;
        }
        let enrolled = view
            .devices
            .iter()
            .find(|device| device.device_id == request.enrollment.device_id);
        if let Some(device) = enrolled {
            let same = device.removed_revision.is_none()
                && device.device_key == request.enrollment.device_key
                && device.tls_fingerprint == request.enrollment.tls_fingerprint
                && device.role == DeviceRole::Admin(request.admin_key);
            if !same {
                return refuse_setup(stream, "the vault already knows this device id").await;
            }
            if !super::state::consume_setup_secret(self.host.paths(), secret)? {
                return refuse_setup(stream, WRONG_CODE).await;
            }
            let answer = ControlMessage::SyncProposed {
                revision: Some(view.revision),
                rejection: None,
            };
            return timeout_control(write_control(stream, &answer)).await;
        }
        let keys = self.host.keys();
        let owned_vault_id = vault_id.to_string();
        let admin = blocking(move || {
            ensure_admin_key(&keys, &owned_vault_id, &SpaceId::personal(&owned_vault_id))
        })
        .await?;
        let now_ms = u64::try_from(unix_time_ms())
            .map_err(|_| "the system clock is before the Unix epoch".to_string())?;
        let proposal = propose(
            ctx.space,
            view.charter,
            &admin,
            admin_enroll_entry(request.enrollment, request.admin_key),
            now_ms,
        )?;
        self.recover(
            stream,
            vault_id,
            secret,
            protocol::encode_sync_proposal(&proposal),
        )
        .await
    }

    /// The space context and selected authorization of `vault_id`, `None` when this server does
    /// not run it.
    async fn authorization(
        &self,
        vault_id: &str,
    ) -> Result<Option<(SpaceContext, AuthorizationView)>, String> {
        let Some(active) = self.host.activation()? else {
            return Ok(None);
        };
        if active.vault_id != vault_id {
            return Ok(None);
        }
        let pool = self.host.connect_for_sync().await?;
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| format!("open the vault: {error}"))?;
        let Some(ctx) = local::space_context(&mut conn, vault_id)
            .await
            .map_err(|error| format!("read sync space: {error}"))?
        else {
            return Ok(None);
        };
        let view = Engine::vault()
            .authorization(&mut conn, &ctx)
            .await
            .map_err(|error| format!("read sync authorization: {error}"))?;
        Ok(view.map(|view| (ctx, view)))
    }
}

async fn refuse_setup(stream: &mut ServerStream, message: &str) -> Result<(), String> {
    send_error(stream, SETUP_REFUSED_CODE, message, false).await
}

/// Empties the upload folder.
pub fn clear_incoming(paths: &super::state::DataPaths) -> Result<(), String> {
    let incoming = paths.incoming();
    match std::fs::remove_dir_all(&incoming) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("clear {}: {error}", incoming.display())),
    }
    ganbaru_atomic_files::create_private_directories(&incoming)
        .map_err(|error| format!("create {}: {error}", incoming.display()))
}

/// Reads exactly `bytes` archive bytes into `path` and returns their SHA-256 in hex.
async fn receive_archive(
    stream: &mut ServerStream,
    path: &std::path::Path,
    bytes: u64,
) -> Result<String, String> {
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|error| format!("create the upload: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; protocol::TRANSFER_CHUNK_BYTES];
    let mut remaining = bytes;
    while remaining > 0 {
        let want = usize::try_from(remaining)
            .unwrap_or(buffer.len())
            .min(buffer.len());
        let read = tokio::time::timeout(CHUNK_TIMEOUT, stream.read(&mut buffer[..want]))
            .await
            .map_err(|_| "the upload stalled".to_string())?
            .map_err(|error| format!("read the upload: {error}"))?;
        if read == 0 {
            return Err("the upload ended early".to_string());
        }
        let chunk = &buffer[..read];
        hasher.update(chunk);
        file.write_all(chunk)
            .await
            .map_err(|error| format!("write the upload: {error}"))?;
        remaining -= read as u64;
    }
    file.sync_all()
        .await
        .map_err(|error| format!("sync the upload: {error}"))?;
    Ok(format!("{:x}", hasher.finalize()))
}
