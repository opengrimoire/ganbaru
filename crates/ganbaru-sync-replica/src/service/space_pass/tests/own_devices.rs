//! A person's own devices with shared spaces: a snapshot copy carries every space and verifies
//! each shared one against the binds of its parent, carry-forward keeps local work of every
//! space, and Reset sync state founds a new personal space and leaves the shared ones.

use super::*;
use crate::{backup, carry_forward};
use ganbaru_sync::local;
use ganbaru_sync_contracts::SpaceKind;
use sqlx::Connection as _;

/// The personal space of `device` and its charter.
async fn personal(device: &Device) -> (SpaceContext, SignedCharter) {
    let ctx = SpaceContext {
        space: SpaceId::personal(VAULT_ID),
        person_key: person().public_key(),
    };
    let mut conn = acquire(&device.pool).await.expect("connection");
    let charter = Engine::vault()
        .charter(&mut conn, &ctx)
        .await
        .expect("read charter")
        .expect("personal charter");
    (ctx, charter)
}

/// A snapshot copy of `device`'s vault as it leaves that device, written to `name` beside it.
async fn snapshot(device: &Device, name: &str) -> PathBuf {
    let path = device.host.0.root.join(name);
    backup::vacuum_database(&device.pool, &path)
        .await
        .expect("copy the vault database");
    backup::prepare_snapshot_copy(&path)
        .await
        .expect("prepare the snapshot copy");
    path
}

/// Runs `statement` with `charter` bound first and `space` second on the database at `path`.
async fn edit_copy(
    path: &std::path::Path,
    statement: &str,
    charter: &SignedCharter,
    space: SpaceId,
) {
    run_on_copy(
        path,
        statement,
        &[charter.encode(), space.as_bytes().to_vec()],
    )
    .await;
}

/// Runs `statement` with `binds` bound in order on the database at `path`.
async fn run_on_copy(path: &std::path::Path, statement: &str, binds: &[Vec<u8>]) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path);
    let mut conn = sqlx::SqliteConnection::connect_with(&options)
        .await
        .expect("open copy");
    let mut query = sqlx::query(sqlx::AssertSqlSafe(statement));
    for bind in binds {
        query = query.bind(bind.clone());
    }
    query.execute(&mut conn).await.expect("edit copy");
    conn.close().await.expect("close copy");
}

/// How many derived binds the database at `path` holds for the log of `space`.
async fn copy_binds(path: &std::path::Path, space: SpaceId) -> i64 {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path);
    let mut conn = sqlx::SqliteConnection::connect_with(&options)
        .await
        .expect("open copy");
    let count = sqlx::query_scalar("SELECT COUNT(*) FROM sync_binds WHERE space_id = ?")
        .bind(space.as_bytes().as_slice())
        .fetch_one(&mut conn)
        .await
        .expect("count binds");
    conn.close().await.expect("close copy");
    count
}

/// A shared charter under `parent` signed by a key no device of the pair holds.
fn stranger_charter(template: &SignedCharter, parent: SpaceId) -> SignedCharter {
    let stranger = PersonKeyPair::from_seed(&[9; 32]).expect("stranger seed");
    let mut forged = template.charter.clone();
    forged.founder = stranger.public_key();
    forged.anchor_device_id = "device-stranger".to_string();
    if let SpaceKind::Shared { parent: named, .. } = &mut forged.kind {
        *named = parent;
    }
    forged.space = forged.shared_space_id().expect("shared space id");
    sign_charter(&forged, &stranger).expect("sign charter")
}

/// Verifies the copy at `path` on the member, as a device receiving its own vault does.
async fn verify_on_member(pair: &Pair, path: &std::path::Path) -> Result<(), String> {
    let (ctx, charter) = personal(&pair.member).await;
    let mut live = acquire(&pair.member.pool).await.expect("connection");
    carry_forward::reverify_replacement(
        &Engine::vault(),
        path,
        Some(&mut live),
        &ctx,
        &charter,
        crate::now_ms().expect("clock"),
    )
    .await
    .map(drop)
}

#[test]
fn a_snapshot_with_two_shared_spaces_verifies_and_carries_forward() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        pair.coordinator.add_task("one", "one-sent", 0).await;
        pair.settle().await;
        // Work the member seals while the coordinator is away misses the copy.
        pair.offline.store(true, Ordering::Relaxed);
        pair.member.add_task("one", "one-local", 1).await;
        pair.member.add_task("two", "two-local", 1).await;
        pair.member.add_project("personal-local", 3).await;
        pair.member.pass().await;

        let copy = snapshot(&pair.coordinator, "copy.sqlite").await;
        verify_on_member(&pair, &copy)
            .await
            .expect("the copy's shared spaces are bound");
        let files = pair.member.host.sync_files(VAULT_ID).expect("sync files");
        let report = carry_forward::carry_into_replacement(
            &Engine::vault(),
            &pair.member.host.active_database_path().expect("database"),
            &copy,
            &files,
            pair.member.id(),
            crate::now_ms().expect("clock"),
        )
        .await
        .expect("carry forward")
        .expect("local work carried");
        assert!(
            report.stored > 0 && report.refused_foreign == 0,
            "{report:?}"
        );
        for space in [
            SpaceId::personal(VAULT_ID),
            one.charter.space,
            two.charter.space,
        ] {
            assert!(!files.space(&space).carry_path().exists());
        }

        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(&copy);
        let mut conn = sqlx::SqliteConnection::connect_with(&options)
            .await
            .expect("open copy");
        let spaces: Vec<SpaceId> = local::space_contexts(&mut conn, VAULT_ID)
            .await
            .expect("copy spaces")
            .iter()
            .map(|ctx| ctx.space)
            .collect();
        let mut shared = [one.charter.space, two.charter.space];
        shared.sort();
        assert_eq!(spaces[0], SpaceId::personal(VAULT_ID));
        assert_eq!(spaces[1..], shared[..]);
        let named: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sync_spaces WHERE local_device_id IS NOT NULL",
        )
        .fetch_one(&mut conn)
        .await
        .expect("count local devices");
        assert_eq!(named, 0, "the copy forgets the sender's local device");
        for (table, id) in [
            ("project_tasks", "one-sent"),
            ("project_tasks", "one-local"),
            ("project_tasks", "two-local"),
            ("projects", "personal-local"),
        ] {
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM {table} WHERE id = ?"
            )))
            .bind(id)
            .fetch_one(&mut conn)
            .await
            .expect("count rows");
            assert_eq!(count, 1, "{table} {id}");
        }
        conn.close().await.expect("close copy");
    });
}

#[test]
fn a_snapshot_with_a_shared_space_its_parent_does_not_bind_is_refused() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;

        // The charter of another space under the id of a bound space.
        let copy = snapshot(&pair.coordinator, "swapped.sqlite").await;
        edit_copy(
            &copy,
            "UPDATE sync_spaces SET charter = ? WHERE space_id = ?",
            &two,
            one.charter.space,
        )
        .await;
        let error = verify_on_member(&pair, &copy)
            .await
            .expect_err("a charter of another space is refused");
        assert!(error.contains("of another space"), "{error}");

        // A bound space whose log stays but whose charter is gone.
        let copy = snapshot(&pair.coordinator, "charterless.sqlite").await;
        edit_copy(
            &copy,
            "UPDATE sync_spaces SET charter = NULL WHERE ?1 IS NOT NULL AND space_id = ?2",
            &one,
            one.charter.space,
        )
        .await;
        let error = verify_on_member(&pair, &copy)
            .await
            .expect_err("a log without its charter is refused");
        assert!(error.contains("no verified bind"), "{error}");

        // An active space no bind names, with a charter signed by someone else.
        let unbound = stranger_charter(&one, SpaceId::personal(VAULT_ID));
        let copy = snapshot(&pair.coordinator, "unbound.sqlite").await;
        edit_copy(
            &copy,
            "INSERT INTO sync_spaces
                 (space_id, vault_id, kind, parent_space_id, created_at_ms, charter)
             SELECT ?2, vault_id, 'shared', space_id, 0, ?1 FROM sync_spaces
             WHERE kind = 'personal'",
            &unbound,
            unbound.charter.space,
        )
        .await;
        let error = verify_on_member(&pair, &copy)
            .await
            .expect_err("an unbound shared space is refused");
        assert!(error.contains("no verified bind"), "{error}");

        // The same space, closed, neither seals nor serves and is kept as it is.
        edit_copy(
            &copy,
            "UPDATE sync_spaces SET state = 'closed', charter = ?1 WHERE space_id = ?2",
            &unbound,
            unbound.charter.space,
        )
        .await;
        verify_on_member(&pair, &copy)
            .await
            .expect("a closed space is inert");
    });
}

/// Strips the copy at `path` of the charter and records of `space` and plants a bind of its
/// log naming `child` under `digest`, as a sender forging a nested space would.
async fn strip_and_plant_bind(
    path: &std::path::Path,
    space: SpaceId,
    child: SpaceId,
    digest: [u8; 32],
) {
    run_on_copy(
        path,
        "DELETE FROM sync_auth_envelopes WHERE space_id = ?1",
        &[space.as_bytes().to_vec()],
    )
    .await;
    run_on_copy(
        path,
        "UPDATE sync_spaces SET charter = NULL WHERE space_id = ?1",
        &[space.as_bytes().to_vec()],
    )
    .await;
    run_on_copy(
        path,
        "INSERT INTO sync_binds
             (space_id, revision, child_space_id, scope_kind, root_key, charter_digest, outcome)
         VALUES (?1, 99, ?2, 'project', 'three', ?3, 'applied')",
        &[
            space.as_bytes().to_vec(),
            child.as_bytes().to_vec(),
            digest.to_vec(),
        ],
    )
    .await;
}

#[test]
fn a_charterless_space_vouches_for_no_child() {
    block_on(|| async {
        let (pair, one, _two) = pair_with_three_spaces().await;
        let space = one.charter.space;
        let forged = stranger_charter(&one, space);

        // A bound space kept without a charter or records loses the binds the sender wrote.
        let copy = snapshot(&pair.coordinator, "charterless-binds.sqlite").await;
        strip_and_plant_bind(&copy, space, forged.charter.space, forged.hash()).await;
        assert_eq!(copy_binds(&copy, space).await, 1);
        verify_on_member(&pair, &copy)
            .await
            .expect("a bound space without a charter or records is kept");
        assert_eq!(copy_binds(&copy, space).await, 0);

        // The same planted bind does not vouch for a forged grandchild under that space.
        let copy = snapshot(&pair.coordinator, "forged-grandchild.sqlite").await;
        strip_and_plant_bind(&copy, space, forged.charter.space, forged.hash()).await;
        run_on_copy(
            &copy,
            "INSERT INTO sync_spaces
                 (space_id, vault_id, kind, parent_space_id, created_at_ms, charter)
             SELECT ?2, vault_id, 'shared', ?3, 0, ?1 FROM sync_spaces
             WHERE kind = 'personal'",
            &[
                forged.encode(),
                forged.charter.space.as_bytes().to_vec(),
                space.as_bytes().to_vec(),
            ],
        )
        .await;
        let error = verify_on_member(&pair, &copy)
            .await
            .expect_err("a forged grandchild under a charterless space is refused");
        assert!(error.contains("no verified bind"), "{error}");
    });
}

#[test]
fn a_copy_closing_a_space_this_device_takes_part_in_is_refused() {
    block_on(|| async {
        let (pair, one, _two) = pair_with_three_spaces().await;
        let copy = snapshot(&pair.coordinator, "closed-live.sqlite").await;
        edit_copy(
            &copy,
            "UPDATE sync_spaces SET state = 'closed' WHERE ?1 IS NOT NULL AND space_id = ?2",
            &one,
            one.charter.space,
        )
        .await;
        let error = verify_on_member(&pair, &copy)
            .await
            .expect_err("closing a space the member holds active is refused");
        assert!(error.contains("still takes part in"), "{error}");
    });
}

#[test]
fn reset_sync_state_with_shared_spaces_founds_a_new_personal_space_alone() {
    block_on(|| async {
        let (pair, one, two) = pair_with_three_spaces().await;
        let (_, old_charter) = personal(&pair.coordinator).await;
        let files = pair
            .coordinator
            .host
            .sync_files(VAULT_ID)
            .expect("sync files");
        for space in [one.charter.space, two.charter.space] {
            assert!(files.space(&space).record_path().exists());
        }

        let answer = pair
            .coordinator
            .runtime
            .request_reset()
            .expect("request reset");
        pair.coordinator.pass().await;
        answer
            .await
            .expect("reset answered")
            .expect("reset sync state");

        for space in [one.charter.space, two.charter.space] {
            assert!(!files.space(&space).record_path().exists());
            assert!(!files.space(&space).outbox_path().exists());
        }
        let (_, new_charter) = personal(&pair.coordinator).await;
        assert_ne!(new_charter, old_charter);
        let mut conn = acquire(&pair.coordinator.pool).await.expect("connection");
        let spaces = local::space_contexts(&mut conn, VAULT_ID)
            .await
            .expect("spaces");
        assert_eq!(spaces.len(), 1, "shared spaces wait for a new enrollment");
        assert_eq!(spaces[0].space, SpaceId::personal(VAULT_ID));
        // The rows of the shared projects stay on this computer.
        drop(conn);
        assert_eq!(pair.coordinator.count("projects", "one").await, 1);
        assert_eq!(pair.coordinator.count("projects", "two").await, 1);
    });
}
