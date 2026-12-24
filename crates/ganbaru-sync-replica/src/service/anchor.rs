//! Authority work of a desktop pass beyond the coordinator's own anchoring: proposals a
//! person asks for on this desktop, taking the anchor from the coordinator, the anchor duties
//! of an enrolled desktop that holds it, and the proposals the coordinator holds for such an
//! anchor.
//!
//! The coordinator keeps serving the hub and pairing after a handover, so
//! members keep dialing it. An enrolled desktop that anchors collects what the coordinator holds
//! through forward requests and sequences it with its own writer.

use super::{Session, SyncHost, acquire, blocking};
use crate::anchor_setup::ServerEnrollment;
use crate::authority::{self, ForcedHandover, ensure_admin_key};
use crate::client::{self, PeerIds, SyncTransport};
use crate::now_ms;
use crate::outbox::Outbox;
use crate::writer::ActiveWriter;
use ganbaru_sync::{AuthorizationView, ContestEntry};
use ganbaru_sync_contracts::{
    AdminKeyPair, DeviceKind, DeviceRole, Digest32, Enroll, Entry, KitCode, LateResolution,
    LateRow, ProposalRejection, RecoverySeed, ResolveLate, RowKey, Server, ServerConfig,
    ServerMode, SignedProposal, TableId, VersionVector,
};
use ganbaru_sync_network::pairing::PairingManager;
use ganbaru_sync_network::protocol::decode_sync_admin_key;
use std::collections::BTreeSet;
use tokio::sync::oneshot;

/// Authority work a person asks this desktop for, run by the next pass. Its debug form never
/// shows a recovery kit code.
#[derive(Clone, PartialEq, Eq)]
pub enum AuthorityAction {
    /// Seal a handover that makes this enrolled desktop the anchor.
    TakeAnchor,
    /// Propose making an enrolled desktop an admin with the admin key it sent at pairing.
    Promote(String),
    /// Install a new recovery key from the anchor and propose its recovery encryption key and
    /// recovery admin key. The printed kit keeps the lineage.
    RegenerateRecoveryKit,
    /// Replace the printed kit with a new one, signed with the recovery admin key the code of
    /// the current kit derives, from any enrolled desktop.
    RotateRecoveryKit(KitCode),
    /// Propose, signed with the recovery admin key the kit code derives, making this enrolled
    /// desktop an admin with its own admin key.
    UseRecoveryKit(KitCode),
    /// Propose removing a device this desktop quarantined.
    ProposeRemoval(String),
    /// Propose removing a device from the vault, refusing what the anchor would reject.
    Remove(String),
    /// Restore or discard one late change, which needs the local writer for a restore.
    ResolveLate(LateDecision),
    /// Seal a handover to this enrolled desktop without the anchor, after the anchor is lost.
    /// An admin desktop signs with its admin key; any other enrolled desktop signs with the
    /// recovery admin key the kit code derives, and then promotes itself to admin.
    ForceAnchor(ForceRequest),
    /// Seal, with this desktop's admin key, a yield to the stored handover with this hash in a
    /// contested epoch instance.
    Yield(Digest32),
    /// Seal, as the anchor of the instance the stored handover with this hash leaves, an
    /// objection to it.
    Object(Digest32),
    /// Propose enrolling an anchor server as an admin and naming it in the server configuration.
    EnrollServer(ServerEnrollment),
    /// Propose the vault's server configuration: the server devices reach, or none.
    SetServer(Option<Server>),
}

/// A forced handover a person asks for. Its debug form never shows the kit code.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ForceRequest {
    /// The kit code whose recovery admin key signs, or `None` for this desktop's admin key.
    pub kit: Option<KitCode>,
    /// The kit point to continue from, `None` for the default one.
    pub point: Option<ContestEntry>,
    /// Devices the person marked in the device review of a kit recovery.
    pub removals: Vec<String>,
}

impl std::fmt::Debug for ForceRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForceRequest")
            .field("kit", &self.kit.as_ref().map(|_| "<redacted>"))
            .field("point", &self.point)
            .field("removals", &self.removals)
            .finish()
    }
}

/// A kit recovery of the personal space that this desktop completed, which the shared spaces
/// the lost anchor anchored follow in the same pass. The kit code is wiped when this drops.
pub struct KitRecovery {
    /// The kit code the person typed.
    pub kit: KitCode,
    /// The device id of the personal anchor the recovery replaced.
    pub old_anchor: String,
    /// The devices the person marked in the device review, which the kit also removes from
    /// each shared space that follows.
    pub removals: Vec<String>,
}

/// What the proposal actions of a pass leave for the rest of it.
#[derive(Default)]
pub struct ProposalActions {
    /// The requests to take the anchor, which wait for the exchange of the pass.
    pub take_anchor: Vec<AuthorityRequest>,
    /// The names of the tables restored late changes wrote.
    pub restored: BTreeSet<String>,
    /// The kit recoveries of the personal space that sealed.
    pub kit_recoveries: Vec<KitRecovery>,
}

/// Which contest record a person asks this desktop to seal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContestStep {
    Yield,
    Object,
}

impl ContestStep {
    /// The action named in an error.
    fn verb(self) -> &'static str {
        match self {
            Self::Yield => "give way",
            Self::Object => "block the take",
        }
    }
}

/// An admin's decision on one late change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LateDecision {
    /// Revision of the removal that excluded the change.
    pub removal_revision: u64,
    /// Table of the row.
    pub table: TableId,
    /// Row key.
    pub row_key: String,
    /// Whether the late change is applied or dropped.
    pub resolution: LateResolution,
}

impl std::fmt::Debug for AuthorityAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TakeAnchor => formatter.write_str("TakeAnchor"),
            Self::Promote(device_id) => formatter.debug_tuple("Promote").field(device_id).finish(),
            Self::RegenerateRecoveryKit => formatter.write_str("RegenerateRecoveryKit"),
            Self::UseRecoveryKit(_) => formatter.write_str("UseRecoveryKit(<redacted>)"),
            Self::RotateRecoveryKit(_) => formatter.write_str("RotateRecoveryKit(<redacted>)"),
            Self::ProposeRemoval(device_id) => formatter
                .debug_tuple("ProposeRemoval")
                .field(device_id)
                .finish(),
            Self::Remove(device_id) => formatter.debug_tuple("Remove").field(device_id).finish(),
            Self::ResolveLate(decision) => formatter
                .debug_tuple("ResolveLate")
                .field(decision)
                .finish(),
            Self::ForceAnchor(request) => {
                formatter.debug_tuple("ForceAnchor").field(request).finish()
            }
            Self::Yield(handover) => formatter.debug_tuple("Yield").field(handover).finish(),
            Self::Object(handover) => formatter.debug_tuple("Object").field(handover).finish(),
            Self::EnrollServer(enrollment) => formatter
                .debug_tuple("EnrollServer")
                .field(&enrollment.device_id)
                .finish(),
            Self::SetServer(server) => formatter
                .debug_tuple("SetServer")
                .field(&server.as_ref().map(|server| server.mode))
                .finish(),
        }
    }
}

/// What an authority action produced. Its debug form never shows a recovery kit code.
#[derive(Clone, PartialEq, Eq)]
pub enum AuthorityAnswer {
    /// The proposal waits in the outbox for the anchor, or the action needed none.
    Proposed,
    /// The authorization revision of the handover this desktop sealed.
    Anchored(u64),
    /// The authorization revision of the forced handover, and its promotion when the kit
    /// signed it, with the device id of the anchor it replaced and how many entries after the
    /// handover have not landed yet; those that wait finish in the service loop.
    ForcedAnchor {
        revision: u64,
        old_anchor: String,
        incomplete: usize,
    },
    /// The authorization revision of the yield or objection this desktop sealed.
    Contested(u64),
    /// The regenerated recovery kit, which waits in the key store until the user saves it.
    RecoveryKit,
}

impl std::fmt::Debug for AuthorityAnswer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Proposed => formatter.write_str("Proposed"),
            Self::Anchored(revision) => formatter.debug_tuple("Anchored").field(revision).finish(),
            Self::ForcedAnchor {
                revision,
                old_anchor,
                incomplete,
            } => formatter
                .debug_struct("ForcedAnchor")
                .field("revision", revision)
                .field("old_anchor", old_anchor)
                .field("incomplete", incomplete)
                .finish(),
            Self::Contested(revision) => {
                formatter.debug_tuple("Contested").field(revision).finish()
            }
            Self::RecoveryKit => formatter.write_str("RecoveryKit"),
        }
    }
}

/// An authority action with where its answer goes, if anyone waits for it.
pub struct AuthorityRequest {
    pub action: AuthorityAction,
    pub reply: Option<oneshot::Sender<Result<AuthorityAnswer, String>>>,
}

impl AuthorityRequest {
    /// Sends the answer, or reports a failure nobody waits for.
    pub fn answer(self, outcome: Result<AuthorityAnswer, String>) {
        match self.reply {
            Some(reply) => {
                let _ = reply.send(outcome);
            }
            None => {
                if let Err(error) = outcome {
                    eprintln!("sync: {error}");
                }
            }
        }
    }
}

/// A forward request of an enrolled device, with where the proposals it collects go.
pub struct ForwardRequest {
    pub device_id: String,
    pub settled: Vec<(Digest32, ProposalRejection)>,
    pub reply: oneshot::Sender<Result<Vec<SignedProposal>, String>>,
}

/// The selected authorization view with this installation's device id and admin key.
struct AdminContext {
    view: AuthorizationView,
    device_id: String,
    admin: AdminKeyPair,
}

impl AdminContext {
    fn is_admin(&self) -> bool {
        authority::is_admin(&self.view, &self.device_id, &self.admin.public_key())
    }

    fn anchors(&self) -> bool {
        self.view.anchor_device_id == self.device_id
    }
}

impl<H: SyncHost> Session<'_, H> {
    /// This installation's admin key, created once.
    pub async fn admin_key(&self) -> Result<AdminKeyPair, String> {
        let keys = self.keys.clone();
        let vault_id = self.files.vault_id.clone();
        let space = self.ctx.space;
        blocking(move || ensure_admin_key(keys.as_ref(), &vault_id, &space)).await
    }

    async fn admin_context(&self, manager: &PairingManager) -> Result<AdminContext, String> {
        let view = {
            let mut conn = acquire(&self.pool).await?;
            self.engine
                .authorization(&mut conn, &self.ctx)
                .await
                .map_err(|error| format!("read sync authorization: {error}"))?
                .ok_or_else(|| "this device has not joined the vault's sync space".to_string())?
        };
        Ok(AdminContext {
            view,
            device_id: manager.device_id()?,
            admin: self.admin_key().await?,
        })
    }

    /// Signs `entry` with the admin key and places it in the outbox, where the anchor's pass,
    /// the next exchange, or the anchor's forward request picks it up.
    async fn queue_proposal(&self, admin: &AdminContext, entry: Entry) -> Result<(), String> {
        let proposal = authority::propose(
            self.ctx.space,
            admin.view.charter,
            &admin.admin,
            entry,
            now_ms()?,
        )?;
        self.place_proposal(proposal).await
    }

    /// Places a signed proposal in the outbox.
    async fn place_proposal(&self, proposal: SignedProposal) -> Result<(), String> {
        let path = self.space_files.outbox_path();
        blocking(move || {
            let mut outbox = Outbox::load(&path)?;
            outbox.add(proposal).map(|_| ())
        })
        .await
    }

    /// Runs every proposal action and answers it. Returns what the rest of the pass needs:
    /// the requests to take the anchor, the tables restored late changes wrote, and the kit
    /// recoveries that sealed.
    pub async fn run_proposal_actions(
        &self,
        manager: &PairingManager,
        vault_id: &str,
        is_hub: bool,
        writer: &mut Option<ActiveWriter>,
        requests: Vec<AuthorityRequest>,
    ) -> ProposalActions {
        let mut actions = ProposalActions::default();
        for request in requests {
            let outcome = match &request.action {
                AuthorityAction::TakeAnchor => {
                    actions.take_anchor.push(request);
                    continue;
                }
                AuthorityAction::ResolveLate(decision) => {
                    self.resolve_late(manager, writer, decision, &mut actions.restored)
                        .await
                }
                AuthorityAction::ForceAnchor(force) => {
                    let outcome = self.force_anchor(manager, is_hub, writer, force).await;
                    if let (Some(kit), Ok(AuthorityAnswer::ForcedAnchor { old_anchor, .. })) =
                        (&force.kit, &outcome)
                    {
                        actions.kit_recoveries.push(KitRecovery {
                            kit: kit.clone(),
                            old_anchor: old_anchor.clone(),
                            removals: force.removals.clone(),
                        });
                    }
                    outcome
                }
                AuthorityAction::Yield(handover) => {
                    self.contest(manager, writer, handover, ContestStep::Yield)
                        .await
                }
                AuthorityAction::Object(handover) => {
                    self.contest(manager, writer, handover, ContestStep::Object)
                        .await
                }
                action => self.propose_action(manager, vault_id, is_hub, action).await,
            };
            request.answer(outcome);
        }
        actions
    }

    /// Restores or discards one late change: a restore first seals the late values with the
    /// local writer, then both propose the decision so every replica records it once the anchor
    /// sequences it. Adds the table a restore wrote to `restored`.
    async fn resolve_late(
        &self,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        decision: &LateDecision,
        restored: &mut BTreeSet<String>,
    ) -> Result<AuthorityAnswer, String> {
        let admin = self.admin_context(manager).await?;
        if !admin.is_admin() {
            return Err("only an admin desktop can decide late changes".to_string());
        }
        let row = RowKey::new(decision.row_key.clone())
            .map_err(|_| "the late change names an invalid row".to_string())?;
        if decision.resolution == LateResolution::Restore {
            let Some(active) = writer.as_mut() else {
                return Err("the sync writer is not ready".to_string());
            };
            let mut conn = acquire(&self.pool).await?;
            let late = self
                .engine
                .late_changes(&mut conn, &self.ctx)
                .await
                .map_err(|error| format!("read late changes: {error}"))?
                .into_iter()
                .find(|late| {
                    late.removal_revision == decision.removal_revision
                        && late.table == decision.table
                        && late.row_key == decision.row_key
                })
                .ok_or_else(|| "the late change is already decided".to_string())?;
            let report = self
                .engine
                .restore_late_change(&mut conn, &self.ctx, &late, &mut active.local(), now_ms()?)
                .await
                .map_err(|error| format!("restore the late change: {error}"))?;
            drop(conn);
            if report.sealed_ops > 0 {
                self.record_commit(active).await?;
                if let Some(table) = self.engine.manifest().table(decision.table) {
                    restored.insert(table.name.to_string());
                }
            }
        }
        let entry = Entry::ResolveLate(ResolveLate {
            removal_revision: decision.removal_revision,
            rows: vec![LateRow {
                table: decision.table,
                row,
                resolution: decision.resolution,
            }],
        });
        self.queue_proposal(&admin, entry).await?;
        Ok(AuthorityAnswer::Proposed)
    }

    /// Runs one proposal action. `vault_id` names the vault whose enrolled devices the
    /// coordinator holds; a promotion needs the admin key an enrolled desktop sent at pairing, so
    /// only the coordinator promotes.
    pub async fn propose_action(
        &self,
        manager: &PairingManager,
        vault_id: &str,
        is_hub: bool,
        action: &AuthorityAction,
    ) -> Result<AuthorityAnswer, String> {
        let admin = self.admin_context(manager).await?;
        match action {
            AuthorityAction::UseRecoveryKit(code) => {
                return self.use_recovery_kit(&admin, code).await;
            }
            AuthorityAction::RotateRecoveryKit(code) => {
                return self.rotate_recovery_kit(admin, code).await;
            }
            // A quarantine on a device that is not an admin stays local.
            AuthorityAction::ProposeRemoval(_) if !admin.is_admin() => {
                return Ok(AuthorityAnswer::Proposed);
            }
            _ => {}
        }
        if !admin.is_admin() {
            return Err("only an admin desktop can change who belongs to the vault".to_string());
        }
        match action {
            AuthorityAction::TakeAnchor => {
                Err("taking the anchor runs after an exchange with the coordinator".to_string())
            }
            AuthorityAction::UseRecoveryKit(_) => {
                Err("the recovery kit action ran on the admin path".to_string())
            }
            AuthorityAction::ResolveLate(_) => {
                Err("deciding a late change runs with the sync writer".to_string())
            }
            AuthorityAction::ForceAnchor(_) => {
                Err("forcing the anchor runs with the sync writer".to_string())
            }
            AuthorityAction::EnrollServer(server) => {
                self.propose_server(&admin, server).await?;
                Ok(AuthorityAnswer::Proposed)
            }
            AuthorityAction::Yield(_) | AuthorityAction::Object(_) => {
                Err("a contest record runs with the sync writer".to_string())
            }
            AuthorityAction::SetServer(server) => {
                let entry = Entry::ServerConfig(ServerConfig {
                    server: server.clone(),
                });
                self.queue_proposal(&admin, entry).await?;
                Ok(AuthorityAnswer::Proposed)
            }
            AuthorityAction::Remove(device_id) => {
                if *device_id == admin.device_id {
                    return Err("this device cannot remove itself".to_string());
                }
                if *device_id == admin.view.anchor_device_id {
                    return Err("the anchor cannot be removed before a handover".to_string());
                }
                let live = admin.view.devices.iter().any(|device| {
                    device.device_id == *device_id && device.removed_revision.is_none()
                });
                if !live {
                    return Err("the device is not enrolled in the vault's sync space".to_string());
                }
                self.queue_proposal(&admin, authority::remove_entry(device_id))
                    .await?;
                Ok(AuthorityAnswer::Proposed)
            }
            AuthorityAction::Promote(device_id) => {
                if !is_hub {
                    return Err(
                        "only the coordinating computer holds the admin keys desktops sent"
                            .to_string(),
                    );
                }
                let peer = manager
                    .enrolled_peers_for(vault_id)?
                    .into_iter()
                    .find(|peer| peer.device_id == *device_id)
                    .ok_or_else(|| "the device is not enrolled in this vault".to_string())?;
                let key = peer
                    .sync_admin_key
                    .as_deref()
                    .ok_or_else(|| "only an enrolled desktop can become an admin".to_string())?;
                let key = decode_sync_admin_key(key)?;
                self.queue_proposal(&admin, authority::promote_entry(device_id, key))
                    .await?;
                Ok(AuthorityAnswer::Proposed)
            }
            AuthorityAction::RotateRecoveryKit(_) => {
                Err("the recovery kit action ran on the admin path".to_string())
            }
            AuthorityAction::RegenerateRecoveryKit => {
                let keys = self.keys.clone();
                let vault_id = self.files.vault_id.clone();
                let path = self.space_files.outbox_path();
                let space = self.ctx.space;
                let now = now_ms()?;
                // The service loop takes the kit lock here, not the command that waits for this
                // answer: the loop also takes it to found a space, so a command holding it while
                // it waits would stall the loop until the request timed out.
                let _kit = authority::RECOVERY_KIT_LOCK.lock().await;
                let seed = blocking(move || {
                    let mut outbox = Outbox::load(&path)?;
                    authority::regenerate_recovery_kit(
                        keys.as_ref(),
                        &vault_id,
                        &mut outbox,
                        &admin.view,
                        space,
                        &admin.admin,
                        now,
                    )
                })
                .await?;
                self.store_kit_keys(&seed, now).await?;
                Ok(AuthorityAnswer::RecoveryKit)
            }
            AuthorityAction::ProposeRemoval(device_id) => {
                let live = admin.view.devices.iter().any(|device| {
                    device.device_id == *device_id && device.removed_revision.is_none()
                });
                if !live || *device_id == admin.view.anchor_device_id {
                    // The anchor cannot be removed before a handover, and an unknown or removed
                    // device needs no removal; the quarantine alone keeps it out.
                    return Ok(AuthorityAnswer::Proposed);
                }
                self.queue_proposal(&admin, authority::remove_entry(device_id))
                    .await?;
                Ok(AuthorityAnswer::Proposed)
            }
        }
    }

    /// Uses the recovery kit on this enrolled desktop: proposes, signed with the recovery admin
    /// key, making it an admin with its own admin key, so it can take the anchor once the
    /// anchor sequences the proposal. The derived key is dropped at once.
    async fn use_recovery_kit(
        &self,
        admin: &AdminContext,
        code: &KitCode,
    ) -> Result<AuthorityAnswer, String> {
        if admin.is_admin() {
            return Err("this desktop is already an admin".to_string());
        }
        let device = admin
            .view
            .devices
            .iter()
            .find(|device| device.device_id == admin.device_id && device.removed_revision.is_none())
            .ok_or_else(|| "this desktop is not enrolled in the vault's sync space".to_string())?;
        if device.kind != DeviceKind::Desktop {
            return Err("only a desktop can become an admin".to_string());
        }
        let proposal = authority::recovery_promotion(
            &admin.view,
            self.ctx.space,
            code,
            &admin.device_id,
            admin.admin.public_key(),
            now_ms()?,
        )?;
        self.place_proposal(proposal).await?;
        Ok(AuthorityAnswer::Proposed)
    }

    /// Replaces the printed recovery kit on this enrolled desktop, admin or not, with a new kit
    /// that the kit `code` derives the signer for. The derived key lives only inside this call;
    /// the new seed waits in the key store until the user saves its kit.
    async fn rotate_recovery_kit(
        &self,
        admin: AdminContext,
        code: &KitCode,
    ) -> Result<AuthorityAnswer, String> {
        let live_desktop = admin.view.devices.iter().any(|device| {
            device.device_id == admin.device_id
                && device.removed_revision.is_none()
                && device.kind == DeviceKind::Desktop
        });
        if !live_desktop {
            return Err("only an enrolled desktop can replace the recovery kit".to_string());
        }
        let old_kit = authority::kit_admin(code)?;
        let keys = self.keys.clone();
        let vault_id = self.files.vault_id.clone();
        let path = self.space_files.outbox_path();
        let space = self.ctx.space;
        let now = now_ms()?;
        // Taken on the service loop, not by the waiting command, so founding on the same loop
        // never waits for a holder that waits for the loop.
        let _kit = authority::RECOVERY_KIT_LOCK.lock().await;
        let seed = blocking(move || {
            let mut outbox = Outbox::load(&path)?;
            authority::rotate_recovery_kit(
                keys.as_ref(),
                &vault_id,
                &mut outbox,
                &admin.view,
                space,
                &old_kit,
                now,
            )
        })
        .await?;
        self.store_kit_keys(&seed, now).await?;
        Ok(AuthorityAnswer::RecoveryKit)
    }

    /// Records the public keys of a new kit in the vault database, which keeps the keys of the
    /// latest kit this device made. Callers hold [`authority::RECOVERY_KIT_LOCK`].
    async fn store_kit_keys(&self, seed: &RecoverySeed, now: u64) -> Result<(), String> {
        let public = authority::recovery_public_keys(seed)?;
        let mut conn = acquire(&self.pool).await?;
        ganbaru_sync::local::store_recovery_kit_keys(&mut conn, &public, now)
            .await
            .map_err(|error| format!("store the recovery kit keys: {error}"))
    }

    /// Seals a handover that makes this desktop the anchor. Runs only after an exchange that
    /// left this device current with the coordinator, or with the anchor server when one
    /// anchors. The old anchor vector is the per-writer maximum of this device's stored vector
    /// and `reported`, what that peer reported storing in the exchange without the writers of
    /// devices this desktop quarantined, so the new anchor refuses removals until it knows every
    /// writer either stored. Proposals the old anchor sequenced after the exchange are
    /// superseded by the handover and return from the outboxes that hold them.
    pub async fn take_anchor(
        &self,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        reported: &VersionVector,
    ) -> Result<AuthorityAnswer, String> {
        let admin = self.admin_context(manager).await?;
        if admin.anchors() {
            return Err("this desktop already anchors the vault".to_string());
        }
        if !admin.is_admin() {
            return Err("only an admin desktop can take the anchor".to_string());
        }
        let Some(active) = writer.as_mut() else {
            return Err("the sync writer is not ready".to_string());
        };
        let mut conn = acquire(&self.pool).await?;
        let mut stored = self
            .engine
            .stored_vector(&mut conn, &self.ctx)
            .await
            .map_err(|error| format!("read sync stored vector: {error}"))?;
        stored.merge(reported);
        let revision = authority::seal_handover_here(
            &self.engine,
            &mut conn,
            &self.ctx,
            &admin.admin,
            &mut active.local(),
            Some(stored),
            now_ms()?,
        )
        .await?
        .map_err(|rejection| format!("take the anchor: {rejection}"))?;
        drop(conn);
        self.record_commit(active).await?;
        eprintln!("sync: this desktop took the anchor at authorization revision {revision}");
        Ok(AuthorityAnswer::Anchored(revision))
    }

    /// Forces the anchor to this enrolled desktop after the anchor is lost or stolen, without its
    /// stored vector, so operations only the lost anchor stored can become provisional again.
    /// With `kit`, the recovery admin key it derives signs the handover, the removal of the old
    /// anchor, and this desktop's promotion to admin when it is not one, and is dropped at once;
    /// a stolen anchor that removed this desktop does not stop it. Without it, an admin desktop
    /// signs with its admin key. The coordinator forces the anchor only from a lost server: while
    /// it anchors nothing is lost, and a desktop anchor reaches it, so a planned handover applies.
    /// A kit use may name the kit point it continues from and the devices the device review
    /// marked, which the kit key removes after the handover.
    async fn force_anchor(
        &self,
        manager: &PairingManager,
        is_hub: bool,
        writer: &mut Option<ActiveWriter>,
        request: &ForceRequest,
    ) -> Result<AuthorityAnswer, String> {
        let kit = request.kit.as_ref();
        if kit.is_none() && (request.point.is_some() || !request.removals.is_empty()) {
            return Err(
                "only the recovery kit chooses a point or removes reviewed devices".to_string(),
            );
        }
        let admin = self.admin_context(manager).await?;
        if admin.anchors() {
            return Err("this desktop already anchors the vault".to_string());
        }
        if is_hub && !super::peers::anchored_by_server(&admin.view) {
            return Err("the coordinator takes the anchor through a planned handover".to_string());
        }
        let device = admin
            .view
            .devices
            .iter()
            .find(|device| device.device_id == admin.device_id)
            .ok_or_else(|| "this desktop is not enrolled in the vault's sync space".to_string())?;
        if device.kind != DeviceKind::Desktop {
            return Err("only a desktop can anchor the vault".to_string());
        }
        // A stolen anchor may have removed this desktop from the selected chain. The kit can
        // still continue from an entry before that removal; an admin key cannot.
        if device.removed_revision.is_some() && kit.is_none() {
            return Err("this desktop is not enrolled in the vault's sync space".to_string());
        }
        let recovery;
        let kit_keys = kit.map(authority::kit_encryption).transpose()?;
        let (signer, promote) = match kit {
            Some(code) => {
                recovery = authority::kit_admin(code)?;
                let promote = (!admin.is_admin()).then(|| admin.admin.public_key());
                (&recovery, promote)
            }
            None if admin.is_admin() => (&admin.admin, None),
            None => {
                return Err(
                    "only an admin desktop or the recovery kit can take the anchor".to_string(),
                );
            }
        };
        let Some(active) = writer.as_mut() else {
            return Err("the sync writer is not ready".to_string());
        };
        let forced = ForcedHandover {
            signer,
            promote,
            point: request.point,
            removals: request.removals.clone(),
            recovery: kit_keys.as_ref(),
        };
        let path = self.space_files.outbox_path();
        let mut outbox = blocking(move || Outbox::load(&path)).await?;
        let quarantined = self.quarantined().await?;
        let mut conn = acquire(&self.pool).await?;
        let forced = authority::force_handover_here(
            &self.engine,
            &mut conn,
            &self.ctx,
            &forced,
            &mut active.local(),
            &mut outbox,
            &quarantined,
            now_ms()?,
        )
        .await;
        drop(conn);
        // The seal may have committed before a later step failed, so the writer record follows
        // what was sealed either way.
        self.record_commit(active).await?;
        let forced = forced?.map_err(|rejection| format!("take the anchor: {rejection}"))?;
        eprintln!(
            "sync: this desktop forced the anchor at authorization revision {} without the lost anchor, with {} follow-ups still to land",
            forced.revision, forced.incomplete
        );
        Ok(AuthorityAnswer::ForcedAnchor {
            revision: forced.revision,
            old_anchor: admin.view.anchor_device_id.clone(),
            incomplete: forced.incomplete,
        })
    }

    /// Seals, with this desktop's admin key, a yield to or an objection against the stored
    /// handover `handover` of a contested epoch instance.
    async fn contest(
        &self,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
        handover: &Digest32,
        step: ContestStep,
    ) -> Result<AuthorityAnswer, String> {
        let admin = self.admin_context(manager).await?;
        let Some(active) = writer.as_mut() else {
            return Err("the sync writer is not ready".to_string());
        };
        let mut conn = acquire(&self.pool).await?;
        let sealed = match step {
            ContestStep::Yield => {
                authority::yield_here(
                    &self.engine,
                    &mut conn,
                    &self.ctx,
                    &admin.admin,
                    handover,
                    &mut active.local(),
                    now_ms()?,
                )
                .await?
            }
            ContestStep::Object => {
                authority::object_here(
                    &self.engine,
                    &mut conn,
                    &self.ctx,
                    &admin.admin,
                    handover,
                    &mut active.local(),
                    now_ms()?,
                )
                .await?
            }
        };
        let revision = sealed.map_err(|rejection| format!("{}: {rejection}", step.verb()))?;
        drop(conn);
        self.record_commit(active).await?;
        Ok(AuthorityAnswer::Contested(revision))
    }

    /// The anchor duties of an enrolled desktop: reports the final rejections of the last
    /// forward and collects what the coordinator holds, sequences it, and sequences this
    /// desktop's own outbox. Returns whether it sealed anything, which the coordinator learns
    /// on the next exchange. The rejections live in memory only: after a restart the
    /// coordinator forwards the proposals again and they are rejected again. Removal cutoffs
    /// cover at least `covered`, the coordinator's last reported stored vector.
    pub async fn anchor_as_member<T: SyncTransport>(
        &self,
        transport: &T,
        ids: &PeerIds,
        writer: &mut Option<ActiveWriter>,
        settled: &mut Vec<(Digest32, ProposalRejection)>,
        covered: &VersionVector,
    ) -> Result<bool, String> {
        let Some(active) = writer.as_mut() else {
            return Ok(false);
        };
        let proposals = client::forward(transport, ids, settled).await?;
        settled.clear();
        let before = self.stored_head(active).await?;
        {
            let quarantined = self.quarantined().await?;
            let mut conn = acquire(&self.pool).await?;
            *settled = authority::sequence_forwarded(
                &self.engine,
                &mut conn,
                &self.ctx,
                &mut active.local(),
                &proposals,
                covered,
                &quarantined,
                now_ms()?,
            )
            .await?;
        }
        self.sequence_own_outbox(active, covered).await?;
        let after = self.record_commit(active).await?;
        Ok(after > before)
    }

    /// Queues what enrolling an anchor server takes: its enrollment as an admin, then the server
    /// configuration, skipping what the selected log or the outbox already holds so a repeated
    /// setup is harmless.
    async fn propose_server(
        &self,
        admin: &AdminContext,
        server: &ServerEnrollment,
    ) -> Result<(), String> {
        let path = self.space_files.outbox_path();
        let outbox = blocking(move || Outbox::load(&path)).await?;
        let waiting = |matches: &dyn Fn(&Entry) -> bool| {
            outbox
                .entries()
                .iter()
                .any(|entry| entry.pending() && matches(&entry.proposal.proposal.entry))
        };
        let enrolled = admin.view.devices.iter().any(|device| {
            device.device_id == server.device_id && device.removed_revision.is_none()
        }) || waiting(
            &|entry| matches!(entry, Entry::Enroll(enroll) if enroll.device_id == server.device_id),
        );
        if !enrolled {
            let entry = Entry::Enroll(Enroll {
                device_id: server.device_id.clone(),
                device_key: server.device_key,
                tls_fingerprint: server.server.certificate_fingerprint,
                label: server.label.clone(),
                device_kind: DeviceKind::Server,
                role: DeviceRole::Admin(server.admin_key),
            });
            self.queue_proposal(admin, entry).await?;
        }
        let queued = waiting(&|entry| {
            matches!(entry, Entry::ServerConfig(config)
                if config.server.as_ref().is_some_and(|named| named.same_server(&server.server)))
        });
        let unnamed = unnamed_server(admin.view.server.as_ref(), &server.server);
        if let Some(server) = unnamed.filter(|_| !queued) {
            let entry = Entry::ServerConfig(ServerConfig {
                server: Some(server),
            });
            self.queue_proposal(admin, entry).await?;
        }
        Ok(())
    }

    /// Seals the handover a server asked for once it can sequence for the space: it is an admin
    /// and opens the current key epoch. A server dials nobody, so what it stored is what it can
    /// vouch for; a device that stored more keeps it, and late changes cover the rest.
    pub async fn take_wanted_anchor(
        &self,
        manager: &PairingManager,
        writer: &mut Option<ActiveWriter>,
    ) -> Result<(), String> {
        let admin = self.admin_context(manager).await?;
        if admin.anchors() {
            return self.host.anchor_taken();
        }
        if !admin.is_admin() {
            return Ok(());
        }
        let Some(active) = writer.as_ref() else {
            return Ok(());
        };
        let keys = active.space_keys().map(|keys| keys.as_ref() as _);
        if !authority::opens_current_epoch(&admin.view, &admin.device_id, keys) {
            return Ok(());
        }
        self.take_anchor(manager, writer, &VersionVector::new())
            .await
            .map(drop)
    }

    /// Sequences this anchoring desktop's own waiting proposals, also while the coordinator is
    /// away, as after a forced handover that proposes removing the lost anchor. Returns whether
    /// it sealed anything. Removal cutoffs cover at least `covered`.
    pub async fn sequence_own_outbox(
        &self,
        active: &mut ActiveWriter,
        covered: &VersionVector,
    ) -> Result<bool, String> {
        let path = self.space_files.outbox_path();
        let mut outbox = blocking(move || Outbox::load(&path)).await?;
        if !outbox
            .entries()
            .iter()
            .any(|entry| entry.pending() || entry.after().is_some())
        {
            return Ok(false);
        }
        let before = self.stored_head(active).await?;
        {
            let quarantined = self.quarantined().await?;
            let mut conn = acquire(&self.pool).await?;
            authority::sequence_outbox(
                &self.engine,
                &mut conn,
                &self.ctx,
                &mut active.local(),
                &mut outbox,
                covered,
                &quarantined,
                now_ms()?,
            )
            .await?;
        }
        let after = self.record_commit(active).await?;
        Ok(after > before)
    }

    /// On a coordinator that does not anchor, answers each forward request with the proposals
    /// it holds for the anchor; any other requester receives none.
    pub async fn answer_forwards(&self, requests: Vec<ForwardRequest>) {
        if requests.is_empty() {
            return;
        }
        let path = self.space_files.outbox_path();
        let mut outbox = blocking(move || Outbox::load(&path)).await;
        for request in requests {
            let outcome = match outbox.as_mut() {
                Ok(outbox) => match acquire(&self.pool).await {
                    Ok(mut conn) => {
                        authority::collect_forwards(
                            &self.engine,
                            &mut conn,
                            &self.ctx,
                            outbox,
                            &request.device_id,
                            &request.settled,
                        )
                        .await
                    }
                    Err(error) => Err(error),
                },
                Err(error) => Err(error.clone()),
            };
            let _ = request.reply.send(outcome);
        }
    }

    /// The stored head of the active writer.
    async fn stored_head(&self, active: &ActiveWriter) -> Result<u64, String> {
        let mut conn = acquire(&self.pool).await?;
        Ok(self
            .engine
            .stored_vector(&mut conn, &self.ctx)
            .await
            .map_err(|error| format!("read sync stored vector: {error}"))?
            .get(&active.id()))
    }

    /// Records the head the writer sealed through sequencing, so its record matches the log,
    /// and returns it.
    pub async fn record_commit(&self, active: &mut ActiveWriter) -> Result<u64, String> {
        let seq = self.stored_head(active).await?;
        active.committed(seq)?;
        Ok(seq)
    }
}

/// The configuration that names `server`, or `None` when `named` already does. A server that
/// answers at other addresses keeps the companion the log names for its certificate.
fn unnamed_server(named: Option<&Server>, server: &Server) -> Option<Server> {
    if named.is_some_and(|named| named.same_server(server)) {
        return None;
    }
    let companion = named
        .filter(|named| named.certificate_fingerprint == server.certificate_fingerprint)
        .filter(|_| server.mode == ServerMode::Anchor)
        .and_then(|named| named.companion.clone());
    Some(Server {
        companion,
        ..server.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::{AuthorityAction, ForceRequest, unnamed_server};
    use ganbaru_sync_contracts::{Companion, RecoverySeed, Server, ServerMode};

    #[test]
    fn entering_a_code_again_keeps_the_companion() {
        let entered = Server {
            mode: ServerMode::Anchor,
            endpoints: vec!["192.0.2.1:43823".to_string()],
            certificate_fingerprint: [1; 32],
            companion: None,
        };
        let named = Server {
            companion: Some(Companion {
                endpoints: vec!["share.example.org:43824".to_string()],
                certificate_fingerprint: [2; 32],
                port: 43824,
            }),
            ..entered.clone()
        };
        assert_eq!(unnamed_server(Some(&named), &entered), None);
        assert_eq!(unnamed_server(None, &entered), Some(entered.clone()));
        let moved = Server {
            endpoints: vec!["192.0.2.9:43823".to_string()],
            ..entered.clone()
        };
        assert_eq!(
            unnamed_server(Some(&named), &moved),
            Some(Server {
                companion: named.companion.clone(),
                ..moved
            })
        );
        let other = Server {
            certificate_fingerprint: [3; 32],
            ..entered
        };
        assert_eq!(unnamed_server(Some(&named), &other), Some(other.clone()));
    }

    #[test]
    fn authority_action_debug_never_shows_the_kit() {
        let text = RecoverySeed::from_bytes([0x51; 32])
            .kit_code()
            .as_str()
            .to_string();
        let force = ForceRequest {
            kit: Some(text.clone().into()),
            point: None,
            removals: vec!["device-b".to_string()],
        };
        let shown = [
            format!("{:?}", AuthorityAction::UseRecoveryKit(text.clone().into())),
            format!(
                "{:?}",
                AuthorityAction::RotateRecoveryKit(text.clone().into())
            ),
            format!("{force:?}"),
            format!("{:?}", AuthorityAction::ForceAnchor(force.clone())),
        ];
        for shown in shown {
            for group in text.split('-') {
                assert!(!shown.contains(group), "{shown} shows the group {group}");
            }
        }
    }
}
