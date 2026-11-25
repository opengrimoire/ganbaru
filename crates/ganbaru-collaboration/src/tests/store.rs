//! The stored rows of issued invitations, codes, received invitations, and joins.

use super::fixtures::{DAY, NOW, World, card, person};
use crate::code::{CodeBook, CodeState, Redemption};
use crate::inbox::{InvitationInbox, Receipt, ReceivedInvitation, ReceivedState};
use crate::join::{Join, JoinEnd, JoinPhase, JoinStatus, LogAnchor};
use crate::ledger::IssuedState;
use crate::store::{
    CollaborationRecords, RecordKind, StoredRecord, code_row, issued_row, join_row,
};
use std::collections::BTreeMap;

/// Issues an invitation to a fresh person, since one invitee holds one pending invitation.
fn issue_to_another(world: &mut World) -> crate::ledger::Issued {
    let draft = world.draft_for(person().public_key());
    world.issue_draft(draft).unwrap()
}

fn anchor() -> LogAnchor {
    LogAnchor {
        device_id: "owner-desktop".to_string(),
        tls_fingerprint: [7; 32],
    }
}

/// Records with one of each kind, most states past their first stage.
fn records() -> CollaborationRecords {
    let mut world = World::new();
    let accepted = world.issue();
    let acceptance = world.accept(&accepted);
    world.ledger.accept(&acceptance, NOW + DAY / 24).unwrap();
    let revoked = issue_to_another(&mut world);
    world
        .ledger
        .revoke(
            &revoked.invitation.invitation.id,
            &world.owner_device.key,
            NOW + 2,
        )
        .unwrap();

    let inviter = person();
    let redeemer = person();
    let mut codes = CodeBook::new();
    let code = codes
        .issue(&card(&inviter, false), &inviter, DAY, NOW)
        .unwrap();
    let redemption =
        Redemption::create(&code, &card(&redeemer, false), &redeemer, NOW + 1).unwrap();
    codes.redeem(&redemption, NOW + 1).unwrap();
    let open = codes
        .issue(&card(&inviter, false), &inviter, DAY, NOW)
        .unwrap();
    let code_issuers = BTreeMap::from([
        (code.id, "owner-desktop".to_string()),
        (open.id, "owner-laptop".to_string()),
    ]);

    let inbox = InvitationInbox::from_entries([ReceivedInvitation {
        invitation: issue_to_another(&mut world).invitation,
        receipt: Receipt::Presented {
            consumes_once: true,
        },
        from_unknown: true,
        state: ReceivedState::Declined,
    }])
    .unwrap();

    let waiting =
        Join::accepted(&issue_to_another(&mut world).invitation, "guest-desktop").record();
    let mut joined =
        Join::accepted(&issue_to_another(&mut world).invitation, "guest-desktop").record();
    joined.status = JoinStatus::Joined { anchor: anchor() };
    let mut left =
        Join::accepted(&issue_to_another(&mut world).invitation, "guest-desktop").record();
    left.status = JoinStatus::Ended(JoinEnd::Left);
    let joins = [waiting, joined, left]
        .into_iter()
        .map(|record| (record.invitation, record))
        .collect();

    CollaborationRecords {
        ledger: world.ledger,
        codes,
        code_issuers,
        inbox,
        joins,
        undecodable: Vec::new(),
    }
}

#[test]
/// Replay and revocation survive a restart: a handled invitation or code reloads as handled.
fn records_reload_from_their_rows_unchanged() {
    let records = records();
    let rows = records.rows();
    // Six issued invitations (one accepted, one revoked, and the four issued for the inbox and
    // the joins), two codes, one received invitation, and three joins.
    assert_eq!(rows.len(), 6 + 2 + 1 + 3);
    let reloaded = CollaborationRecords::from_rows(rows.clone());
    assert_eq!(reloaded, records);
    assert_eq!(reloaded.rows(), rows);
    assert!(
        reloaded
            .ledger
            .records()
            .any(|record| matches!(record.state, IssuedState::Revoked { .. }))
    );
    assert!(
        reloaded
            .codes
            .records()
            .any(|code| matches!(code.state, CodeState::Redeemed { .. }))
    );
    let (code_id, issuer) = reloaded.code_issuers.iter().next().unwrap();
    assert!(reloaded.issued_code_here(code_id, issuer));
    assert!(!reloaded.issued_code_here(code_id, "guest-desktop"));
    let invitation = reloaded
        .ledger
        .records()
        .next()
        .unwrap()
        .invitation
        .invitation
        .id;
    assert!(reloaded.issued_invitation_here(&invitation, "owner-desktop"));
    assert!(!reloaded.issued_invitation_here(&invitation, "owner-laptop"));
    for row in &rows {
        assert!(row.key.starts_with(&format!("{}:", row.kind.as_str())));
        assert_eq!(RecordKind::parse(row.kind.as_str()), Some(row.kind));
    }
}

#[test]
/// A later lifecycle stage outranks an earlier one, so a concurrent write never reopens a row.
fn every_state_leads_with_a_rank_that_grows_with_its_stage() {
    let rank = |row: &StoredRecord| u8::from_str_radix(&row.state[..2], 16).unwrap();
    let mut world = World::new();
    let issued = world.issue();
    let id = issued.invitation.invitation.id;
    let pending = issued_row(world.ledger.get(&id).unwrap());
    world
        .ledger
        .revoke(&id, &world.owner_device.key, NOW + 1)
        .unwrap();
    let revoked = issued_row(world.ledger.get(&id).unwrap());
    assert!(rank(&pending) < rank(&revoked));

    let inviter = person();
    let mut codes = CodeBook::new();
    let code = codes
        .issue(&card(&inviter, false), &inviter, DAY, NOW)
        .unwrap();
    let issued_rank = rank(&code_row(codes.records().next().unwrap(), "owner-desktop"));
    codes.revoke(&code.id).unwrap();
    let revoked_rank = rank(&code_row(codes.records().next().unwrap(), "owner-desktop"));
    assert!(issued_rank < revoked_rank);

    let join = Join::accepted(&issue_to_another(&mut world).invitation, "guest-desktop").record();
    let ranks: Vec<u8> = [
        JoinStatus::Waiting,
        JoinStatus::Joined { anchor: anchor() },
        JoinStatus::Ended(JoinEnd::Removed),
    ]
    .into_iter()
    .map(|status| {
        let mut record = join.clone();
        record.status = status;
        rank(&join_row(&record))
    })
    .collect();
    assert_eq!(ranks, [0, 1, 2]);
}

#[test]
/// A row that does not decode, names another id, or forges a state is set aside, never trusted.
fn a_tampered_row_is_left_out_with_its_key() {
    let rows = records().rows();
    let mut tampered = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let mut row = row.clone();
        match index % 4 {
            0 => row.record.replace_range(0..2, "AB"),
            1 => {
                let end = row.key.len();
                let last = if row.key.ends_with('0') { "1" } else { "0" };
                row.key.replace_range(end - 1.., last);
            }
            2 => row.state = "0900".to_string(),
            _ => row.record.push_str("00"),
        }
        tampered.push(row);
    }
    let reloaded = CollaborationRecords::from_rows(tampered.clone());
    let mut expected: Vec<String> = tampered.into_iter().map(|row| row.key).collect();
    let mut undecodable = reloaded.undecodable.clone();
    expected.sort();
    undecodable.sort();
    assert_eq!(undecodable, expected);
    assert_eq!(reloaded.rows(), Vec::new());
}

#[test]
/// A device that restarts before its import commits waits again; a joined space resumes joined only on the
/// accepting device and only while that device holds the space.
fn a_join_resumes_from_its_record() {
    let mut world = World::new();
    let invitation = issue_to_another(&mut world).invitation;
    let mut join = Join::accepted(&invitation, "guest-desktop");
    let attempt = join.enrollment_seen().unwrap();
    join.imported(attempt, join.space(), join.charter(), anchor())
        .unwrap();
    let record = join.record();
    assert_eq!(record.status, JoinStatus::Waiting);
    let held = anchor();
    assert!(
        !Join::resume(&record, "guest-desktop", Some(&held))
            .unwrap()
            .is_usable()
    );

    let JoinPhase::Confirming { attempt, .. } = join.phase() else {
        panic!("not confirming");
    };
    let attempt = *attempt;
    join.exchanged(attempt, &anchor()).unwrap();
    let record = join.record();
    assert_eq!(record.status, JoinStatus::Joined { anchor: anchor() });
    let resumed = Join::resume(&record, "guest-desktop", Some(&held)).unwrap();
    assert!(resumed.is_usable());
    assert_eq!(resumed.anchor(), Some(&anchor()));
    assert_eq!(resumed.record(), record);

    assert_eq!(
        Join::resume(&record, "guest-laptop", Some(&held)),
        None,
        "another device of the person only shows the join"
    );
    let without_space = Join::resume(&record, "guest-desktop", None).unwrap();
    assert!(
        !without_space.is_usable(),
        "the record alone never makes a space usable"
    );
    assert_eq!(without_space.phase(), &JoinPhase::AwaitingEnrollment);
}
