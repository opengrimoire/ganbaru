//! Several spaces per replica: every replica holds the personal space and the shared spaces
//! carved out of it, binds move projects into them while replicas edit, and the replicas end
//! with the same rows in the same spaces whatever order they met the binds, the edits, and each
//! other in.

use ganbaru_sync_contracts::{
    ChildSpace, DeviceRole, Entry, Proposal, RowKey, ScopeBind, ScopeKind, ScopeRoot,
    SignedCharter, SpaceId, SpaceKind, SpaceMembership, TableId, sign_charter, sign_proposal,
};

use super::super::block_on;
use super::super::replica::{
    ANCHOR_DEVICE_ID, Identity, Replica, VAULT_ID, anchor_admin, anchor_device_key, device_id,
    device_key, enroll_entry, install_bound_charter, pair, person, quoted, rank, test_charter,
};
use super::{Rng, SEED_VARIABLE, SEEDS_VARIABLE, SeedGuard, number};
use crate::manifest::vault::projects;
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
        crate::collision::record(&mut replica.conn, personal, row, creation)
            .await
            .unwrap();
        assert!(!outranked(replica, "task-m").await);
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
