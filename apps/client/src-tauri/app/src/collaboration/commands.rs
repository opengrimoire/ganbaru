//! Commands over the received invitations: list, accept, decline, and leave.
//!
//! These act on the person's own records and joins, not on a shared scope, so no space
//! capability guards them: accepting needs the invitation addressed to this person, and a
//! person may always leave a space they joined.
//!
//! Accepting and leaving run on a desktop: the acceptance names a desktop certificate and the
//! desktop pass delivers it, and only the device that accepted drives the join.
#![cfg_attr(mobile, allow(dead_code, unused_imports))]

#[cfg(desktop)]
use super::CollaborationPass;
use super::{CollaborationError, emit_changed};
use crate::contacts::collaboration as records_store;
use crate::contacts::store as contact_store;
use chrono::{DateTime, SecondsFormat, Utc};
use ganbaru_collaboration::{
    AcceptingDevice, CollaborationRecords, INVITATION_ID_BYTES, InvitationId, JoinEnd, JoinStatus,
    Receipt, ReceivedInvitation, ReceivedState, read_acceptance,
};
use ganbaru_contacts::{PersonPublicKey, TrustKind};
use ganbaru_sync_contracts::{
    Capabilities, DeviceCertificate, DeviceKeyPair, DeviceKind, EncryptionPublicKey, ScopeKind,
    SignedDeviceCertificate, SpaceId, sign_device_certificate, tls_fingerprint,
};
use ganbaru_sync_replica::service::resends;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager, Runtime, State};

/// A request naming one received invitation by its lowercase hex id.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvitationRequest {
    id: String,
}

/// A request to leave the space joined through one received invitation, naming the next admin
/// of each private channel in it the person is the last admin of.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LeaveRequest {
    id: String,
    #[serde(default)]
    successors: Vec<super::channel_admins::ChannelSuccessor>,
}

/// The join an accepted invitation started, as the interface shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InvitationJoinView {
    status: &'static str,
    end: Option<&'static str>,
    on_this_device: bool,
}

/// One received invitation as the interface shows it.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InvitationView {
    id: String,
    title: String,
    inviter_key: String,
    inviter_name: Option<String>,
    /// Whether the inviter is an active contact of this person.
    inviter_known: bool,
    /// The invitation trust granted to the inviter, as a trust kind name; `None` when the
    /// inviter is no active contact or the stored grant does not decode.
    inviter_trust: Option<&'static str>,
    /// When that trust lapses, or `None` for a grant without an end.
    inviter_trust_expires_at: Option<String>,
    /// Whether that trust still permits invitations now.
    inviter_trust_active: bool,
    /// The inviter's verification code, which both people compare out of band.
    inviter_verification_code: String,
    /// Whether accepting makes the space's content from before the acceptance readable.
    includes_history: bool,
    scope_kind: Option<&'static str>,
    capabilities: Vec<&'static str>,
    access_ends_at: Option<String>,
    /// When the inviter signed it, by the inviter's clock; `None` when it cannot be shown.
    created_at: Option<String>,
    expires_at: String,
    state: &'static str,
    held: bool,
    join: Option<InvitationJoinView>,
}

/// The inviter's standing with this person, as an invitation shows it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct InviterTrust {
    pub(super) known: bool,
    pub(super) kind: Option<&'static str>,
    pub(super) expires_at: Option<String>,
    pub(super) active: bool,
}

/// Reads the invitation trust of `contact`, an active contact or none, at `now_ms`. A grant
/// whose kind or end does not decode shows no kind and is inactive, as the mailbox pass then
/// holds the sender's invitations.
pub(super) fn inviter_trust(
    contact: Option<&contact_store::ContactRow>,
    now_ms: i64,
) -> InviterTrust {
    let Some(contact) = contact else {
        return InviterTrust {
            known: false,
            kind: None,
            expires_at: None,
            active: false,
        };
    };
    let kind = TrustKind::parse(&contact.invite_trust);
    let expires = contact
        .invite_trust_expires_at
        .as_deref()
        .map(|text| DateTime::parse_from_rfc3339(text).map(|time| time.to_utc()))
        .transpose();
    let (Some(kind), Ok(expires)) = (kind, expires) else {
        return InviterTrust {
            known: true,
            kind: None,
            expires_at: None,
            active: false,
        };
    };
    let active = DateTime::<Utc>::from_timestamp_millis(now_ms)
        .is_some_and(|now| kind.is_active(expires, now));
    InviterTrust {
        known: true,
        kind: Some(kind.as_str()),
        expires_at: expires.and_then(|time| time_text(time.timestamp_millis())),
        active,
    }
}

/// The mailbox this device polls, as the interface shows it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMailboxView {
    pub(super) relay_address: String,
}

/// Parses a lowercase hex invitation id. Anything else is refused before any record is read.
pub(super) fn parse_invitation_id(text: &str) -> Result<InvitationId, CollaborationError> {
    let invalid = || CollaborationError::InvalidRequest("the invitation id is malformed".into());
    if text.len() != INVITATION_ID_BYTES * 2
        || !text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid());
    }
    let mut bytes = [0u8; INVITATION_ID_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
    }
    Ok(InvitationId::from_bytes(bytes))
}

/// The lowercase hex form of an invitation id.
pub(super) fn invitation_id_text(id: &InvitationId) -> String {
    id.as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn scope_kind_name(kind: ScopeKind) -> &'static str {
    match kind {
        ScopeKind::Project => "project",
        ScopeKind::NotesFolder => "notes_folder",
        ScopeKind::NotesPage => "notes_page",
        ScopeKind::ChatChannel => "chat_channel",
        ScopeKind::ChatConversation => "chat_conversation",
    }
}

/// The known capabilities a mask grants, by name. Unknown bits grant nothing and are left out.
pub(super) fn capability_names(capabilities: Capabilities) -> Vec<&'static str> {
    [
        (Capabilities::COMMENT, "comment"),
        (Capabilities::EDIT_TASKS, "edit_tasks"),
        (Capabilities::EDIT_NOTES, "edit_notes"),
        (Capabilities::MANAGE_CHANNELS, "manage_channels"),
        (Capabilities::INVITE, "invite"),
        (Capabilities::MANAGE_MEMBERS, "manage_members"),
        (Capabilities::MANAGE_SPACE, "manage_space"),
    ]
    .into_iter()
    .filter(|(capability, _)| capabilities.grants(*capability))
    .map(|(_, name)| name)
    .collect()
}

/// Last instant the interface's timestamp reader accepts: a four-digit year.
const LAST_SHOWN_MS: i64 = 253_402_300_799_999;

/// The RFC 3339 UTC form of `ms`, or `None` outside years 1970 to 9999, which the interface
/// cannot read. Invitation times come from the inviter, so an unreadable one hides that entry
/// rather than the whole list.
pub(super) fn time_text(ms: i64) -> Option<String> {
    if !(0..=LAST_SHOWN_MS).contains(&ms) {
        return None;
    }
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|time| time.to_rfc3339_opts(SecondsFormat::Millis, true))
}

pub(super) fn join_view(status: &JoinStatus, on_this_device: bool) -> InvitationJoinView {
    let (status, end) = match status {
        JoinStatus::Waiting => ("waiting", None),
        JoinStatus::Joined { .. } => ("joined", None),
        JoinStatus::Ended(end) => (
            "ended",
            Some(match end {
                JoinEnd::Lapsed => "lapsed",
                JoinEnd::Refused => "refused",
                JoinEnd::Removed => "removed",
                JoinEnd::Left => "left",
            }),
        ),
    };
    InvitationJoinView {
        status,
        end,
        on_this_device,
    }
}

/// The contact row of `person` while that person is an active contact.
pub(super) async fn active_contact(
    pool: &SqlitePool,
    person: &ganbaru_contacts::PersonPublicKey,
) -> Result<Option<contact_store::ContactRow>, String> {
    Ok(contact_store::contact_by_key(pool, &person.to_text())
        .await?
        .filter(|contact| {
            contact_store::ContactState::parse(&contact.state)
                == Some(contact_store::ContactState::Active)
        }))
}

/// Every received invitation the person may see, newest expiry first. Invitations dropped
/// because their sender is blocked are never listed.
pub(super) async fn invitation_views(
    pool: &SqlitePool,
    records: &CollaborationRecords,
    device_id: &str,
    now_ms: i64,
) -> Result<Vec<InvitationView>, String> {
    let mut entries: Vec<&ReceivedInvitation> = records
        .inbox
        .entries()
        .filter(|entry| entry.receipt != Receipt::Dropped)
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.invitation.invitation.expires_at_ms));
    let mut views = Vec::with_capacity(entries.len());
    for entry in entries {
        let offered = &entry.invitation.invitation;
        let inviter = offered.inviter();
        let contact = active_contact(pool, &inviter).await?;
        let trust = inviter_trust(contact.as_ref(), now_ms);
        let inviter_name = contact.map(|contact| contact.display_name);
        let expires_at = time_text(offered.expires_at_ms);
        let access_ends_at = offered.access_end_ms.map(time_text);
        let (Some(expires_at), None | Some(Some(_))) = (expires_at, &access_ends_at) else {
            eprintln!(
                "collaboration: an invitation time cannot be shown; the invitation is not listed"
            );
            continue;
        };
        views.push(InvitationView {
            id: invitation_id_text(&offered.id),
            title: offered.title.clone(),
            inviter_key: inviter.to_text(),
            inviter_name,
            inviter_known: trust.known,
            inviter_trust: trust.kind,
            inviter_trust_expires_at: trust.expires_at,
            inviter_trust_active: trust.active,
            inviter_verification_code: inviter.verification_code(),
            includes_history: offered.includes_history(),
            scope_kind: offered.scope_kind().map(scope_kind_name),
            capabilities: capability_names(offered.capabilities),
            access_ends_at: access_ends_at.flatten(),
            created_at: time_text(offered.created_at_ms),
            expires_at,
            state: match entry.state {
                ReceivedState::Pending => "pending",
                ReceivedState::Accepted => "accepted",
                ReceivedState::Declined => "declined",
            },
            held: entry.receipt == Receipt::Held,
            join: records
                .joins
                .get(&offered.id)
                .map(|join| join_view(&join.status, join.device == device_id)),
        });
    }
    Ok(views)
}

/// The device id the sync join pass drives joins as, which every join this device
/// accepted names.
fn own_device_id<R: Runtime>(app: &AppHandle<R>) -> Result<String, String> {
    app.state::<crate::sync::lan::pairing::PairingManager>()
        .device_id()
}

async fn current_views<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
) -> Result<Vec<InvitationView>, CollaborationError> {
    let device_id = own_device_id(app)?;
    let records = records_store::load(pool).await?;
    let now_ms = crate::vault::now_utc().timestamp_millis();
    // A finished invitation the person cleared stays on record and leaves only the view.
    let hidden = super::hidden::load(app, now_ms)?;
    let mut views = invitation_views(pool, &records, &device_id, now_ms).await?;
    views.retain(|view| !hidden.hides(&view.id));
    Ok(views)
}

/// The mailbox this device polls, or `None` when it created none.
#[tauri::command]
pub async fn collaboration_mailbox<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<PersonMailboxView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    Ok(super::mailbox::load(&pool)
        .await?
        .map(|mailbox| PersonMailboxView {
            relay_address: mailbox.relay.as_str().to_string(),
        }))
}

/// Received invitations with the join each accepted one started.
#[tauri::command]
pub async fn collaboration_invitations<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<InvitationView>, CollaborationError> {
    let pool = crate::contacts::contacts_pool(&app).await?;
    current_views(&app, &pool).await
}

/// The certificate `person` signs for this desktop: its pairing device id, its sync device and
/// encryption keys, and the fingerprint of its TLS certificate `tls_der`, which the anchor and
/// the join pass pin.
pub(super) fn desktop_certificate(
    person: &ganbaru_contacts::PersonKeyPair,
    device_id: String,
    device: &DeviceKeyPair,
    tls_der: &[u8],
    encryption_key: EncryptionPublicKey,
    now_ms: i64,
) -> Result<SignedDeviceCertificate, CollaborationError> {
    sign_device_certificate(
        &DeviceCertificate {
            person_key: person.public_key(),
            device_id,
            device_key: device.public_key(),
            tls_fingerprint: tls_fingerprint(tls_der),
            encryption_key,
            device_kind: DeviceKind::Desktop,
            issued_at_ms: now_ms,
        },
        person,
    )
    .map_err(|error| CollaborationError::Failed(format!("sign the device certificate: {error}")))
}

/// Refuses an invitation to `space` when this device holds it and its log names `person` as the
/// owner: a join has nothing to give there. Any other held space may still be joined, for
/// example to add a direct grant to the access a project gives.
pub(super) async fn refuse_owned_space(
    pool: &SqlitePool,
    space: SpaceId,
    person: &PersonPublicKey,
) -> Result<(), CollaborationError> {
    let owned = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (
             SELECT 1 FROM sync_spaces AS space
             WHERE space.space_id = ?1
               AND (space.kind = 'personal'
                    OR EXISTS (SELECT 1 FROM sync_people AS person
                               WHERE person.space_id = space.space_id
                                 AND person.person_key = ?2 AND person.is_owner = 1)))",
    )
    .bind(space.as_bytes().as_slice())
    .bind(person.as_bytes().as_slice())
    .fetch_one(pool)
    .await
    .map_err(|error| CollaborationError::Failed(format!("read the space owner: {error}")))?;
    if owned {
        return Err(CollaborationError::AlreadyOwned(
            "this person owns the space".to_string(),
        ));
    }
    Ok(())
}

/// Accepts a pending invitation as this device: signs the acceptance with a certificate for
/// this device, records the join, and keeps the acceptance so the mailbox pass sends it to
/// the inviter and resends it until a grant answers or the join ends.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_accept<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
    request: InvitationRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    let id = parse_invitation_id(&request.id)?;
    // A join nothing drives would stay joining until it lapses.
    super::ensure_syncing(&app).await?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let identity = crate::contacts::identity::load_identity(&app, &pool)
        .await?
        .ok_or_else(|| CollaborationError::KeyUnavailable("no person identity".to_string()))?;
    let person = identity
        .signing_key()
        .map_err(|error| CollaborationError::KeyUnavailable(error.into_message()))?;
    let vault_id = crate::vault::active_vault_id(&app)?;
    let (device, encryption_key) = crate::sync::accepting_device_keys(&app, &vault_id).await?;
    // The pairing identity names the device id and TLS certificate the join pass and the anchor
    // see, so the certificate states both from one read.
    let (device_id, tls) = app
        .state::<crate::sync::lan::pairing::PairingManager>()
        .identity()?;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let certificate = desktop_certificate(
        person,
        device_id,
        &device,
        tls.certificate.as_ref(),
        encryption_key,
        now_ms,
    )?;

    let mut records = records_store::load(&pool).await?;
    let (inviter, space) = records
        .inbox
        .get(&id)
        .map(|entry| {
            let invitation = &entry.invitation.invitation;
            (invitation.inviter(), invitation.space())
        })
        .ok_or_else(|| CollaborationError::Refused("unknown invitation".to_string()))?;
    refuse_owned_space(&pool, space, &person.public_key()).await?;
    let message = records
        .accept_received(
            &id,
            person,
            AcceptingDevice {
                device: &device,
                certificate,
                tls_certificate: tls.certificate.to_vec(),
                tls_private_key_pkcs8: tls.private_key.secret_der(),
            },
            now_ms,
        )
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    let acceptance = read_acceptance(&message, now_ms)
        .map_err(|error| CollaborationError::Failed(format!("read the acceptance: {error}")))?;
    // The join row comes first: a crash before the acceptance is kept leaves an accepted
    // invitation without a resend, which the inviter's expiry ends, never a resend without a
    // join to drive.
    records_store::save(&pool, &records).await?;
    resends::queue_acceptance(&pool, &inviter, &acceptance, now_ms).await?;
    pass.wake();
    emit_changed(&app);
    current_views(&app, &pool).await
}

/// Declines a pending invitation. Nothing is sent; the inviter sees it lapse.
#[tauri::command]
pub async fn collaboration_decline<R: Runtime>(
    app: AppHandle<R>,
    request: InvitationRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    let id = parse_invitation_id(&request.id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let mut records = records_store::load(&pool).await?;
    records
        .inbox
        .decline(&id)
        .map_err(|error| CollaborationError::Refused(error.to_string()))?;
    records_store::save(&pool, &records).await?;
    emit_changed(&app);
    current_views(&app, &pool).await
}

/// Leaves the space this device joined through invitation `id`. Each private channel in it the
/// person is the last admin of first gets the admin `successors` names for it, and the leave is
/// refused with [`CollaborationError::LastChannelAdmin`] when one has none. The sync service
/// removes the person's own grant and purges the space on its next pass.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_leave<R: Runtime>(
    app: AppHandle<R>,
    request: LeaveRequest,
) -> Result<Vec<InvitationView>, CollaborationError> {
    let id = parse_invitation_id(&request.id)?;
    let pool = crate::contacts::contacts_pool(&app).await?;
    let device_id = own_device_id(&app)?;
    let records = records_store::load(&pool).await?;
    let join = records
        .joins
        .get(&id)
        .ok_or_else(|| CollaborationError::Refused("no join for this invitation".to_string()))?;
    if join.device != device_id {
        return Err(CollaborationError::Refused(
            "another device of this person drives the join".to_string(),
        ));
    }
    if matches!(join.status, JoinStatus::Ended(_)) {
        return Err(CollaborationError::Refused(
            "the join already ended".to_string(),
        ));
    }
    let (own, _) = super::scoped::own_person(&app, &pool).await?;
    super::channel_admins::hand_over_channels(&app, &pool, &join.space, &own, &request.successors)
        .await?;
    app.state::<crate::sync::SyncRuntime>().leave_space(id)?;
    emit_changed(&app);
    current_views(&app, &pool).await
}
