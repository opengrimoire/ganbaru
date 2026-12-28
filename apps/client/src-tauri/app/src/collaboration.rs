//! Collaboration with other people: the person relay mailbox, the pass that polls it and
//! resends acceptances, and the commands the sharing interface calls.
//!
//! Durable collaboration state lives in the vault: the replicated collaboration records and the
//! device-local mailbox row, regrant budget, and kept acceptances. The authority over shared
//! spaces stays in the sync service, which these commands only ask.
//!
//! Android registers the reads and the record-only answers: received invitations, decline,
//! the mailbox row, a scope's access list, share summaries, and the shared roots list.
//! Everything that signs an acceptance or a space proposal, issues or delivers an invitation,
//! or needs the mailbox pass runs on the desktop that polls the mailbox; [`mobile`] answers
//! those commands with [`CollaborationError::DesktopOnly`].

pub(crate) mod agent_grants;
pub(crate) mod channel_admins;
#[cfg(desktop)]
pub(crate) mod codes;
pub(crate) mod commands;
pub(crate) mod hidden;
pub(crate) mod mailbox;
pub(crate) mod member_cards;
#[cfg(mobile)]
pub(crate) mod mobile;
pub(crate) mod notices;
#[cfg(desktop)]
mod pace;
#[cfg(desktop)]
mod pass;
pub(crate) mod private_chat;
#[cfg(desktop)]
mod scope_context;
pub(crate) mod scoped;
pub(crate) mod shared;
#[cfg(desktop)]
pub(crate) mod transfer;
#[cfg(desktop)]
pub(crate) mod waiting;

#[cfg(all(test, desktop))]
pub(crate) use pace::RESTING_INTERVAL;
#[cfg(desktop)]
pub(crate) use pass::deposit;
#[cfg(test)]
pub(crate) use pass::known_senders;
use serde::Serialize;
#[cfg(desktop)]
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Runtime};
#[cfg(desktop)]
use tauri::{Manager, State};
#[cfg(desktop)]
use tokio::sync::Notify;
#[cfg(desktop)]
use tokio::time::Instant;

/// Emitted with no payload whenever collaboration records, received invitations, or contacts
/// changed through the mailbox pass or a collaboration command.
pub(crate) const COLLABORATION_CHANGED_EVENT: &str = "collaboration://changed";

/// Stable collaboration failure codes the frontend branches on.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "code", content = "message", rename_all = "snake_case")]
pub enum CollaborationError {
    /// The pasted relay setup code or invitation code does not decode.
    InvalidCode(String),
    /// The pasted invitation code is past its expiry.
    CodeExpired(String),
    /// This device already redeemed the pasted invitation code, and it still waits for approval.
    CodeAlreadyUsed(String),
    /// The pasted invitation code is the person's own.
    OwnCode(String),
    /// The invitation names a space this person already owns.
    AlreadyOwned(String),
    /// The request is malformed, for example an invitation id that is not 32 lowercase hex
    /// digits.
    InvalidRequest(String),
    /// This device holds no copy of the person key.
    KeyUnavailable(String),
    /// This device already polls a mailbox.
    MailboxExists(String),
    /// The relay could not be reached or refused the request.
    RelayUnavailable(String),
    /// The records refuse the request, for example an unknown, answered, or expired
    /// invitation, or a join another device drives.
    Refused(String),
    /// The build opens no sharing for the scope's kind.
    NotShareable(String),
    /// The scope belongs to no active shared space.
    NotShared(String),
    /// The caller's standing in the space does not allow the request.
    NotPermitted(String),
    /// Invitations are issued only on the device that polls the person mailbox, and this device
    /// polls none.
    NoMailbox(String),
    /// The active vault syncs through no relay a person mailbox can live on: it names no server,
    /// or a full copy that does not deliver to other people.
    NoVaultRelay(String),
    /// The main device, which is another device of the person, has not confirmed the share yet.
    MainDeviceWaiting(String),
    /// Other shared spaces hang from the space, so its owner cannot change.
    HasChildSpaces(String),
    /// The scope is not, and cannot become, a child space: it is a top-level shared space or
    /// lives in no shared space.
    NotChildSpace(String),
    /// The child space keeps the membership it was founded with: the authorization log binds
    /// a space once and records its parent once, so `inherit` and `restricted` cannot change.
    MembershipFixed(String),
    /// The build founds no space inside a shared space, so a scope inside one cannot be shared
    /// on its own until the parent's other members can be enrolled into it.
    ChildSpacesClosed(String),
    /// The scope inside a shared space holds rows other people created, so it cannot become a
    /// space of its own.
    HoldsOthersRows(String),
    /// The caller is the last admin of a private channel, who names another before leaving the
    /// channel or its project.
    LastChannelAdmin(String),
    /// The command runs only on a desktop: this device cannot sign, queue, or deliver it.
    #[cfg_attr(desktop, allow(dead_code))]
    DesktopOnly(String),
    /// Any other failure, with its context.
    Failed(String),
}

impl From<String> for CollaborationError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<crate::chat::private_standing::StandingError> for CollaborationError {
    fn from(error: crate::chat::private_standing::StandingError) -> Self {
        use crate::chat::private_standing::StandingError;
        match error {
            StandingError::InvalidRequest(message) => Self::InvalidRequest(message),
            StandingError::Refused(message) => Self::Refused(message),
            StandingError::Failed(message) => Self::Failed(message),
        }
    }
}

/// Turns sync on before a share or a join, which only the sync service carries out.
#[cfg(desktop)]
async fn ensure_syncing<R: Runtime>(app: &AppHandle<R>) -> Result<(), CollaborationError> {
    use tauri::Manager;
    let runtime = app.state::<crate::sync::SyncRuntime>();
    crate::sync::ensure_syncing(app, &runtime)
        .await
        .map_err(|error| CollaborationError::Failed(format!("turn sync on: {error:?}")))
}

/// Wakes the mailbox pass ahead of its interval, and keeps mailbox creation to one at a time.
#[cfg(desktop)]
#[derive(Default)]
pub(crate) struct CollaborationPass {
    wake: Arc<Notify>,
    /// Held while a mailbox is created, so a second submit cannot spend another setup token
    /// on a mailbox no row would name.
    creating_mailbox: tokio::sync::Mutex<()>,
    /// Code refusals to send and the ones answered already, kept across passes.
    code_refusals: codes::refusal::CodeRefusals,
}

#[cfg(desktop)]
impl CollaborationPass {
    /// Runs a pass now.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }
}

/// Starts the mailbox pass loop for the lifetime of the app.
#[cfg(desktop)]
pub(crate) fn setup<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let wake = app.state::<CollaborationPass>().wake.clone();
    let mut joins = app
        .state::<crate::sync::SyncRuntime>()
        .collaboration_changes();
    tauri::async_runtime::spawn(async move {
        let mut memory = pass::InboxMemory::default();
        let mut pace = pace::PassPace::default();
        let mut settled = private_chat::SetupRetries::default();
        loop {
            match run_pass(&app, &mut memory).await {
                Ok(true) => {
                    pace.note_activity(Instant::now());
                    emit_changed(&app);
                }
                Ok(false) => {}
                Err(error) => eprintln!("collaboration: mailbox pass: {error}"),
            }
            match private_chat::settle_founded(&app, &mut settled).await {
                Ok(true) => emit_changed(&app),
                Ok(false) => {}
                Err(error) => eprintln!("collaboration: settle private conversations: {error:?}"),
            }
            match private_chat::act_on_starts(&app).await {
                Ok(true) => emit_changed(&app),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("collaboration: act on private conversation starts: {error:?}")
                }
            }
            publish_member_rows(&app).await;
            let now = Instant::now();
            if pace.is_eager(now)
                && let Err(error) = try_waiting_joins(&app).await
            {
                eprintln!("collaboration: read the kept acceptances: {error}");
            }
            let next_poll = pace.next_poll(now);
            loop {
                tokio::select! {
                    () = wake.notified() => {
                        pace.note_activity(Instant::now());
                        break;
                    }
                    () = tokio::time::sleep_until(next_poll) => break,
                    changed = joins.changed() => {
                        if changed.is_err() {
                            // The sync runtime lives as long as the app, so this ends only at
                            // shutdown.
                            return;
                        }
                        // The join pass changed a join: the list refreshes without a mailbox
                        // pass.
                        emit_changed(&app);
                        publish_member_rows(&app).await;
                    }
                }
            }
        }
    });
}

/// Runs a sync pass while this device keeps an acceptance, so a join whose enrollment was
/// sequenced since the last pass reaches the anchor directly before the acceptance is resent,
/// which would ask for a copy through the relay.
#[cfg(desktop)]
async fn try_waiting_joins<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let Ok(pool) = crate::contacts::contacts_pool(app).await else {
        return Ok(());
    };
    let kept = ganbaru_sync_replica::service::resends::kept_invitations(&pool).await?;
    if !kept.is_empty() {
        app.state::<crate::sync::SyncRuntime>().sync_now();
    }
    Ok(())
}

/// One mailbox pass against the active vault. Without a vault, an identity, or the person key
/// on this device there is nothing to poll or send, and the pass ends quietly.
#[cfg(desktop)]
async fn run_pass<R: Runtime>(
    app: &AppHandle<R>,
    memory: &mut pass::InboxMemory,
) -> Result<bool, String> {
    let Ok(pool) = crate::contacts::contacts_pool(app).await else {
        return Ok(false);
    };
    let now = chrono::Utc::now();
    if mailbox::load(&pool).await?.is_none()
        && ganbaru_sync_replica::service::resends::due_acceptances(&pool, now.timestamp_millis())
            .await?
            .is_empty()
        && crate::contacts::mailbox::due_answers(&pool, now)
            .await?
            .is_empty()
    {
        // Nothing to poll or send: skip before the person key is read from the keyring.
        return Ok(false);
    }
    let Some(identity) = crate::people::identity::load_identity(app, &pool).await? else {
        return Ok(false);
    };
    let Some(key) = identity.key.as_ref() else {
        return Ok(false);
    };
    let device_id = crate::vault::ensure_device_id(app)?;
    let runtime = app.state::<crate::sync::SyncRuntime>();
    let pass_state = app.state::<CollaborationPass>();
    let code_refusals = &pass_state.code_refusals;
    let expected = match waiting::load(app) {
        Ok(ledger) => codes::refusal::expected_refusals(&ledger),
        Err(error) => {
            // Without the ledger no refusal can be matched, so this pass keeps none.
            eprintln!("collaboration: read the waiting codes: {error:?}");
            Vec::new()
        }
    };
    code_refusals.expect(expected);
    let context = pass::PassContext {
        pool: &pool,
        identity: &identity,
        key,
        runtime: runtime.inner(),
        device_id: &device_id,
        code_refusals,
        scopes: &ganbaru_collaboration::ShareableScopes::released(),
        now,
    };
    let outcome = pass::run(&context, memory).await;
    // Refusals admitted before a failure are applied too: marking a code revoked is idempotent,
    // and a redelivered refusal finds the code already marked.
    let revoked =
        codes::refusal::apply_code_refusals(app, &code_refusals.take(), now.timestamp_millis())
            .unwrap_or_else(|error| {
                eprintln!("collaboration: marking revoked codes failed: {error}");
                false
            });
    // Answers go to other people's relays, so a fault of this person's own does not hold them.
    if let Err(error) = send_contact_answers(app, &pool, &identity, key).await {
        eprintln!("collaboration: send contact answers: {error}");
    }
    match outcome {
        Ok(changed) => Ok(changed || revoked),
        Err(error) => {
            if revoked {
                emit_changed(app);
            }
            Err(error)
        }
    }
}

/// Sends the answers to contact requests that arrived through the mailbox. The card is signed
/// only when an answer carries it, and the answers that need no card go out when it cannot be.
#[cfg(desktop)]
async fn send_contact_answers<R: Runtime>(
    app: &AppHandle<R>,
    pool: &sqlx::SqlitePool,
    identity: &crate::people::identity::LocalIdentity,
    key: &ganbaru_contacts::PersonKeyPair,
) -> Result<(), String> {
    use crate::contacts::{card, mailbox};
    let now = chrono::Utc::now();
    let due = mailbox::due_answers(pool, now).await?;
    let own_card = if due.iter().any(mailbox::OwedAnswer::accepts) {
        card::sign_local_card(app, identity)
            .await
            .map_err(|error| format!("sign this person's card: {}", error.into_message()))
    } else {
        Err("no due answer carries this person's card".to_string())
    };
    mailbox::send_answers(
        pool,
        key,
        own_card.as_ref().map_err(String::as_str),
        due,
        now,
        async |address, message| deposit(key, &address, &message).await,
    )
    .await
}

/// Tells every window that collaboration state changed. Android windows hear it as a sync
/// notice, since their bundle keeps the event module out.
pub(crate) fn emit_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = app.emit(COLLABORATION_CHANGED_EVENT, ()) {
        eprintln!("collaboration: emit the change event: {error}");
    }
    #[cfg(mobile)]
    crate::sync::emit_collaboration(app);
}

/// Forwards the changes the sync service notes to collaboration state, such as a join pass or a
/// space pass, to the windows for as long as the app runs. The desktop mailbox loop forwards
/// them itself.
#[cfg(any(mobile, test))]
pub(crate) fn forward_sync_changes<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Manager;
    let app = app.clone();
    let mut changes = app
        .state::<crate::sync::SyncRuntime>()
        .collaboration_changes();
    tauri::async_runtime::spawn(async move {
        // The sync runtime lives as long as the app, so this ends only at shutdown.
        while changes.changed().await.is_ok() {
            emit_changed(&app);
        }
    });
}

/// Publishes this person's member directory rows from the current profile, then the scope
/// context of the spaces they manage and the shells of the spaces they joined. It runs with
/// every mailbox pass and join change, so a profile or ancestor rename reaches the shared
/// spaces within one pass interval, and a new join gets its row and shell once the join pass
/// reports it.
#[cfg(desktop)]
async fn publish_member_rows<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = scoped::reconcile_member_rows(app).await {
        eprintln!("collaboration: publish member rows: {error}");
    }
    reconcile_scope_context(app).await;
}

/// Refreshes the scope context this person manages and the shells of their joined spaces.
#[cfg(desktop)]
async fn reconcile_scope_context<R: Runtime>(app: &AppHandle<R>) {
    let Ok(pool) = crate::contacts::contacts_pool(app).await else {
        return;
    };
    match crate::people::identity::load_identity_row(&pool).await {
        Ok(Some(identity)) => {
            if let Ok(own) = ganbaru_contacts::PersonPublicKey::from_text(&identity.public_key)
                && let Err(error) = scope_context::refresh_scope_context(
                    &pool,
                    &own,
                    chrono::Utc::now().timestamp_millis(),
                )
                .await
            {
                eprintln!("collaboration: publish scope context: {error}");
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("collaboration: read the person identity: {error}"),
    }
    fill_member_shells(app, &pool).await;
}

/// Fills or refreshes the shells of the person's joined spaces, and tells windows when one
/// changed.
#[cfg(desktop)]
async fn fill_member_shells<R: Runtime>(app: &AppHandle<R>, pool: &sqlx::SqlitePool) {
    match scope_context::fill_member_shells(pool).await {
        Ok(true) => emit_changed(app),
        Ok(false) => {}
        Err(error) => eprintln!("collaboration: fill shared root shells: {error}"),
    }
}

/// The personal table that carries invitations, codes, joins, and private conversation starts.
#[cfg(desktop)]
const COLLABORATION_RECORDS_TABLE: &str = "collaboration_records";

/// Wakes the collaboration pass after a sync pass applied collaboration records, and refreshes
/// the shells of joined spaces after it applied scope context rows.
#[cfg(desktop)]
pub(crate) fn on_sync_changes<R: Runtime>(app: &AppHandle<R>, tables: &[String]) {
    // A start another device of the person recorded may name this desktop, which acts on it in
    // its next collaboration pass.
    if tables
        .iter()
        .any(|table| table == COLLABORATION_RECORDS_TABLE)
    {
        app.state::<CollaborationPass>().wake();
    }
    if !scope_context::applied_scope_context(tables) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(pool) = crate::contacts::contacts_pool(&app).await {
            fill_member_shells(&app, &pool).await;
        }
    });
}

/// What answers to the relay for a new person mailbox.
#[cfg(desktop)]
enum MailboxAuthority {
    /// A one-time relay setup token of its own.
    SetupToken(ganbaru_sync_network::protocol::relay::RelaySetupToken),
    /// The active vault's space on the relay and this desktop's admin key of it.
    Vault(crate::sync::VaultRelay),
}

/// The first relay address of `endpoints` a contact card can carry.
#[cfg(desktop)]
fn card_relay_address(endpoints: &[String]) -> Option<ganbaru_contacts::RelayAddress> {
    endpoints
        .iter()
        .find_map(|endpoint| ganbaru_contacts::RelayAddress::parse(endpoint).ok())
}

/// Creates the person mailbox on the relay a setup code names and stores it as the one this
/// device polls and publishes in its card. The setup code must be its own: the code a sync
/// server was added with is spent by claiming the vault's space.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_mailbox<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
    code: String,
) -> Result<(), CollaborationError> {
    use ganbaru_sync_network::protocol::relay::RelaySetupCode;

    let code = RelaySetupCode::from_text(code.trim())
        .map_err(|error| CollaborationError::InvalidCode(error.to_string()))?;
    let relay = card_relay_address(&code.endpoints).ok_or_else(|| {
        CollaborationError::InvalidCode(
            "the code names no relay address a card can carry".to_string(),
        )
    })?;
    create_person_mailbox(
        &app,
        &pass,
        relay,
        code.certificate_fingerprint,
        MailboxAuthority::SetupToken(code.token),
    )
    .await
}

/// Creates the person mailbox on the relay the active vault syncs through, on the authority of
/// this desktop's admin key of the vault, so no second setup code is needed. A mailbox already
/// on that relay is kept and takes the address the relay is reached at now. Refused with
/// `no_vault_relay` when the vault names no relay a card can carry, with `not_permitted` on a
/// desktop that is not a live admin of the vault, and with `mailbox_exists` when the mailbox is
/// on another relay.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_create_mailbox_on_vault_relay<R: Runtime>(
    app: AppHandle<R>,
    pass: State<'_, CollaborationPass>,
) -> Result<(), CollaborationError> {
    let vault = crate::sync::vault_relay(&app)
        .await
        .map_err(vault_relay_refusal)?;
    let relay = card_relay_address(&vault.target.endpoints).ok_or_else(|| {
        CollaborationError::NoVaultRelay(
            "the vault's relay has no address a card can carry".to_string(),
        )
    })?;
    let pin = vault.target.certificate_fingerprint;
    let pool = crate::contacts::contacts_pool(&app).await?;
    if mailbox::follow_relay(&pool, &relay, &pin).await? {
        pass.wake();
        emit_changed(&app);
        return Ok(());
    }
    create_person_mailbox(&app, &pass, relay, pin, MailboxAuthority::Vault(vault)).await
}

/// The relay address of the active vault's relay when this desktop can create the person
/// mailbox there without a setup code, `None` otherwise. Reads only local state.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_vault_relay<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<commands::PersonMailboxView>, CollaborationError> {
    use crate::sync::SyncServerError;
    match crate::sync::vault_relay(&app).await {
        Ok(vault) => Ok(card_relay_address(&vault.target.endpoints).map(|relay| {
            commands::PersonMailboxView {
                relay_address: relay.as_str().to_string(),
            }
        })),
        Err(
            SyncServerError::NotSyncing | SyncServerError::NotAdmin | SyncServerError::NoServer,
        ) => Ok(None),
        Err(error) => Err(CollaborationError::Failed(format!(
            "read the vault's relay: {error:?}"
        ))),
    }
}

/// The collaboration refusal of a vault relay this desktop cannot create a mailbox on.
#[cfg(desktop)]
fn vault_relay_refusal(error: crate::sync::SyncServerError) -> CollaborationError {
    use crate::sync::SyncServerError;
    match error {
        SyncServerError::NotSyncing | SyncServerError::NoServer => {
            CollaborationError::NoVaultRelay("the vault syncs through no relay".to_string())
        }
        SyncServerError::NotAdmin => CollaborationError::NotPermitted(
            "this device holds no admin key of the vault".to_string(),
        ),
        other => CollaborationError::Failed(format!("read the vault's relay: {other:?}")),
    }
}

/// Creates the person mailbox on `relay`, pinned to `pin`, on the authority given, and stores it
/// as the one this device polls and publishes in its card.
#[cfg(desktop)]
async fn create_person_mailbox<R: Runtime>(
    app: &AppHandle<R>,
    pass: &CollaborationPass,
    relay: ganbaru_contacts::RelayAddress,
    pin: [u8; 32],
    authority: MailboxAuthority,
) -> Result<(), CollaborationError> {
    use ganbaru_sync_contracts::mailbox::MailboxId;
    use ganbaru_sync_replica::relay::Claimant;
    use ganbaru_sync_replica::relay::mailbox::{
        create_mailbox, create_mailbox_authorized, person_owner_key,
    };
    use ganbaru_sync_replica::service::RELAY_LOOPBACK;

    let Ok(_creating) = pass.creating_mailbox.try_lock() else {
        return Err(CollaborationError::Refused(
            "a mailbox is already being created".to_string(),
        ));
    };
    let pool = crate::contacts::contacts_pool(app).await?;
    if mailbox::load(&pool).await?.is_some() {
        return Err(CollaborationError::MailboxExists(
            "this device already has a mailbox".to_string(),
        ));
    }
    let identity = crate::people::identity::ensure_identity(app, &pool)
        .await
        .map_err(|error| CollaborationError::Failed(error.into_message()))?;
    let key = identity
        .signing_key()
        .map_err(|error| CollaborationError::KeyUnavailable(error.into_message()))?;
    let id =
        MailboxId::generate().map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let owner = person_owner_key(key, &id)
        .map_err(|error| CollaborationError::Failed(error.to_string()))?;
    let created = mailbox::PersonMailbox {
        relay,
        relay_pin: pin,
        id,
        read_through: 0,
        seen: Vec::new(),
    };
    let target = pass::relay_target(&created.relay, created.relay_pin);
    match &authority {
        MailboxAuthority::SetupToken(token) => {
            create_mailbox(&target, id, RELAY_LOOPBACK, token, &owner).await
        }
        MailboxAuthority::Vault(vault) => {
            let claimant = Claimant {
                space: vault.space,
                admin: &vault.admin,
            };
            create_mailbox_authorized(&target, id, RELAY_LOOPBACK, &claimant, &owner).await
        }
    }
    .map_err(|error| CollaborationError::RelayUnavailable(error.to_string()))?;
    if !mailbox::insert(&pool, &created).await? {
        return Err(CollaborationError::MailboxExists(
            "this device already has a mailbox".to_string(),
        ));
    }
    pass.wake();
    emit_changed(app);
    Ok(())
}

/// The vault reads and writes one resting [`setup`] pass makes when it has no mailbox work, in
/// the order the pass makes them. Every step that needs the app (the keyring copy of the person
/// key, the profile file, the device signer, and the start pruning that reads the device id) is
/// left out, so a pass that reaches those steps costs at least this much.
#[cfg(all(test, desktop))]
pub(crate) async fn resting_pass_vault_work(pool: &sqlx::SqlitePool) -> Result<(), String> {
    let now = chrono::Utc::now();
    let mailbox_work = mailbox::load(pool).await?.is_some()
        || !ganbaru_sync_replica::service::resends::due_acceptances(pool, now.timestamp_millis())
            .await?
            .is_empty()
        || !crate::contacts::mailbox::due_answers(pool, now)
            .await?
            .is_empty();
    if mailbox_work {
        return Err("the resting pass found mailbox work".to_string());
    }
    // `settle_founded` and `act_on_starts` read the identity row before the keyring.
    let identity = crate::people::identity::load_identity_row(pool).await?;
    crate::people::identity::load_identity_row(pool).await?;
    if identity.is_some() {
        crate::contacts::collaboration::load(pool).await?;
    }
    // `publish_member_rows` reads the shared spaces, then refreshes the scope context.
    scoped::active_shared_spaces(pool).await?;
    if let Some(identity) = crate::people::identity::load_identity_row(pool).await?
        && let Ok(own) = ganbaru_contacts::PersonPublicKey::from_text(&identity.public_key)
    {
        scope_context::refresh_scope_context(pool, &own, now.timestamp_millis()).await?;
    }
    scope_context::fill_member_shells(pool).await?;
    Ok(())
}

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod tests;
