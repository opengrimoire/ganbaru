//! The order of creations competing for one row key, and the detection of an applied creation
//! that loses under it at apply.

use ganbaru_sync_contracts::{Seq, SpaceId, WriterId};

use super::block_on;
use super::containment::{next_op, receive, shared_vault};
use super::replica::Replica;
use super::seal_firewall::{row_space, sealed_create};
use crate::collision::{Claim, outranking, record_claim, record_move, record_row_move, winner};
use crate::manifest::vault::{projects, quick_notes};

fn space(byte: u8) -> SpaceId {
    SpaceId::from_bytes([byte; 16])
}

fn creation(writer: u8, seq: Seq) -> (WriterId, Seq) {
    (WriterId::from_bytes([writer; 16]), seq)
}

/// Adds a shared space whose id lies `offset` from `base`.
async fn near(replica: &mut Replica, base: SpaceId, offset: i128) -> SpaceId {
    let number = u128::from_be_bytes(*base.as_bytes());
    let space = SpaceId::from_bytes(number.wrapping_add_signed(offset).to_be_bytes());
    sqlx::query(
        "INSERT INTO sync_spaces (space_id, vault_id, kind, parent_space_id, created_at_ms)
         SELECT ?, vault_id, 'shared', space_id, 0 FROM sync_spaces WHERE kind = 'personal'",
    )
    .bind(space.as_bytes().as_slice())
    .execute(&mut replica.conn)
    .await
    .unwrap();
    space
}

#[test]
fn collision_order_prefers_the_personal_space_then_the_lowest_space_writer_and_sequence() {
    let personal = Some(space(9));
    let claim = |id, creation| Claim::new(personal, space(id), creation);
    let order = [
        claim(9, creation(2, 1)),
        claim(1, creation(1, 7)),
        claim(1, creation(1, 8)),
        claim(1, creation(2, 1)),
        claim(3, creation(1, 1)),
        claim(10, creation(1, 1)),
    ];
    assert!(order.is_sorted_by(|first, second| first < second));

    // A replica that holds no personal space ranks by space id alone.
    let member = |id| Claim::new(None, space(id), creation(1, 1));
    assert!(member(3) < member(9) && member(9) < member(10));
}

#[test]
fn collision_at_apply_reports_a_shared_row_a_personal_creation_outranks() {
    block_on(async {
        let (mut replica, shared) = shared_vault(88).await;
        let personal = replica.ctx.clone();
        let task = sealed_create(&mut replica, &shared.ctx, projects::TASKS_TABLE, "task-a").await;
        let mut receiver = replica.clone_installation(1).await;
        let create = next_op(
            &mut receiver,
            &personal,
            &replica.identity,
            vec![task],
            Vec::new(),
        )
        .await;
        let report = receive(&mut receiver, &personal, &[create]).await;
        assert_eq!(
            (report.applied, report.held, report.outranked),
            (1, 0, 1),
            "{report:?}"
        );
        let winner = outranking(&mut receiver.conn, projects::TASKS_TABLE, "task-a")
            .await
            .unwrap();
        assert!(winner.is_some());
        assert_eq!(
            row_space(&mut receiver, projects::TASKS_TABLE, "task-a").await,
            Some(shared.ctx.space)
        );
    });
}

#[test]
fn collision_at_apply_never_outranks_a_personal_row() {
    block_on(async {
        let (mut replica, shared) = shared_vault(89).await;
        let personal = replica.ctx.clone();
        let note = sealed_create(&mut replica, &personal, quick_notes::NOTES_TABLE, "note-1").await;
        let create = next_op(
            &mut replica,
            &shared.ctx,
            &shared.writer,
            vec![note],
            Vec::new(),
        )
        .await;
        let mut receiver = replica.clone_installation(1).await;
        let report = receive(&mut receiver, &shared.ctx, &[create]).await;
        assert_eq!(
            (report.applied, report.held, report.outranked),
            (1, 0, 0),
            "{report:?}"
        );
        let winner = outranking(&mut receiver.conn, quick_notes::NOTES_TABLE, "note-1")
            .await
            .unwrap();
        assert_eq!(winner, None);
    });
}

#[test]
fn collision_between_shared_spaces_is_won_by_the_lowest_space_id_whatever_the_arrival_order() {
    block_on(async {
        let row = (projects::TASKS_TABLE, "task-a");
        for reversed in [false, true] {
            let (mut replica, shared) = shared_vault(90).await;
            let home = shared.ctx.space;
            let above = near(&mut replica, home, 1).await;
            let mut below = [
                near(&mut replica, home, -1).await,
                near(&mut replica, home, -2).await,
            ];
            let lowest = below[1];

            // Above the home, and in the home itself, a creation loses.
            for space in [above, home] {
                record_claim(&mut replica.conn, space, row, creation(5, 1), None)
                    .await
                    .unwrap();
                let winner = outranking(&mut replica.conn, row.0, row.1).await.unwrap();
                assert_eq!(winner, None);
            }

            if reversed {
                below.reverse();
            }
            for space in below {
                record_claim(&mut replica.conn, space, row, creation(5, 1), None)
                    .await
                    .unwrap();
            }
            let winner = outranking(&mut replica.conn, row.0, row.1).await.unwrap();
            assert_eq!(
                winner,
                Some(Claim::new(Some(replica.ctx.space), lowest, creation(5, 1)))
            );
        }
    });
}

/// A bind of either competing space changes where its creation belongs and not which one wins.
#[test]
fn collision_between_shared_spaces_keeps_its_winner_when_a_bind_moves_either_side() {
    block_on(async {
        let row = (projects::TASKS_TABLE, "task-a");
        for (offset, losing_side) in [(-1, false), (-1, true), (1, false), (1, true)] {
            let (mut replica, shared) = shared_vault(91).await;
            let home = shared.ctx.space;
            let other = near(&mut replica, home, offset).await;
            let child = near(&mut replica, home, 5).await;
            record_claim(&mut replica.conn, other, row, creation(5, 1), None)
                .await
                .unwrap();
            let before = winner(&mut replica.conn, row.0, row.1).await.unwrap();
            let other_wins = offset < 0;
            assert_eq!(
                before == Some(Claim::new(Some(replica.ctx.space), other, creation(5, 1))),
                other_wins
            );
            assert_eq!(
                outranking(&mut replica.conn, row.0, row.1).await.unwrap(),
                before.filter(|_| other_wins)
            );

            let moves_applied = other_wins == losing_side;
            if moves_applied {
                record_row_move(&mut replica.conn, home, row, child)
                    .await
                    .unwrap();
                sqlx::query("UPDATE sync_rows SET space_id = ? WHERE row_key = 'task-a'")
                    .bind(child.as_bytes().as_slice())
                    .execute(&mut replica.conn)
                    .await
                    .unwrap();
            } else {
                record_move(&mut replica.conn, other, row, creation(5, 1), child)
                    .await
                    .unwrap();
            }
            assert_eq!(
                winner(&mut replica.conn, row.0, row.1).await.unwrap(),
                before
            );
            assert_eq!(
                outranking(&mut replica.conn, row.0, row.1).await.unwrap(),
                before.filter(|_| other_wins)
            );
        }
    });
}
