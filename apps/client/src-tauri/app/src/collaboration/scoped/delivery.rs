//! How the changes of one shared scope travel, as the Share dialog shows it: whether the space
//! names a relay, what the last pass found of it, and the people changes of this device that
//! waited too long to be accepted.

use super::{
    AppHandle, BTreeMap, CollaborationError, Entry, Manager, PeopleSources, PersonPublicKey,
    Runtime, ScopeAccessView, ScopeMemberView, Serialize, SpaceId, SqlitePool, capability_names,
    space_authorization, time_text,
};
#[cfg(desktop)]
use super::{
    Capabilities, IssuedState, Member, MemberStatus, ScopePersonRequest, ScopeTarget, emit_changed,
    invitations_of_space, now_ms, own_person, parse_person_key, records_store, remove_person,
    require_capability, set_access,
};
use crate::sync::SyncRuntime;
use ganbaru_sync_replica::outbox::{Outbox, OutboxEntry, OutboxState};
use ganbaru_sync_replica::relay::{
    MAX_RELAYED_PROPOSAL_AGE_MS, RelayProblem, RelayTarget, relay_for_sharing,
};
#[cfg(desktop)]
use ganbaru_sync_replica::service::RelayNamingProblem;
#[cfg(desktop)]
use ganbaru_sync_replica::service::SpaceProposal;
use ganbaru_sync_replica::service::SpaceStatus;
use ganbaru_sync_replica::service::status::RelayDeliveryView;
use std::collections::BTreeSet;

/// How long after it was made a lapsed change still shows, so the notice does not outlast the
/// change it is about.
const LAPSED_SHOWN_MS: i64 = MAX_RELAYED_PROPOSAL_AGE_MS * 2;

/// How the changes of a shared scope travel.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeDeliveryView {
    relay: ScopeRelayView,
    /// The people changes of this device that lapsed and that the person has not made again,
    /// newest first.
    lapsed: Vec<LapsedChangeView>,
}

/// Where the relay of a shared scope stands.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub(super) enum ScopeRelayView {
    /// The scope's space names no relay, so its devices reach each other directly. `own_server`
    /// when the caller's own vault has a server that delivers to other people, so the interface
    /// offers no setup of one.
    None { own_server: bool },
    /// The space could not name the sharer's relay and stays direct meanwhile.
    Unnamed { reason: RelayUnnamedReason },
    /// The space names a relay that no pass of this run has used yet, or the delivery could not
    /// be read.
    Unknown,
    /// The last pass, which finished at `pass_at_ms`, used the relay.
    Carried { pass_at_ms: u64 },
    /// The last pass met a problem of the relay, which may not have stopped it.
    Failing {
        problem: RelayProblem,
        pass_at_ms: u64,
    },
}

/// Why a space could not name the sharer's relay.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum RelayUnnamedReason {
    /// The relay did not answer.
    Unreachable,
    /// The relay asked to be left alone for a while.
    Busy,
    /// The relay speaks an older protocol version, so the relay needs an update.
    RelayNeedsUpdate,
    /// The relay speaks a newer protocol version, so this device needs an update.
    DeviceNeedsUpdate,
    /// The relay holds as many shared spaces as it allows.
    ClaimLimit,
    /// The relay does not accept this computer as an admin of the vault.
    NotAdmin,
    /// The relay, this computer, or the space's log refused for another reason.
    Failed,
}

#[cfg(desktop)]
impl RelayUnnamedReason {
    fn of(problem: RelayNamingProblem) -> Self {
        match problem {
            RelayNamingProblem::Fault(RelayProblem::Unreachable) => Self::Unreachable,
            RelayNamingProblem::Fault(RelayProblem::Busy) => Self::Busy,
            RelayNamingProblem::Fault(RelayProblem::RelayNeedsUpdate) => Self::RelayNeedsUpdate,
            RelayNamingProblem::Fault(RelayProblem::DeviceNeedsUpdate) => Self::DeviceNeedsUpdate,
            RelayNamingProblem::ClaimLimit => Self::ClaimLimit,
            RelayNamingProblem::NotClaimant => Self::NotAdmin,
            RelayNamingProblem::Fault(_)
            | RelayNamingProblem::TakenByOther
            | RelayNamingProblem::Refused
            | RelayNamingProblem::NotSequenced => Self::Failed,
        }
    }
}

/// A people change of this device that waited too long to be accepted.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct LapsedChangeView {
    change: LapsedChange,
    person_key: String,
    name: Option<String>,
    /// Whether the change still applies to the space as it stands, so sending it again in one
    /// action makes sense. An addition whose invitation is no longer pending, an access change
    /// of a person no longer recorded, and an access end already past need a new change.
    resendable: bool,
}

/// What sending a lapsed people change again would do, judged against the space now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resend {
    /// The space already shows what the change asks for, so nothing is sent.
    InEffect,
    /// The change no longer fits the space, so the person makes a new one.
    Stale,
    /// The same change is proposed again.
    Send,
}

/// Where the person a lapsed change names stands now.
#[derive(Debug, Clone, Copy)]
struct Standing {
    /// The space records the person and has not removed them.
    recorded: bool,
    /// The space already shows what the change asks for.
    in_effect: bool,
    /// The person holds a pending invitation to the space.
    invited: bool,
}

/// Judges sending `entry` again at `now_ms` for a person whose standing is `standing`.
fn judge_resend(entry: &Entry, standing: Standing, now_ms: i64) -> Resend {
    if standing.in_effect {
        return Resend::InEffect;
    }
    let ends_in_past = |expires_at_ms: Option<i64>| expires_at_ms.is_some_and(|end| end <= now_ms);
    let fits = match entry {
        Entry::PersonAdmit(admit) => standing.invited && !ends_in_past(admit.expires_at_ms),
        Entry::PersonAccess(access) => standing.recorded && !ends_in_past(access.expires_at_ms),
        Entry::PersonRemove(_) => return Resend::Send,
        _ => false,
    };
    if fits { Resend::Send } else { Resend::Stale }
}

/// What a lapsed change would have done.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum LapsedChange {
    Add,
    Access,
    Remove,
}

/// Why the last attempt of the space could not name a relay. A phone anchors no space, so it
/// names none.
fn unnamed_reason(status: &SpaceStatus) -> Option<RelayUnnamedReason> {
    #[cfg(desktop)]
    return status.relay_naming.map(RelayUnnamedReason::of);
    #[cfg(mobile)]
    {
        let _ = status;
        None
    }
}

/// Where the relay stands for a space whose log names one when `named`, by what the last pass
/// moved over it, why the space could not name one, and whether the caller's own vault has a
/// server that delivers to other people.
fn relay_view(
    named: bool,
    pass: Option<&RelayDeliveryView>,
    unnamed: Option<RelayUnnamedReason>,
    own_server: bool,
) -> ScopeRelayView {
    if !named {
        return match unnamed {
            None => ScopeRelayView::None { own_server },
            Some(reason) => ScopeRelayView::Unnamed { reason },
        };
    }
    let Some(pass) = pass else {
        return ScopeRelayView::Unknown;
    };
    let pass_at_ms = pass.last_pass_at_ms;
    match pass.problem {
        None => ScopeRelayView::Carried { pass_at_ms },
        Some(problem) => ScopeRelayView::Failing {
            problem,
            pass_at_ms,
        },
    }
}

/// Whether the vault itself has a server that delivers to other people. A full copy that only
/// serves the person's own devices does not, because nobody else dials it.
async fn vault_delivers_to_people(
    pool: &SqlitePool,
    vault_id: &str,
) -> Result<bool, CollaborationError> {
    let personal = SpaceId::personal(vault_id);
    match space_authorization(pool, vault_id, personal).await {
        Ok((log, _)) => Ok(relay_for_sharing(&log).is_some()),
        // A vault without an authorization log has nowhere to name a server.
        Err(CollaborationError::NotShared(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

/// The person a people change names and what it does to them.
fn people_change(entry: &Entry) -> Option<(&PersonPublicKey, LapsedChange)> {
    match entry {
        Entry::PersonAdmit(admit) => Some((&admit.person_key, LapsedChange::Add)),
        Entry::PersonAccess(access) => Some((&access.person_key, LapsedChange::Access)),
        Entry::PersonRemove(remove) => Some((&remove.person_key, LapsedChange::Remove)),
        _ => None,
    }
}

/// Whether the access list already shows what a people change asks for.
fn in_effect(entry: &Entry, member: Option<&ScopeMemberView>) -> bool {
    let active = member.filter(|member| member.status == "active");
    let holds = |capabilities, expires_at_ms: Option<i64>| {
        active.is_some_and(|member| {
            member.capabilities == capability_names(capabilities)
                && member.access_ends_at == expires_at_ms.and_then(time_text)
        })
    };
    match entry {
        Entry::PersonAdmit(admit) => holds(admit.capabilities, admit.expires_at_ms),
        Entry::PersonAccess(access) => holds(access.capabilities, access.expires_at_ms),
        Entry::PersonRemove(_) => member.is_none_or(|member| member.status == "removed"),
        _ => false,
    }
}

/// The newest people change among `entries` for each person, keyed by the person's key text.
fn newest_people_changes(entries: &[OutboxEntry]) -> BTreeMap<String, &OutboxEntry> {
    let mut newest: BTreeMap<String, &OutboxEntry> = BTreeMap::new();
    for entry in entries {
        let Some((person, _)) = people_change(&entry.proposal.proposal.entry) else {
            continue;
        };
        let kept = newest.entry(person.to_text()).or_insert(entry);
        if entry.proposal.proposal.created_at_ms >= kept.proposal.proposal.created_at_ms {
            *kept = entry;
        }
    }
    newest
}

/// Whether `entry`, the newest people change of its person, lapsed recently enough to show.
fn shows_lapsed(entry: &OutboxEntry, now_ms: i64) -> bool {
    matches!(entry.state, OutboxState::Lapsed)
        && now_ms.saturating_sub(entry.proposal.proposal.created_at_ms) <= LAPSED_SHOWN_MS
}

/// The lapsed people changes among `entries` that the person should still make again, newest
/// first and at most one for each person: an older change of a person, one made again since,
/// and one the access list already shows are left out. `invited` holds the key text of every
/// person with a pending invitation to the space.
fn lapsed_changes(
    entries: &[OutboxEntry],
    members: &[ScopeMemberView],
    invited: &BTreeSet<String>,
    people: &PeopleSources,
    space: SpaceId,
    now_ms: i64,
) -> Vec<LapsedChangeView> {
    let mut lapsed: Vec<_> = newest_people_changes(entries)
        .into_iter()
        .filter(|(_, entry)| shows_lapsed(entry, now_ms))
        .filter_map(|(person_key, entry)| {
            let proposal = &entry.proposal.proposal;
            let member = members
                .iter()
                .find(|member| member.person_key == person_key);
            let standing = Standing {
                recorded: member.is_some_and(|member| member.status != "removed"),
                in_effect: in_effect(&proposal.entry, member),
                invited: invited.contains(&person_key),
            };
            let resend = judge_resend(&proposal.entry, standing, now_ms);
            if resend == Resend::InEffect {
                return None;
            }
            let (person, change) = people_change(&proposal.entry)?;
            let view = LapsedChangeView {
                change,
                name: people.resolve_in(Some(space), person).name,
                person_key,
                resendable: resend == Resend::Send,
            };
            Some((proposal.created_at_ms, view))
        })
        .collect();
    lapsed.sort_by_key(|(created_at_ms, _)| std::cmp::Reverse(*created_at_ms));
    lapsed.into_iter().map(|(_, view)| view).collect()
}

/// Adds to the access view of a shared scope how the changes of its `space` travel. A scope
/// that is not shared keeps none. It never fails: the view also answers a change that already
/// committed, which an error would invite the person to send again.
pub(super) async fn with_delivery<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    space: Option<SpaceId>,
    people: &PeopleSources,
    now_ms: i64,
    mut view: ScopeAccessView,
) -> ScopeAccessView {
    if let Some(space) = space.filter(|_| view.sharing == "shared") {
        let invited: BTreeSet<String> = view
            .invitations
            .iter()
            .filter(|invitation| invitation.state == "pending")
            .map(|invitation| invitation.invitee_key.clone())
            .collect();
        let read = read_delivery(app, pool, space, people, now_ms, &view.members, &invited).await;
        view.delivery = Some(delivery_or_unknown(read, space));
    }
    view
}

/// The delivery that was read, or after a failed read one that claims nothing about how the
/// changes of `space` travel.
fn delivery_or_unknown(
    read: Result<ScopeDeliveryView, CollaborationError>,
    space: SpaceId,
) -> ScopeDeliveryView {
    read.unwrap_or_else(|error| {
        eprintln!(
            "collaboration: read how the changes of space {} travel: {error:?}",
            space.to_hex()
        );
        ScopeDeliveryView {
            relay: ScopeRelayView::Unknown,
            lapsed: Vec::new(),
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn read_delivery<R: Runtime>(
    app: &AppHandle<R>,
    pool: &SqlitePool,
    space: SpaceId,
    people: &PeopleSources,
    now_ms: i64,
    members: &[ScopeMemberView],
    invited: &BTreeSet<String>,
) -> Result<ScopeDeliveryView, CollaborationError> {
    let vault_id = crate::vault::active_vault_id(app)?;
    let (log, _) = space_authorization(pool, &vault_id, space).await?;
    let statuses = app.state::<SyncRuntime>().space_statuses();
    let status = statuses.iter().find(|status| status.space == space);
    let relay = relay_view(
        RelayTarget::of(&log).is_some(),
        status.and_then(|status| status.relay.as_ref()),
        status.and_then(unnamed_reason),
        vault_delivers_to_people(pool, &vault_id).await?,
    );
    let outbox = load_outbox(app, &vault_id, space).await?;
    let lapsed = lapsed_changes(outbox.entries(), members, invited, people, space, now_ms);
    Ok(ScopeDeliveryView { relay, lapsed })
}

/// The outbox of `space` in the vault `vault_id`.
async fn load_outbox<R: Runtime>(
    app: &AppHandle<R>,
    vault_id: &str,
    space: SpaceId,
) -> Result<Outbox, CollaborationError> {
    let path = crate::sync::sync_files(app, vault_id)?
        .space(&space)
        .outbox_path();
    tauri::async_runtime::spawn_blocking(move || Outbox::load(&path))
        .await
        .map_err(|error| CollaborationError::Failed(format!("read the outbox: {error}")))?
        .map_err(Into::into)
}

/// Whether the space already shows what the people change `entry` asks for, judged on the
/// space's own member entry of the person.
#[cfg(desktop)]
fn member_in_effect(entry: &Entry, member: Option<&Member>) -> bool {
    let active = member.filter(|member| member.status == MemberStatus::Active);
    let holds = |capabilities, expires_at_ms: Option<i64>| {
        active.is_some_and(|member| {
            member.capabilities == capabilities && member.access_end_ms == expires_at_ms
        })
    };
    match entry {
        Entry::PersonAdmit(admit) => holds(admit.capabilities, admit.expires_at_ms),
        Entry::PersonAccess(access) => holds(access.capabilities, access.expires_at_ms),
        Entry::PersonRemove(_) => {
            member.is_none_or(|member| member.status == MemberStatus::Removed)
        }
        _ => false,
    }
}

/// Makes again the lapsed people change of this device that names a person of a scope, after
/// checking it against the space as it stands: a change the space already shows sends nothing,
/// and one that no longer fits is refused so the person makes a new one. The change goes
/// through the same checks as when it was first made.
#[cfg(desktop)]
#[tauri::command]
pub async fn collaboration_send_lapsed_again<R: Runtime>(
    app: AppHandle<R>,
    request: ScopePersonRequest,
) -> Result<(), CollaborationError> {
    let target = ScopeTarget::parse(&request.scope)?;
    let person = parse_person_key(&request.person_key)?;
    let now_ms = now_ms();
    let pool = crate::contacts::contacts_pool(&app).await?;
    let (own, _) = own_person(&app, &pool).await?;
    let caller = require_capability(&pool, &target, &own, Capabilities::NONE, now_ms).await?;
    let vault_id = crate::vault::active_vault_id(&app)?;
    let outbox = load_outbox(&app, &vault_id, caller.space).await?;
    let newest = newest_people_changes(outbox.entries());
    let Some(lapsed) = newest
        .get(&person.to_text())
        .filter(|entry| shows_lapsed(entry, now_ms))
    else {
        return Err(CollaborationError::Refused(
            "no lapsed change names this person".to_string(),
        ));
    };
    let entry = lapsed.proposal.proposal.entry.clone();
    let records = records_store::load(&pool).await?;
    let invited = invitations_of_space(
        &caller.space,
        &records.ledger,
        &records.inbox,
        records.joins.values(),
    )
    .issued
    .iter()
    .any(|issued| {
        matches!(issued.state, IssuedState::Pending)
            && issued.invitation.invitation.invitee == person
    });
    let member = caller.member_of(&person);
    let standing = Standing {
        recorded: member.is_some_and(|member| member.status != MemberStatus::Removed),
        in_effect: member_in_effect(&entry, member),
        invited,
    };
    match (judge_resend(&entry, standing, now_ms), entry) {
        (Resend::InEffect, _) => {
            emit_changed(&app);
            Ok(())
        }
        (Resend::Stale, _) => Err(CollaborationError::Refused(
            "the lapsed change no longer fits the space, so make a new one".to_string(),
        )),
        (Resend::Send, Entry::PersonAccess(access)) => {
            set_access(
                &app,
                &target,
                &person,
                access.capabilities,
                access.expires_at_ms,
                now_ms,
            )
            .await
        }
        (Resend::Send, Entry::PersonRemove(_)) => {
            remove_person(&app, &target, &person, now_ms).await
        }
        (Resend::Send, entry @ Entry::PersonAdmit(_)) => {
            let grants = caller.member.capabilities;
            if !grants.grants(Capabilities::INVITE) && !grants.grants(Capabilities::MANAGE_MEMBERS)
            {
                return Err(CollaborationError::NotPermitted(
                    "adding a person needs the invite capability".to_string(),
                ));
            }
            app.state::<SyncRuntime>()
                .request_space_proposal(caller.space, SpaceProposal::Sign(entry))?;
            emit_changed(&app);
            Ok(())
        }
        (Resend::Send, _) => Err(CollaborationError::Refused(
            "only people changes are sent again".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ganbaru_contacts::PersonKeyPair;
    use ganbaru_sync_contracts::{
        AdminPublicKey, Capabilities, DeviceKeyPair, PersonAccess, PersonRemove, Proposal,
        sign_device_proposal,
    };

    const NOW: i64 = 1_800_000_000_000;

    fn space() -> SpaceId {
        SpaceId::from_slice(&[2; 16]).expect("space id")
    }

    fn person(seed: u8) -> PersonPublicKey {
        PersonKeyPair::from_seed(&[seed; 32])
            .expect("person seed")
            .public_key()
    }

    fn access(seed: u8) -> Entry {
        Entry::PersonAccess(PersonAccess {
            person_key: person(seed),
            capabilities: Capabilities::COMMENT,
            expires_at_ms: None,
        })
    }

    fn remove(seed: u8) -> Entry {
        Entry::PersonRemove(PersonRemove {
            person_key: person(seed),
        })
    }

    fn entry(entry: Entry, created_at_ms: i64, state: OutboxState) -> OutboxEntry {
        let device = DeviceKeyPair::from_seed(&[9; 32]).expect("device seed");
        let proposal = Proposal {
            space: space(),
            charter: [3; 32],
            author: AdminPublicKey::from_bytes(*device.public_key().as_bytes()),
            created_at_ms,
            entry,
        };
        OutboxEntry {
            proposal: sign_device_proposal(&proposal, &device).expect("sign the proposal"),
            state,
        }
    }

    fn member(seed: u8, capabilities: Vec<&'static str>) -> ScopeMemberView {
        ScopeMemberView {
            person_key: person(seed).to_text(),
            person_id: person(seed).contact_id(),
            name: None,
            hue: 0,
            name_source: "none",
            status: "active",
            source: "direct",
            parent_title: None,
            level: None,
            capabilities,
            access_ends_at: None,
            is_self: false,
            channel_admin: false,
            founded_private_channels: 0,
        }
    }

    fn lapsed(entries: &[OutboxEntry], members: &[ScopeMemberView]) -> Vec<LapsedChangeView> {
        lapsed_changes(
            entries,
            members,
            &BTreeSet::new(),
            &PeopleSources::default(),
            space(),
            NOW,
        )
    }

    #[test]
    fn scope_delivery_tells_a_direct_space_from_a_relay_that_works_fails_or_was_not_used() {
        let pass = RelayDeliveryView {
            last_pass_at_ms: 7,
            ..RelayDeliveryView::default()
        };
        let stopped = RelayDeliveryView {
            problem: Some(RelayProblem::Unreachable),
            ..pass.clone()
        };
        for own_server in [false, true] {
            assert_eq!(
                relay_view(false, None, None, own_server),
                ScopeRelayView::None { own_server }
            );
        }
        assert_eq!(
            relay_view(false, None, Some(RelayUnnamedReason::ClaimLimit), true),
            ScopeRelayView::Unnamed {
                reason: RelayUnnamedReason::ClaimLimit
            }
        );
        assert_eq!(relay_view(true, None, None, true), ScopeRelayView::Unknown);
        let unnamed = Some(RelayUnnamedReason::Unreachable);
        assert_eq!(
            relay_view(true, Some(&pass), unnamed, true),
            ScopeRelayView::Carried { pass_at_ms: 7 },
            "a space that names a relay is past naming it"
        );
        assert_eq!(
            relay_view(true, Some(&stopped), None, true),
            ScopeRelayView::Failing {
                problem: RelayProblem::Unreachable,
                pass_at_ms: 7,
            }
        );
    }

    #[cfg(desktop)]
    #[test]
    fn scope_delivery_groups_why_a_space_could_not_name_a_relay_by_what_the_person_can_do() {
        use RelayNamingProblem as Naming;
        use RelayUnnamedReason as Reason;
        let cases = [
            (
                Naming::Fault(RelayProblem::Unreachable),
                Reason::Unreachable,
            ),
            (Naming::Fault(RelayProblem::Busy), Reason::Busy),
            (
                Naming::Fault(RelayProblem::RelayNeedsUpdate),
                Reason::RelayNeedsUpdate,
            ),
            (Naming::Fault(RelayProblem::NoKeys), Reason::Failed),
            (Naming::ClaimLimit, Reason::ClaimLimit),
            (Naming::NotClaimant, Reason::NotAdmin),
            (Naming::TakenByOther, Reason::Failed),
            (Naming::Refused, Reason::Failed),
            (Naming::NotSequenced, Reason::Failed),
        ];
        for (problem, reason) in cases {
            assert_eq!(RelayUnnamedReason::of(problem), reason);
        }
    }

    #[test]
    fn scope_delivery_that_cannot_be_read_is_unknown_instead_of_an_error() {
        let failed = Err(CollaborationError::Failed("read the outbox".to_string()));
        assert_eq!(
            delivery_or_unknown(failed, space()),
            ScopeDeliveryView {
                relay: ScopeRelayView::Unknown,
                lapsed: Vec::new(),
            }
        );
        let read = || ScopeDeliveryView {
            relay: ScopeRelayView::Carried { pass_at_ms: 7 },
            lapsed: Vec::new(),
        };
        assert_eq!(delivery_or_unknown(Ok(read()), space()), read());
    }

    #[test]
    fn scope_delivery_serializes_the_names_the_interface_reads() {
        let view = ScopeDeliveryView {
            relay: ScopeRelayView::Failing {
                problem: RelayProblem::ClaimLimit,
                pass_at_ms: 7,
            },
            lapsed: lapsed(&[entry(access(7), NOW, OutboxState::Lapsed)], &[]),
        };
        assert_eq!(
            serde_json::to_value(view).expect("serialize the view"),
            serde_json::json!({
                "relay": { "kind": "failing", "problem": "claimLimit", "passAtMs": 7 },
                "lapsed": [{ "change": "access", "personKey": person(7).to_text(), "name": null, "resendable": false }],
            })
        );
        assert_eq!(
            serde_json::to_value(ScopeRelayView::None { own_server: true })
                .expect("serialize the relay"),
            serde_json::json!({ "kind": "none", "ownServer": true })
        );
    }

    #[test]
    fn scope_delivery_lists_lapsed_people_changes_newest_first() {
        let entries = [
            entry(access(5), NOW - 20, OutboxState::Lapsed),
            entry(remove(6), NOW - 10, OutboxState::Lapsed),
            entry(
                access(7),
                NOW,
                OutboxState::Pending {
                    released_from: None,
                },
            ),
        ];
        let members = [member(5, Vec::new()), member(6, Vec::new())];
        let shown: Vec<_> = lapsed(&entries, &members)
            .into_iter()
            .map(|view| (view.person_key, view.change))
            .collect();
        assert_eq!(
            shown,
            [
                (person(6).to_text(), LapsedChange::Remove),
                (person(5).to_text(), LapsedChange::Access),
            ]
        );
    }

    #[test]
    fn scope_delivery_drops_a_lapsed_change_that_was_made_again() {
        let pending = OutboxState::Pending {
            released_from: None,
        };
        for again in [access(5), remove(5)] {
            let entries = [
                entry(access(5), NOW - 20, OutboxState::Lapsed),
                entry(again, NOW, pending),
            ];
            assert_eq!(lapsed(&entries, &[member(5, Vec::new())]), []);
        }
    }

    #[test]
    fn scope_delivery_drops_a_lapsed_change_the_access_list_already_shows() {
        let comment = capability_names(Capabilities::COMMENT);
        let changed = [entry(access(5), NOW, OutboxState::Lapsed)];
        assert_eq!(lapsed(&changed, &[member(5, comment)]), []);
        assert_eq!(lapsed(&changed, &[member(5, Vec::new())]).len(), 1);
        let removed = [entry(remove(5), NOW, OutboxState::Lapsed)];
        assert_eq!(lapsed(&removed, &[]), []);
        assert_eq!(lapsed(&removed, &[member(5, Vec::new())]).len(), 1);
    }

    #[test]
    fn scope_delivery_forgets_a_lapsed_change_in_time() {
        let members = [member(5, Vec::new())];
        let shown = |age| {
            lapsed(
                &[entry(access(5), NOW - age, OutboxState::Lapsed)],
                &members,
            )
            .len()
        };
        assert_eq!(shown(LAPSED_SHOWN_MS), 1);
        assert_eq!(shown(LAPSED_SHOWN_MS + 1), 0);
    }

    #[test]
    fn scope_delivery_offers_to_send_again_only_a_change_that_still_fits_the_space() {
        let admit = |expires_at_ms| {
            Entry::PersonAdmit(ganbaru_sync_contracts::PersonAdmit {
                person_key: person(5),
                capabilities: Capabilities::COMMENT,
                expires_at_ms,
            })
        };
        let standing = |recorded, in_effect, invited| Standing {
            recorded,
            in_effect,
            invited,
        };
        assert_eq!(
            judge_resend(&admit(None), standing(false, false, true), NOW),
            Resend::Send
        );
        assert_eq!(
            judge_resend(&admit(None), standing(false, false, false), NOW),
            Resend::Stale,
            "an addition whose invitation is no longer pending needs a new invitation"
        );
        assert_eq!(
            judge_resend(&admit(Some(NOW)), standing(false, false, true), NOW),
            Resend::Stale,
            "an access end already past is not sent again"
        );
        assert_eq!(
            judge_resend(&access(5), standing(true, false, false), NOW),
            Resend::Send
        );
        assert_eq!(
            judge_resend(&access(5), standing(false, false, false), NOW),
            Resend::Stale,
            "a person no longer recorded gets no access change"
        );
        assert_eq!(
            judge_resend(&remove(5), standing(true, false, false), NOW),
            Resend::Send
        );
        for entry in [admit(None), access(5), remove(5)] {
            assert_eq!(
                judge_resend(&entry, standing(true, true, true), NOW),
                Resend::InEffect
            );
        }
    }

    #[test]
    fn scope_delivery_marks_which_lapsed_changes_can_be_sent_again() {
        let entries = [
            entry(access(5), NOW - 20, OutboxState::Lapsed),
            entry(access(6), NOW - 10, OutboxState::Lapsed),
        ];
        let mut gone = member(6, Vec::new());
        gone.status = "removed";
        let shown: Vec<_> = lapsed(&entries, &[member(5, Vec::new()), gone])
            .into_iter()
            .map(|view| (view.person_key, view.resendable))
            .collect();
        assert_eq!(
            shown,
            [(person(6).to_text(), false), (person(5).to_text(), true)]
        );
    }
}
