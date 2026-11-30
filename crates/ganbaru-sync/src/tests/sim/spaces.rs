//! Several spaces per replica: every replica holds the personal space and the shared spaces
//! carved out of it, binds move projects into them while replicas edit, and the replicas end
//! with the same rows in the same spaces whatever order they met the binds, the edits, and each
//! other in.

use ganbaru_sync_contracts::{
    ChildSpace, DeviceRole, Entry, Envelope, Proposal, Remove, RowKey, ScopeBind, ScopeKind,
    ScopeRoot, SetRole, SignedCharter, SpaceId, SpaceKind, SpaceMembership, TableId, WriterId,
    sign_charter, sign_proposal,
};

use super::super::block_on;
use super::super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, VAULT_ID, anchor_admin, anchor_device_key, device_admin,
    device_id, device_key, enroll_entry, install_bound_charter, pair, person, person_proposal,
    quoted, rank, recovery_admin, test_charter,
};
use super::{Rng, SEED_VARIABLE, SEEDS_VARIABLE, SeedGuard, number};
use crate::collision::Claim;
use crate::manifest::vault::{notes, projects};
use crate::scope::{Home, Resolver};
use crate::{SpaceContext, StoreOutcome, SyncError, merge};

const CREATED: &str = "2027-01-01T00:00:00.000Z";
/// Projects the vault starts with, each one a scope root a bind can move.
const PROJECTS: usize = 4;
/// Shared spaces a run founds at most, each one bound to its own project.
const MAX_SHARED: usize = 3;
const STEPS: usize = 48;
const DEFAULT_SEEDS: u64 = 12;
const WORDS: &[&str] = &["alpha", "beta", "gamma", "delta", "plan", "call"];

fn project(number: usize) -> String {
    format!("project-{number}")
}

fn section(number: usize) -> String {
    format!("section-{number}")
}

fn status(number: usize) -> String {
    format!("status-{number}")
}

fn root(key: &str) -> ScopeRoot {
    ScopeRoot {
        kind: ScopeKind::Project,
        key: RowKey::new(key).unwrap(),
    }
}

/// SQL adding project `number` with one section and one status.
fn project_sql(number: usize) -> String {
    let created = quoted(CREATED);
    let order = quoted(&rank(number as u32 + 1));
    let first = quoted(&rank(1));
    format!(
        "INSERT OR IGNORE INTO project_groups (id, name, created_at, updated_at, order_key)
         VALUES ('group-spaces', 'Spaces', {created}, {created}, {first});
         INSERT INTO projects (id, name, created_at, updated_at) VALUES ('{project}', 'Project', {created}, {created}); INSERT INTO collab_placements (id, group_id, order_key) VALUES ('{project}', 'group-spaces', {order});
         INSERT INTO project_sections (id, project_id, name, created_at, updated_at, order_key)
         VALUES ('{section}', '{project}', 'Backlog', {created}, {created}, {first});
         INSERT INTO project_statuses
             (id, project_id, name, category, terminal, created_at, updated_at, order_key)
         VALUES ('{status}', '{project}', 'Open', 'not_started', 0, {created}, {created},
                 {first});",
        project = project(number),
        section = section(number),
        status = status(number),
    )
}

/// SQL adding task `id` to project `number` at `position`.
fn task_sql(id: &str, number: usize, title: &str, position: u32) -> String {
    let created = quoted(CREATED);
    let order = quoted(&rank(position));
    format!(
        "INSERT INTO project_tasks
             (id, project_id, section_id, status_id, title, section_order_key, status_order_key,
              created_at, updated_at)
         VALUES ('{id}', '{}', '{}', '{}', '{title}', {order}, {order}, {created}, {created});",
        project(number),
        section(number),
        status(number),
    )
}

/// A writer seed distinct for every purpose, space, and device.
fn seed(purpose: u8, space: SpaceId, index: usize) -> [u8; 32] {
    let mut seed = [purpose; 32];
    seed[..16].copy_from_slice(space.as_bytes());
    seed[16] = index as u8;
    seed
}

/// A shared space every replica holds.
struct Shared {
    ctx: SpaceContext,
    charter: SignedCharter,
    root: String,
}

impl Shared {
    /// The child space entry that binds the space's root.
    fn entry(&self) -> Entry {
        Entry::ChildSpace(ChildSpace {
            charter_digest: self.charter.hash(),
            space: self.ctx.space,
            root: root(&self.root),
            membership: SpaceMembership::Explicit,
        })
    }

    /// The scope bind entry that binds the space's root, for a space the replicas already
    /// record under its parent.
    fn bind(&self) -> Entry {
        Entry::ScopeBind(ScopeBind {
            space: self.ctx.space,
            root: root(&self.root),
        })
    }
}

/// Founds the shared space of project `key` under the personal space: every replica records
/// the space with its charter and a local writer, and replica 0 sequences the enrollment of
/// every replica's device into the space's log. The charter reaches the replicas out of band,
/// as an invitation carries it.
async fn found(replicas: &mut [Replica], key: &str) -> Shared {
    let person = person();
    let personal = replicas[0].ctx.space;
    let mut charter = test_charter(&person, personal).charter;
    charter.kind = SpaceKind::Shared {
        parent: personal,
        root: root(key),
    };
    charter.space = charter.shared_space_id().unwrap();
    let charter = sign_charter(&charter, &person).unwrap();
    let ctx = SpaceContext {
        space: charter.charter.space,
        person_key: person.public_key(),
    };
    for replica in replicas.iter_mut() {
        assert_eq!(
            replica.ctx.space, personal,
            "replicas act in the personal space"
        );
        sqlx::query(
            "INSERT OR IGNORE INTO sync_spaces
                (space_id, vault_id, kind, parent_space_id, created_at_ms)
             VALUES (?, ?, 'shared', ?, 1)",
        )
        .bind(ctx.space.as_bytes().as_slice())
        .bind(VAULT_ID)
        .bind(personal.as_bytes().as_slice())
        .execute(&mut replica.conn)
        .await
        .unwrap();
        install_bound_charter(&replica.engine, &mut replica.conn, &ctx, &charter).await;
        if replica.device_id == ANCHOR_DEVICE_ID {
            continue;
        }
        let writer = Identity::new(
            seed(1, ctx.space, replica.index),
            &device_key(&person, replica.index),
            &device_id(replica.index),
            None,
        );
        replica.hold(ctx.clone(), writer);
    }
    let indexes: Vec<usize> = replicas.iter().map(|replica| replica.index).collect();
    let anchor = &mut replicas[0];
    let admin = anchor_admin(&person);
    let mut log = Identity::new(
        seed(0, ctx.space, 0),
        &anchor_device_key(&person),
        ANCHOR_DEVICE_ID,
        None,
    );
    for index in indexes {
        let proposal = sign_proposal(
            &Proposal {
                space: ctx.space,
                charter: charter.hash(),
                author: admin.public_key(),
                created_at_ms: anchor.now_ms as i64,
                entry: enroll_entry(&person, index, DeviceRole::Member),
            },
            &admin,
        )
        .unwrap();
        anchor
            .engine
            .sequence_proposal(
                &mut anchor.conn,
                &ctx,
                &proposal,
                [0; 32],
                &mut log.local(),
                anchor.now_ms,
            )
            .await
            .unwrap()
            .unwrap();
    }
    // The anchor seals the space with the writer that sequences its log, so its device, the
    // sharer's device that anchors the space, emits the baseline.
    anchor.hold(ctx.clone(), log);
    Shared {
        ctx,
        charter,
        root: key.to_owned(),
    }
}

/// Applies every space the replica holds until none applies anything more: a bound space's
/// operations wait for the bind in its parent's log, so one pass over the spaces is not enough.
async fn apply_spaces(replica: &mut Replica) {
    let home = replica.ctx.space;
    loop {
        let mut applied = 0;
        for space in replica.spaces() {
            replica.enter(space);
            for report in replica.apply_all().await.unwrap() {
                applied += report.applied;
            }
        }
        if applied == 0 {
            break;
        }
    }
    replica.enter(home);
}

/// Seals the replica's captures into every space it holds. Returns the operations sealed. A
/// space whose log has not enrolled the replica's device yet refuses the seal, and the captures
/// of its rows stay for a later one.
async fn seal_spaces(replica: &mut Replica) -> usize {
    let home = replica.ctx.space;
    let mut sealed = 0;
    for space in replica.spaces() {
        replica.enter(space);
        let report = match replica.seal().await {
            Err(SyncError::NotEnrolled) => continue,
            report => report.unwrap(),
        };
        assert!(
            report.invalid_rows.is_empty(),
            "replica {} {report:?}",
            replica.index
        );
        sealed += report.sealed_ops;
    }
    replica.enter(home);
    sealed
}

/// Stores what `from` holds of `spaces`, in that order, and applies. Returns whether `to`
/// stored anything.
async fn exchange(to: &mut Replica, from: &mut Replica, spaces: &[SpaceId]) -> bool {
    let (home, from_home) = (to.ctx.space, from.ctx.space);
    let mut stored = false;
    for space in spaces {
        to.enter(*space);
        from.enter(*space);
        stored |= to
            .pull(from)
            .await
            .iter()
            .any(|outcome| matches!(outcome, StoreOutcome::Stored { .. }));
    }
    to.enter(home);
    from.enter(from_home);
    apply_spaces(to).await;
    stored
}

/// Exchanges every space between every pair, sealing in between, until nothing new is stored
/// or sealed and every replica stores the same operations of every space.
async fn settle(replicas: &mut [Replica]) {
    let spaces = replicas[0].spaces();
    for _ in 0..32 {
        let mut stored = false;
        for target in 0..replicas.len() {
            for source in 0..replicas.len() {
                if source != target {
                    let (to, from) = pair(replicas, target, source);
                    stored |= exchange(to, from, &spaces).await;
                }
            }
        }
        let mut sealed = 0;
        for replica in replicas.iter_mut() {
            sealed += seal_spaces(replica).await;
            replica.check_invariants().await;
        }
        let mut same = true;
        for space in &spaces {
            let mut vectors = Vec::with_capacity(replicas.len());
            for replica in replicas.iter_mut() {
                let home = replica.ctx.space;
                replica.enter(*space);
                vectors.push(replica.stored_vector().await);
                replica.enter(home);
            }
            same &= vectors.windows(2).all(|pair| pair[0] == pair[1]);
        }
        if !stored && sealed == 0 && same {
            return;
        }
    }
    panic!("replicas did not settle");
}

/// The recorded home of a row.
async fn home(replica: &mut Replica, table: TableId, key: &str) -> Option<SpaceId> {
    merge::row_home(&mut replica.conn, table, key)
        .await
        .unwrap()
}

/// Asserts what holds once the replicas settled: the same rows and merge state everywhere, no
/// capture left to seal, no operation held as invalid, every recorded home the one its row
/// resolves to, and every row of a project in that project's space.
async fn assert_settled(replicas: &mut [Replica]) {
    let personal = replicas[0].ctx.space;
    let expected = replicas[0].dump().await;
    for replica in replicas.iter_mut() {
        let index = replica.index;
        let dump = replica.dump().await;
        for (ours, theirs) in dump.iter().zip(&expected) {
            assert_eq!(ours, theirs, "replica {index} differs in {}", ours.0);
        }
        assert_eq!(
            replica.count("SELECT COUNT(*) FROM sync_capture").await,
            0,
            "replica {index} keeps a capture"
        );
        assert_eq!(
            replica
                .count("SELECT COUNT(*) FROM sync_ops WHERE state <> 'applied'")
                .await,
            0,
            "replica {index} holds an operation back"
        );
        let rows: Vec<(i64, String, Vec<u8>)> =
            sqlx::query_as("SELECT table_id, row_key, space_id FROM sync_rows")
                .fetch_all(&mut replica.conn)
                .await
                .unwrap();
        let mut resolver = Resolver::new();
        for (table, key, recorded) in rows {
            let table = TableId(u16::try_from(table).unwrap());
            let recorded = SpaceId::from_slice(&recorded).unwrap();
            let resolved = resolver
                .resolve(&replica.engine, &mut replica.conn, table, &key)
                .await
                .unwrap();
            let resolved = match resolved {
                Home::Personal => personal,
                Home::Space(space) => space,
                other => panic!("replica {index} row {key} resolves to {other:?}"),
            };
            assert_eq!(resolved, recorded, "replica {index} row {key}");
        }
        for (child, table) in [
            ("project_tasks", projects::TASKS_TABLE),
            ("project_sections", projects::SECTIONS_TABLE),
            ("project_statuses", projects::STATUSES_TABLE),
        ] {
            let strays = replica
                .count(&format!(
                    "SELECT COUNT(*) FROM {child} c
                     JOIN sync_rows r ON r.row_key = c.id AND r.table_id = {}
                     JOIN sync_rows p ON p.row_key = c.project_id AND p.table_id = {}
                     WHERE r.space_id <> p.space_id",
                    table.0,
                    projects::PROJECTS_TABLE.0
                ))
                .await;
            assert_eq!(
                strays, 0,
                "replica {index} keeps a {child} row outside its space"
            );
        }
    }
}

/// An anchor and `members` further replicas that hold [`PROJECTS`] projects in the personal
/// space.
async fn vault(salt: u64, members: usize) -> Vec<Replica> {
    let mut anchor = Replica::anchor(0, salt).await;
    for number in 0..PROJECTS {
        anchor.exec(&project_sql(number)).await;
    }
    anchor.seal().await.unwrap();
    let mut replicas = vec![anchor];
    for index in 1..=members {
        let mut member = Replica::new(index, salt).await;
        member.pull(&mut replicas[0]).await;
        replicas.push(member);
    }
    replicas
}

/// The spaces of a replica in an order the run picks.
fn shuffled(rng: &mut Rng, spaces: &[SpaceId]) -> Vec<SpaceId> {
    let mut spaces = spaces.to_vec();
    let turn = rng.below(spaces.len());
    spaces.rotate_left(turn);
    if rng.chance(50) {
        spaces.reverse();
    }
    spaces
}

/// One local edit on `replica`: a new task, a renamed or deleted task, or a renamed project.
/// `created` numbers the tasks of the run, so every task has its own key.
async fn edit(replica: &mut Replica, rng: &mut Rng, created: &mut u32) {
    let tasks: Vec<String> = sqlx::query_scalar("SELECT id FROM project_tasks ORDER BY id")
        .fetch_all(&mut replica.conn)
        .await
        .unwrap();
    let word = WORDS[rng.below(WORDS.len())];
    let task = (!tasks.is_empty()).then(|| tasks[rng.below(tasks.len())].clone());
    match (rng.below(5), task) {
        (2, Some(task)) => {
            replica
                .exec(&format!(
                    "UPDATE project_tasks SET title = '{word}' WHERE id = '{task}'"
                ))
                .await;
        }
        (3, Some(task)) => {
            replica
                .exec(&format!("DELETE FROM project_tasks WHERE id = '{task}'"))
                .await;
        }
        (4, _) => {
            let project = project(rng.below(PROJECTS));
            replica
                .exec(&format!(
                    "UPDATE projects SET name = '{word}' WHERE id = '{project}'"
                ))
                .await;
        }
        _ => {
            *created += 1;
            let id = format!("task-{}-{created}", replica.index);
            replica
                .exec(&task_sql(&id, rng.below(PROJECTS), word, *created + 1))
                .await;
        }
    }
}

/// One seeded run: replicas edit projects and their tasks, seal, and exchange spaces in random
/// order while the anchor founds shared spaces and binds a project into each, with a child
/// space entry or a scope bind entry.
async fn run(seed: u64) {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let mut replicas = vault(700 + seed, 3).await;
    let mut shared: Vec<Shared> = Vec::new();
    let mut unbound: Vec<usize> = (0..PROJECTS).collect();
    let mut created = 0;
    for _ in 0..STEPS {
        let actor = rng.below(replicas.len());
        match rng.below(100) {
            0..=39 => edit(&mut replicas[actor], &mut rng, &mut created).await,
            40..=54 => {
                seal_spaces(&mut replicas[actor]).await;
            }
            55..=89 => {
                let source = (actor + 1 + rng.below(replicas.len() - 1)) % replicas.len();
                let spaces = shuffled(&mut rng, &replicas[actor].spaces());
                let (to, from) = pair(&mut replicas, actor, source);
                exchange(to, from, &spaces).await;
            }
            roll => {
                if shared.len() == MAX_SHARED {
                    continue;
                }
                let number = unbound.remove(rng.below(unbound.len()));
                let space = found(&mut replicas, &project(number)).await;
                let entry = if roll < 95 {
                    space.entry()
                } else {
                    space.bind()
                };
                shared.push(space);
                replicas[0].sequence(entry).await.unwrap().unwrap();
            }
        }
        replicas[actor].check_invariants().await;
    }
    settle(&mut replicas).await;
    assert_settled(&mut replicas).await;
}

#[test]
fn spaces_converge_under_random_binds_and_edits() {
    block_on(async {
        let seeds = match number(SEED_VARIABLE) {
            Some(seed) => seed..seed + 1,
            None => 0..number(SEEDS_VARIABLE).unwrap_or(DEFAULT_SEEDS),
        };
        for seed in seeds {
            run(seed).await;
        }
    });
}

/// Whether a recorded creation outranks the applied creation of task `key`.
async fn outranked(replica: &mut Replica, key: &str) -> bool {
    crate::collision::outranking(&mut replica.conn, projects::TASKS_TABLE, key)
        .await
        .unwrap()
        .is_some()
}

async fn collisions(replica: &mut Replica) -> i64 {
    replica
        .count("SELECT COUNT(*) FROM sync_key_collisions")
        .await
}

/// A creation sealed past a bind's cutoffs by a writer that did not see the bind competes with
/// the bound space's creation of the same key, so the replica that applied the bound space's
/// first records it and detects that its row lost, and the replica that met them in the other
/// order detects none. A creation in the log's space of a row the bind moved never outranks it.
#[test]
fn spaces_collision_at_a_bind_detects_the_losing_creation_in_either_order() {
    block_on(async {
        let mut replicas = vault(602, 2).await;
        let personal = replicas[0].ctx.space;
        replicas[0].exec(&task_sql("task-m", 0, "Moved", 2)).await;
        seal_spaces(&mut replicas[0]).await;
        let shared = found(&mut replicas, &project(0)).await;
        replicas[2]
            .exec(&task_sql("task-x", 1, "Personal", 2))
            .await;
        assert_eq!(seal_spaces(&mut replicas[2]).await, 1);
        replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
        apply_spaces(&mut replicas[0]).await;
        seal_spaces(&mut replicas[0]).await;
        replicas[0].exec(&task_sql("task-x", 0, "Shared", 2)).await;
        assert!(seal_spaces(&mut replicas[0]).await >= 1);

        let spaces = [personal, shared.ctx.space];
        for (target, source) in [(0, 2), (1, 2), (1, 0)] {
            let (to, from) = pair(&mut replicas, target, source);
            exchange(to, from, &spaces).await;
        }
        let expected = [(shared.ctx.space, true), (personal, false)];
        for (replica, (space, loses)) in replicas.iter_mut().zip(expected) {
            let index = replica.index;
            assert_eq!(
                home(replica, projects::TASKS_TABLE, "task-x").await,
                Some(space),
                "replica {index}"
            );
            assert_eq!(collisions(replica).await, 1, "replica {index}");
            assert_eq!(outranked(replica, "task-x").await, loses, "replica {index}");
            replica.check_invariants().await;
        }

        let replica = &mut replicas[0];
        assert_eq!(
            home(replica, projects::TASKS_TABLE, "task-m").await,
            Some(shared.ctx.space)
        );
        let creation = (replica.identity.id(), 99);
        let row = (projects::TASKS_TABLE, "task-m");
        crate::collision::record_claim(&mut replica.conn, personal, row, creation, None)
            .await
            .unwrap();
        assert!(!outranked(replica, "task-m").await);
    });
}

/// The creation that wins task `key`.
async fn winner(replica: &mut Replica, key: &str) -> Option<Claim> {
    crate::collision::winner(&mut replica.conn, projects::TASKS_TABLE, key)
        .await
        .unwrap()
}

/// The creation that wins Notes folder `key`.
async fn folder_winner(replica: &mut Replica, key: &str) -> Option<Claim> {
    crate::collision::winner(&mut replica.conn, notes::FOLDERS_TABLE, key)
        .await
        .unwrap()
}

/// SQL adding Notes folder `id` to project `number`, below folder `parent` if it names one.
fn folder_sql(id: &str, number: usize, parent: Option<&str>) -> String {
    format!(
        "INSERT INTO notes_folders
             (id, project_id, parent_folder_id, name, created_time, last_edited_time)
         VALUES ('{id}', '{}', {}, 'Folder', {created}, {created});",
        project(number),
        parent.map_or_else(|| "NULL".to_owned(), quoted),
        created = quoted(CREATED),
    )
}

/// The winning claim of the personal space, sealed as the latest operation of `replica`.
async fn personal_claim(replica: &mut Replica) -> Option<Claim> {
    let seq = replica.stored_vector().await.get(&replica.writer());
    let space = replica.ctx.space;
    Some(Claim::new(Some(space), space, (replica.writer(), seq)))
}

/// A personal creation a bind moves into a space keeps its personal rank there, so a creation in
/// another space of the same key never wins over it, in whichever order the two arrive.
#[test]
fn spaces_collision_ranks_a_row_a_bind_moved_by_the_space_it_was_created_in() {
    block_on(async {
        for (salt, orders) in [
            (777, [(1, 0), (0, 1), (2, 0), (2, 1), (1, 2), (0, 2)]),
            (778, [(2, 1), (2, 0), (0, 1), (1, 2), (1, 0), (0, 2)]),
        ] {
            let mut replicas = vault(salt, 2).await;
            let personal = replicas[0].ctx.space;
            let a = found(&mut replicas, &project(0)).await;
            let b = found(&mut replicas, &project(2)).await;
            let (t, t_project, y, y_project) = if a.ctx.space < b.ctx.space {
                (a, 0, b, 2)
            } else {
                (b, 2, a, 0)
            };
            replicas[0].sequence(t.entry()).await.unwrap().unwrap();
            settle(&mut replicas).await;
            replicas[1]
                .exec(&task_sql("task-x", t_project, "Shared", 2))
                .await;
            assert_eq!(seal_spaces(&mut replicas[1]).await, 1);
            replicas[2]
                .exec(&task_sql("task-x", y_project, "Private", 2))
                .await;
            assert_eq!(seal_spaces(&mut replicas[2]).await, 1);
            let expected = personal_claim(&mut replicas[2]).await;
            let (to, from) = pair(&mut replicas, 0, 2);
            exchange(to, from, &[personal]).await;
            replicas[0].sequence(y.entry()).await.unwrap().unwrap();
            apply_spaces(&mut replicas[0]).await;
            seal_spaces(&mut replicas[0]).await;

            let spaces = [personal, t.ctx.space, y.ctx.space];
            for (target, source) in orders.into_iter().chain([(1, 0), (2, 0), (0, 1)]) {
                let (to, from) = pair(&mut replicas, target, source);
                exchange(to, from, &spaces).await;
            }
            for replica in &mut replicas {
                let index = replica.index;
                assert_eq!(
                    winner(replica, "task-x").await,
                    expected,
                    "replica {index}, vault {salt}"
                );
                replica.check_invariants().await;
            }
            for (index, loses) in [(0, false), (1, true), (2, false)] {
                let replica = &mut replicas[index];
                let lives = home(replica, projects::TASKS_TABLE, "task-x").await;
                assert_eq!(lives, Some(if loses { t.ctx.space } else { y.ctx.space }));
                assert_eq!(outranked(replica, "task-x").await, loses, "replica {index}");
            }
        }
    });
}

/// Replaying what a bind rolled back decides it as a replica that meets it after the bind does:
/// neither a write nor a creation lands below a row of another space.
#[test]
fn spaces_collision_is_decided_alike_by_the_replay_after_a_bind_and_by_apply() {
    block_on(async {
        for (salt, creates) in [(604, false), (605, true)] {
            let mut replicas = vault(salt, 3).await;
            let personal = replicas[0].ctx.space;
            let shared = found(&mut replicas, &project(0)).await;
            let other = found(&mut replicas, &project(2)).await;
            replicas[2].exec(&folder_sql("folder-p", 1, None)).await;
            seal_spaces(&mut replicas[2]).await;
            replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
            settle(&mut replicas).await;
            replicas[1].exec(&folder_sql("folder-x", 0, None)).await;
            assert_eq!(seal_spaces(&mut replicas[1]).await, 1);
            let below = if creates {
                folder_sql("folder-c", 1, Some("folder-x"))
            } else {
                "UPDATE notes_folders SET parent_folder_id = 'folder-x' WHERE id = 'folder-p'"
                    .to_owned()
            };
            let top = folder_sql("folder-x", 1, None);
            replicas[2].exec(&format!("{top}{below}")).await;
            assert_eq!(seal_spaces(&mut replicas[2]).await, 1);
            replicas[0].sequence(other.entry()).await.unwrap().unwrap();
            apply_spaces(&mut replicas[0]).await;
            seal_spaces(&mut replicas[0]).await;

            // Replica 1 meets the operation before the bind, replica 3 after it.
            let spaces = [personal, shared.ctx.space, other.ctx.space];
            for (target, source, spaces) in [
                (1, 2, &spaces[..]),
                (1, 0, &spaces[..]),
                (3, 0, &spaces[..]),
                (3, 1, &spaces[1..2]),
                (3, 2, &spaces[..]),
            ] {
                let (to, from) = pair(&mut replicas, target, source);
                exchange(to, from, spaces).await;
            }
            let expected = if creates {
                personal_claim(&mut replicas[2]).await
            } else {
                None
            };
            for index in [1, 3] {
                let replica = &mut replicas[index];
                for (key, space) in [
                    ("folder-x", Some(shared.ctx.space)),
                    ("folder-p", Some(personal)),
                    ("folder-c", None),
                ] {
                    assert_eq!(
                        home(replica, notes::FOLDERS_TABLE, key).await,
                        space,
                        "replica {index} {key}"
                    );
                }
                assert_eq!(
                    replica
                        .count(
                            "SELECT COUNT(*) FROM notes_folders WHERE parent_folder_id IS NOT NULL"
                        )
                        .await,
                    0,
                    "replica {index}"
                );
                assert_eq!(
                    folder_winner(replica, "folder-c").await,
                    expected,
                    "replica {index}"
                );
                assert_eq!(
                    collisions(replica).await,
                    if creates { 2 } else { 1 },
                    "replica {index}"
                );
                replica.check_invariants().await;
            }
        }
    });
}

/// A creation past a bind's cutoffs is recorded when its planned home is another bound space,
/// and when an earlier operation of its writer created the parent it names and collided.
#[test]
fn spaces_collision_past_a_cutoff_records_creations_in_another_bound_space_and_below_a_collision() {
    block_on(async {
        for (salt, number) in [(606, 2), (607, 1)] {
            let mut replicas = vault(salt, 4).await;
            let personal = replicas[0].ctx.space;
            // Neither operation of the last member saw a bind.
            let unaware = replicas.len() - 1;
            replicas[unaware]
                .exec(&folder_sql("folder-x", number, None))
                .await;
            assert_eq!(seal_spaces(&mut replicas[unaware]).await, 1);
            let top = personal_claim(&mut replicas[unaware]).await;
            replicas[unaware]
                .exec(&folder_sql("folder-c", number, Some("folder-x")))
                .await;
            assert_eq!(seal_spaces(&mut replicas[unaware]).await, 1);
            let child = personal_claim(&mut replicas[unaware]).await;
            let shared = found(&mut replicas, &project(0)).await;
            let other = found(&mut replicas, &project(2)).await;

            for entry in [shared.entry(), other.entry()] {
                replicas[0].sequence(entry).await.unwrap().unwrap();
                apply_spaces(&mut replicas[0]).await;
                seal_spaces(&mut replicas[0]).await;
            }
            replicas[0].exec(&folder_sql("folder-x", 0, None)).await;
            assert_eq!(seal_spaces(&mut replicas[0]).await, 1);

            // Replica 1 meets the bound space first, replica 2 the personal creations, and
            // replica 3 the personal ones between the binds and the bound space.
            let all = [personal, shared.ctx.space, other.ctx.space];
            for (target, source, spaces) in [
                (1, 0, &all[..]),
                (1, unaware, &all[..]),
                (2, unaware, &all[..]),
                (2, 0, &all[..]),
                (3, 0, &all[..1]),
                (3, unaware, &all[..]),
                (3, 0, &all[..]),
                (0, unaware, &all[..]),
            ] {
                let (to, from) = pair(&mut replicas, target, source);
                exchange(to, from, spaces).await;
            }
            for replica in &mut replicas {
                let index = replica.index;
                for (key, expected) in [("folder-x", top), ("folder-c", child)] {
                    assert_eq!(
                        folder_winner(replica, key).await,
                        expected,
                        "replica {index} {key}, vault {salt}"
                    );
                }
                replica.check_invariants().await;
            }
        }
    });
}

/// Stores what `from` holds of the space both act in, except the operations of `without`.
async fn pull_without(to: &mut Replica, from: &mut Replica, without: WriterId) {
    let known = to.stored_vector().await;
    let mut ops = from.ops_since(&known).await;
    ops.retain(|bytes| Envelope::decode(bytes).unwrap().writer != without);
    to.receive(&ops).await;
    apply_spaces(to).await;
}

/// A removal that excludes the operation that created a row a bind moved leaves the decision on
/// a creation of the same key by a writer that did not see the bind as it was, in whichever
/// order the removal and that creation arrive, and so does a chain that takes the removal back.
#[test]
fn spaces_collision_decision_survives_the_removal_of_the_creator_of_a_moved_row() {
    block_on(async {
        let mut replicas = vault(610, 7).await;
        let personal = replicas[0].ctx.space;
        replicas[0]
            .sequence(Entry::SetRole(SetRole::Device {
                device_id: device_id(1),
                role: DeviceRole::Admin(device_admin(1).public_key()),
            }))
            .await
            .unwrap()
            .unwrap();
        let creator = replicas[2].writer();
        replicas[2].exec(&task_sql("task-m", 0, "Moved", 2)).await;
        assert_eq!(seal_spaces(&mut replicas[2]).await, 1);
        replicas[3].exec(&task_sql("task-m", 1, "Unaware", 2)).await;
        assert_eq!(seal_spaces(&mut replicas[3]).await, 1);
        let expected = personal_claim(&mut replicas[3]).await;
        let (to, from) = pair(&mut replicas, 0, 2);
        exchange(to, from, &[personal]).await;
        let shared = found(&mut replicas, &project(0)).await;
        let spaces = [personal, shared.ctx.space];
        replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
        apply_spaces(&mut replicas[0]).await;
        seal_spaces(&mut replicas[0]).await;

        // An admin that never stored the creator's operations takes over and removes its
        // device. The recovery key later hands the anchor to a device that did not see that.
        for index in [1, 7] {
            let (to, from) = pair(&mut replicas, index, 0);
            pull_without(to, from, creator).await;
        }
        let taker = &mut replicas[1];
        let handover = taker.handover_proposal(&device_admin(1)).await;
        taker.seal_handover(&handover, None).await.unwrap().unwrap();
        let removal = person_proposal(
            &taker.person,
            personal,
            &device_admin(1),
            taker.now_ms,
            Entry::Remove(Remove {
                device_id: device_id(2),
            }),
        );
        taker.sequence_signed(&removal).await.unwrap().unwrap();
        let restorer = &mut replicas[7];
        let handover = restorer.handover_proposal(&recovery_admin(&person())).await;
        restorer
            .seal_handover(&handover, None)
            .await
            .unwrap()
            .unwrap();

        // Replica 4 meets the removal last and 5 before the creation. Replica 6 stores the
        // creator's operation only after the removal, the bind, and the creation.
        for (target, sources) in [(4, [0, 3, 1]), (5, [0, 1, 3]), (6, [1, 3, 2])] {
            for source in sources {
                let (to, from) = pair(&mut replicas, target, source);
                if (target, source) == (6, 1) {
                    pull_without(to, from, creator).await;
                } else {
                    exchange(to, from, &spaces).await;
                }
                if source == 1 {
                    let (to, from) = pair(&mut replicas, target, 0);
                    exchange(to, from, &spaces[1..]).await;
                }
            }
        }
        for excluded in [true, false] {
            for index in [4, 5, 6] {
                let replica = &mut replicas[index];
                assert_eq!(
                    replica
                        .count(
                            "SELECT COUNT(*) > 0 FROM sync_ops WHERE excluded_revision IS NOT NULL"
                        )
                        .await,
                    i64::from(excluded),
                    "replica {index}"
                );
                assert_eq!(
                    home(replica, projects::TASKS_TABLE, "task-m").await,
                    Some(shared.ctx.space),
                    "replica {index}, excluded {excluded}"
                );
                assert!(
                    !outranked(replica, "task-m").await,
                    "replica {index}, excluded {excluded}"
                );
                if excluded {
                    assert_eq!(winner(replica, "task-m").await, expected, "replica {index}");
                }
                replica.check_invariants().await;
            }
            let winners = [
                winner(&mut replicas[4], "task-m").await,
                winner(&mut replicas[5], "task-m").await,
                winner(&mut replicas[6], "task-m").await,
            ];
            assert_eq!(winners[0], winners[1]);
            assert_eq!(winners[0], winners[2]);
            for index in [4, 5, 6] {
                let (to, from) = pair(&mut replicas, index, 7);
                exchange(to, from, &[personal]).await;
            }
        }
    });
}

/// One seeded run in which replicas create tasks of a few keys in random projects while binds
/// move the projects into shared spaces, so the keys collide across spaces. Every replica ends
/// naming the same winner of every key, whatever row it holds.
async fn run_colliding(seed: u64) -> usize {
    let _guard = SeedGuard(seed);
    let mut rng = Rng(seed);
    let mut replicas = vault(800 + seed, 3).await;
    let mut shared: Vec<Shared> = Vec::new();
    let mut unbound: Vec<usize> = (0..PROJECTS).collect();
    for step in 0..STEPS {
        let actor = rng.below(replicas.len());
        match rng.below(100) {
            0..=34 => {
                let key = format!("task-{}", rng.below(6));
                let taken = replicas[actor]
                    .scalar_text(&format!("SELECT id FROM project_tasks WHERE id = '{key}'"))
                    .await;
                let sql = if taken.is_some() {
                    let word = WORDS[rng.below(WORDS.len())];
                    format!("UPDATE project_tasks SET title = '{word}' WHERE id = '{key}'")
                } else {
                    let position = u32::try_from(step).unwrap() + 2;
                    task_sql(&key, rng.below(PROJECTS), "Task", position)
                };
                replicas[actor].exec(&sql).await;
            }
            35..=54 => {
                seal_spaces(&mut replicas[actor]).await;
            }
            55..=84 => {
                let source = (actor + 1 + rng.below(replicas.len() - 1)) % replicas.len();
                let spaces = shuffled(&mut rng, &replicas[actor].spaces());
                let (to, from) = pair(&mut replicas, actor, source);
                exchange(to, from, &spaces).await;
            }
            _ => {
                if shared.len() == MAX_SHARED {
                    continue;
                }
                let number = unbound.remove(rng.below(unbound.len()));
                let space = found(&mut replicas, &project(number)).await;
                let entry = space.entry();
                shared.push(space);
                replicas[0].sequence(entry).await.unwrap().unwrap();
            }
        }
        replicas[actor].check_invariants().await;
    }
    settle(&mut replicas).await;
    let mut contested = 0;
    for number in 0..6 {
        let key = format!("task-{number}");
        let expected = winner(&mut replicas[0], &key).await;
        for replica in &mut replicas {
            let index = replica.index;
            assert_eq!(
                winner(replica, &key).await,
                expected,
                "replica {index} {key}"
            );
            contested += usize::from(
                replica
                    .count(&format!(
                        "SELECT COUNT(*) FROM sync_row_claims WHERE row_key = '{key}'"
                    ))
                    .await
                    > 0,
            );
        }
    }
    contested
}

#[test]
fn spaces_collision_winners_agree_under_random_binds_and_colliding_creations() {
    block_on(async {
        let seeds = match number(SEED_VARIABLE) {
            Some(seed) => seed..seed + 1,
            None => 0..number(SEEDS_VARIABLE).unwrap_or(DEFAULT_SEEDS),
        };
        let several = seeds.end - seeds.start >= DEFAULT_SEEDS;
        let mut contested = 0;
        for seed in seeds {
            contested += run_colliding(seed).await;
        }
        assert!(!several || contested > 0, "no key collided");
    });
}

/// A bind that rolls an operation back keeps the key collision the operation met, whatever space
/// holds the key, instead of applying the creation to a row of another space.
#[test]
fn spaces_collision_survives_the_rollback_of_a_bind() {
    block_on(async {
        let mut replicas = vault(603, 2).await;
        let personal = replicas[0].ctx.space;
        let shared = found(&mut replicas, &project(0)).await;
        replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
        settle(&mut replicas).await;
        replicas[1].exec(&task_sql("task-x", 0, "Shared", 2)).await;
        assert_eq!(seal_spaces(&mut replicas[1]).await, 1);
        replicas[2]
            .exec(&task_sql("task-x", 1, "Personal", 2))
            .await;
        assert_eq!(seal_spaces(&mut replicas[2]).await, 1);
        let (to, from) = pair(&mut replicas, 1, 2);
        exchange(to, from, &[personal]).await;
        assert_eq!(collisions(&mut replicas[1]).await, 1);

        // The anchor binds another project without having met the colliding operation.
        let other = found(&mut replicas, &project(2)).await;
        replicas[0].sequence(other.entry()).await.unwrap().unwrap();
        apply_spaces(&mut replicas[0]).await;
        let (to, from) = pair(&mut replicas, 1, 0);
        exchange(to, from, &[personal]).await;

        let replica = &mut replicas[1];
        assert_eq!(
            home(replica, projects::PROJECTS_TABLE, &project(2)).await,
            Some(other.ctx.space),
            "the bind settled"
        );
        assert_eq!(
            home(replica, projects::TASKS_TABLE, "task-x").await,
            Some(shared.ctx.space)
        );
        assert_eq!(collisions(replica).await, 1);
        assert!(outranked(replica, "task-x").await);
        assert_eq!(
            replica
                .count(
                    "SELECT COUNT(*) FROM sync_register_versions v
                     JOIN sync_writers w ON w.writer_id = v.writer_id
                     JOIN sync_rows r ON r.table_id = v.table_id AND r.row_key = v.row_key
                     WHERE v.row_key = 'task-x' AND w.space_id <> r.space_id"
                )
                .await,
            0
        );
        replica.check_invariants().await;
    });
}

/// A key created in two spaces at once stays, on each replica, in the space whose creation the
/// replica applied first, and the later creation is recorded and skipped as a key collision in
/// either direction, so no operation is held. The row never spans two spaces, and replicas that
/// met the creations in the same order agree. Replicas that met them in different orders do not,
/// which `docs/algorithms/sync/spaces.md` lists as a known gap.
#[test]
fn spaces_keep_a_key_created_in_two_spaces_in_the_space_each_replica_met_first() {
    block_on(async {
        let mut replicas = vault(601, 3).await;
        let personal = replicas[0].ctx.space;
        let shared = found(&mut replicas, &project(0)).await;
        replicas[0].sequence(shared.entry()).await.unwrap().unwrap();
        settle(&mut replicas).await;
        assert_settled(&mut replicas).await;
        let spaces = [personal, shared.ctx.space];

        // One device creates the key under the bound project, another under a personal one.
        replicas[1].exec(&task_sql("task-x", 0, "Shared", 2)).await;
        assert_eq!(seal_spaces(&mut replicas[1]).await, 1);
        replicas[2]
            .exec(&task_sql("task-x", 1, "Personal", 2))
            .await;
        assert_eq!(seal_spaces(&mut replicas[2]).await, 1);

        // The anchor meets the personal creation first, the last member the shared one.
        for (target, sources) in [(0, [2, 1]), (3, [1, 2])] {
            for source in sources {
                let (to, from) = pair(&mut replicas, target, source);
                exchange(to, from, &spaces).await;
            }
        }
        for _ in 0..3 {
            for target in 0..replicas.len() {
                for source in 0..replicas.len() {
                    if source != target {
                        let (to, from) = pair(&mut replicas, target, source);
                        exchange(to, from, &spaces).await;
                    }
                }
            }
        }

        // Every replica records the creation it met second as a key collision and holds nothing.
        let kept = [
            (personal, 1),
            (shared.ctx.space, 0),
            (personal, 1),
            (shared.ctx.space, 0),
        ];
        for (replica, (space, number)) in replicas.iter_mut().zip(kept) {
            let index = replica.index;
            assert_eq!(
                home(replica, projects::TASKS_TABLE, "task-x").await,
                Some(space),
                "replica {index}"
            );
            assert_eq!(
                replica
                    .scalar_text("SELECT project_id FROM project_tasks WHERE id = 'task-x'")
                    .await,
                Some(project(number)),
                "replica {index}"
            );
            assert_eq!(
                home(replica, projects::PROJECTS_TABLE, &project(number)).await,
                Some(space),
                "replica {index}"
            );
            assert_eq!(
                replica
                    .count(
                        "SELECT COUNT(*) FROM sync_ops
                         WHERE state = 'held' AND hold_reason = 'invalid'"
                    )
                    .await,
                0,
                "replica {index}"
            );
            assert_eq!(
                replica
                    .count("SELECT COUNT(*) FROM sync_key_collisions")
                    .await,
                1,
                "replica {index}"
            );
            replica.check_invariants().await;
        }
        for (ours, theirs) in [(0, 2), (1, 3)] {
            let expected = replicas[theirs].dump().await;
            for (ours, theirs) in replicas[ours].dump().await.iter().zip(&expected) {
                assert_eq!(ours, theirs, "differs in {}", ours.0);
            }
        }
    });
}
