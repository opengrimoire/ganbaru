//! The order of creations competing for one row key, and the detection of an applied creation
//! that loses under it at apply.

use ganbaru_sync_contracts::{Seq, SpaceId, WriterId};

use super::block_on;
use super::containment::{next_op, receive, shared_vault};
use super::seal_firewall::{row_space, sealed_create};
use crate::collision::{Claim, outranking, record};
use crate::manifest::vault::{projects, quick_notes};

fn space(byte: u8) -> SpaceId {
    SpaceId::from_bytes([byte; 16])
}

fn creation(writer: u8, seq: Seq) -> Option<(WriterId, Seq)> {
    Some((WriterId::from_bytes([writer; 16]), seq))
}

#[test]
fn collision_order_prefers_the_personal_space_then_the_lowest_space_writer_and_sequence() {
    let personal = Some(space(9));
    let claim = |id, creation| Claim::new(personal, space(id), creation);
    let order = [
        claim(9, creation(2, 1)),
        claim(1, None),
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
            let home = *shared.ctx.space.as_bytes();
            let number = u128::from_be_bytes(home);
            let near = |offset: i128| {
                SpaceId::from_bytes(number.wrapping_add_signed(offset).to_be_bytes())
            };
            let claim = |space| (space, creation(5, 1).unwrap());
            for space in [near(1), near(-1), near(-2)] {
                sqlx::query(
                    "INSERT INTO sync_spaces
                         (space_id, vault_id, kind, parent_space_id, created_at_ms)
                     SELECT ?, vault_id, 'shared', space_id, 0 FROM sync_spaces
                     WHERE kind = 'personal'",
                )
                .bind(space.as_bytes().as_slice())
                .execute(&mut replica.conn)
                .await
                .unwrap();
            }

            // Above the home, and in the home itself, a creation loses.
            for (space, creation) in [claim(near(1)), claim(shared.ctx.space)] {
                record(&mut replica.conn, space, row, creation)
                    .await
                    .unwrap();
                let winner = outranking(&mut replica.conn, row.0, row.1).await.unwrap();
                assert_eq!(winner, None);
            }

            let mut below = [claim(near(-1)), claim(near(-2))];
            if reversed {
                below.reverse();
            }
            for (space, creation) in below {
                record(&mut replica.conn, space, row, creation)
                    .await
                    .unwrap();
            }
            let winner = outranking(&mut replica.conn, row.0, row.1).await.unwrap();
            assert_eq!(
                winner,
                Some(Claim::new(
                    Some(replica.ctx.space),
                    near(-2),
                    creation(5, 1)
                ))
            );
        }
    });
}
