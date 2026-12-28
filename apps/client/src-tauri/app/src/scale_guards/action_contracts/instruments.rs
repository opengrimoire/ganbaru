//! What one action cost the vault's connection: the statements it ran, the rows SQLite returned,
//! the write transactions it committed, and the virtual machine steps it took.
//!
//! A vault pool holds one connection, so everything an action runs passes through the hooks
//! installed here. Statements come from [`SqlTrace`]. Write transactions come from the SQLite
//! commit hook, which fires for every committed transaction that held the write lock, also when it
//! changed no row; a rolled back transaction does not count. Steps come from a
//! progress handler called every [`STEP_INTERVAL`] instructions. Rows come from the event SQLx
//! reports when it finishes a statement, on the worker thread that owns the connection. Bytes read
//! come from what the kernel reports for that thread, after the page cache was emptied.

use ganbaru_db::test_support::sql_trace::SqlTrace;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::ThreadId;
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber, span, subscriber::Interest};

/// SQLite instructions between two progress callbacks. One callback per instruction keeps the
/// count independent of where a statement starts.
const STEP_INTERVAL: i32 = 1;
/// Target of the event SQLx reports when it finishes a statement.
const SQLX_QUERY_TARGET: &str = "sqlx::query";
/// Text that names the statement used to find a connection's worker thread.
const MARKER_PREFIX: &str = "ganbaru-action-marker-";

/// Costs of one action that do not depend on the machine.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Counts {
    /// Statements that read or write rows or the schema. `BEGIN`, `COMMIT`, and pragmas are not
    /// counted.
    pub(super) statements: u64,
    /// Rows SQLite returned to the application.
    pub(super) rows_fetched: u64,
    /// Committed transactions that held the write lock, changed rows or not.
    pub(super) write_transactions: u64,
    /// SQLite virtual machine steps, which also cover rows a statement reads and discards.
    pub(super) vm_steps: u64,
    /// Bytes SQLite read from its files, starting from an empty page cache: whole pages, so more
    /// than the rows in them, and the most database memory the work can bring in. Zero on a
    /// system that does not report the reads of one thread.
    pub(super) database_bytes_read: u64,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, other: Self) {
        self.statements += other.statements;
        self.rows_fetched += other.rows_fetched;
        self.write_transactions += other.write_transactions;
        self.vm_steps += other.vm_steps;
        self.database_bytes_read += other.database_bytes_read;
    }
}

/// Statements one worker thread finished: the first words SQLx names each by, and its rows.
type FinishedStatements = HashMap<ThreadId, Vec<(String, u64)>>;

/// Process-wide collector of SQLx statement events. It asks for them only while a recording is
/// active, so other tests in the same process pay nothing for it.
#[derive(Default)]
struct RowCollector {
    active: AtomicUsize,
    finished: Mutex<FinishedStatements>,
    /// The kernel's read counters of each thread that ran a marker statement.
    read_counters: Mutex<HashMap<ThreadId, PathBuf>>,
}

impl RowCollector {
    /// The collector, installed as the process subscriber on first use.
    fn shared() -> &'static Arc<Self> {
        static COLLECTOR: OnceLock<Arc<RowCollector>> = OnceLock::new();
        COLLECTOR.get_or_init(|| {
            let collector = Arc::new(Self::default());
            tracing::subscriber::set_global_default(CollectorSubscriber(Arc::clone(&collector)))
                .expect("no other test installs a process subscriber");
            collector
        })
    }

    fn finished(&self) -> MutexGuard<'_, FinishedStatements> {
        self.finished.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read_counters(&self) -> MutexGuard<'_, HashMap<ThreadId, PathBuf>> {
        self.read_counters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Bytes `worker` has read from files so far, zero where the system does not report them.
    fn bytes_read(&self, worker: ThreadId) -> u64 {
        let Some(path) = self.read_counters().get(&worker).cloned() else {
            return 0;
        };
        let counters = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        counters
            .lines()
            .find_map(|line| line.strip_prefix("rchar: "))
            .and_then(|bytes| bytes.parse().ok())
            .expect("the kernel reports the bytes a thread read")
    }
}

struct CollectorSubscriber(Arc<RowCollector>);

impl Subscriber for CollectorSubscriber {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if metadata.target() == SQLX_QUERY_TARGET {
            Interest::sometimes()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == SQLX_QUERY_TARGET && self.0.active.load(Ordering::SeqCst) > 0
    }

    fn event(&self, event: &Event<'_>) {
        let mut statement = FinishedStatement::default();
        event.record(&mut statement);
        if statement.summary.contains(MARKER_PREFIX)
            && let Ok(thread) = std::fs::read_link("/proc/thread-self")
        {
            self.0.read_counters().insert(
                std::thread::current().id(),
                Path::new("/proc").join(thread).join("io"),
            );
        }
        self.0
            .finished()
            .entry(std::thread::current().id())
            .or_default()
            .push((statement.summary, statement.rows_returned));
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

#[derive(Default)]
struct FinishedStatement {
    summary: String,
    rows_returned: u64,
}

impl Visit for FinishedStatement {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "rows_returned" {
            self.rows_returned = value;
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "summary" {
            value.clone_into(&mut self.summary);
        }
    }

    fn record_debug(&mut self, _: &Field, _: &dyn Debug) {}
}

/// Records what runs on the one connection of `pool` between `start` and `finish`.
pub(super) struct Recording {
    pool: SqlitePool,
    trace: SqlTrace,
    worker: ThreadId,
    commits: Arc<AtomicU64>,
    steps: Arc<AtomicU64>,
    /// Bytes the worker thread had read when the recording started.
    read_before: u64,
}

impl Recording {
    pub(super) async fn start(pool: &SqlitePool) -> Self {
        assert_eq!(
            pool.options().get_max_connections(),
            1,
            "a recording covers one connection, so the pool must not hold more"
        );
        let collector = RowCollector::shared();
        collector.active.fetch_add(1, Ordering::SeqCst);
        let worker = worker_thread(pool, collector).await;
        let trace = SqlTrace::start(pool).await;

        let commits = Arc::new(AtomicU64::new(0));
        let steps = Arc::new(AtomicU64::new(0));
        let mut connection = pool.acquire().await.expect("acquire recorded connection");
        sqlx::query("PRAGMA shrink_memory")
            .execute(&mut *connection)
            .await
            .expect("empty the page cache");
        {
            let mut handle = connection.lock_handle().await.expect("lock SQLite handle");
            let counted = Arc::clone(&commits);
            handle.set_commit_hook(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                // The vault pools signal every commit through this hook; keep doing so.
                ganbaru_vault::db::vault_commits().notify_one();
                true
            });
            let counted = Arc::clone(&steps);
            handle.set_progress_handler(STEP_INTERVAL, move || {
                counted.fetch_add(1, Ordering::SeqCst);
                true
            });
        }
        drop(connection);
        collector.finished().remove(&worker);
        let read_before = collector.bytes_read(worker);
        Self {
            read_before,
            pool: pool.clone(),
            trace,
            worker,
            commits,
            steps,
        }
    }

    /// Ends the recording and returns its counts with the text of every counted statement.
    pub(super) async fn finish(self) -> (Counts, Vec<String>) {
        let collector = RowCollector::shared();
        let mut connection = self
            .pool
            .acquire()
            .await
            .expect("acquire recorded connection for cleanup");
        {
            // The worker runs commands in order, so every statement event has been collected
            // once it hands over the handle.
            let mut handle = connection.lock_handle().await.expect("lock SQLite handle");
            handle.remove_progress_handler();
            handle.set_commit_hook(|| {
                ganbaru_vault::db::vault_commits().notify_one();
                true
            });
        }
        drop(connection);
        let database_bytes_read = collector.bytes_read(self.worker) - self.read_before;
        let trace = self.trace.finish().await;
        collector.active.fetch_sub(1, Ordering::SeqCst);
        let rows_fetched = collector
            .finished()
            .remove(&self.worker)
            .unwrap_or_default()
            .iter()
            .map(|(_, rows)| rows)
            .sum();
        let counts = Counts {
            statements: trace.statements.len() as u64,
            rows_fetched,
            write_transactions: self.commits.load(Ordering::SeqCst),
            vm_steps: self.steps.load(Ordering::SeqCst),
            database_bytes_read,
        };
        (counts, trace.statements)
    }
}

/// The worker thread of the pool's connection, found by the thread that reports a statement no
/// other connection runs.
async fn worker_thread(pool: &SqlitePool, collector: &RowCollector) -> ThreadId {
    static NEXT_MARKER: AtomicU64 = AtomicU64::new(0);
    let marker = format!(
        "SELECT '{MARKER_PREFIX}{}'",
        NEXT_MARKER.fetch_add(1, Ordering::SeqCst)
    );
    let mut connection = pool.acquire().await.expect("acquire marked connection");
    sqlx::query(sqlx::AssertSqlSafe(marker.clone()))
        .fetch_one(&mut *connection)
        .await
        .expect("run the marker statement");
    drop(connection.lock_handle().await.expect("lock SQLite handle"));
    drop(connection);
    collector
        .finished()
        .iter()
        .find(|(_, statements)| statements.iter().any(|(summary, _)| *summary == marker))
        .map(|(thread, _)| *thread)
        .expect("SQLx reports the marker statement on the connection's worker thread")
}

#[test]
fn a_recording_counts_rows_commits_statements_and_steps() {
    tauri::async_runtime::block_on(async {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("connect calibration database");
        sqlx::raw_sql("CREATE TABLE samples (id INTEGER PRIMARY KEY, value TEXT NOT NULL)")
            .execute(&pool)
            .await
            .expect("create samples");

        let recording = Recording::start(&pool).await;
        let mut write = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("begin write");
        for id in 0..100_i64 {
            sqlx::query("INSERT INTO samples (id, value) VALUES (?, 'sample')")
                .bind(id)
                .execute(&mut *write)
                .await
                .expect("insert sample");
        }
        write.commit().await.expect("commit write");
        let (written, _) = recording.finish().await;
        assert_eq!(written.statements, 100);
        assert_eq!(written.rows_fetched, 0);
        assert_eq!(written.write_transactions, 1);

        let recording = Recording::start(&pool).await;
        let rows: Vec<i64> = sqlx::query_scalar("SELECT id FROM samples ORDER BY id")
            .fetch_all(&pool)
            .await
            .expect("read samples");
        let (read, _) = recording.finish().await;
        assert_eq!(rows.len(), 100);
        assert_eq!(read.statements, 1);
        assert_eq!(read.rows_fetched, 100);
        assert_eq!(read.write_transactions, 0, "a read commits nothing");

        // A filter no index serves returns one row but still visits all of them.
        let recording = Recording::start(&pool).await;
        let matching: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM samples WHERE value || id = 'sample7'")
                .fetch_all(&pool)
                .await
                .expect("filter samples");
        let (filtered, _) = recording.finish().await;
        assert_eq!(matching, [7]);
        assert_eq!(filtered.rows_fetched, 1);
        assert!(
            filtered.vm_steps >= 100,
            "steps cover the discarded rows: {filtered:?}"
        );

        let recording = Recording::start(&pool).await;
        let read_transaction = pool.begin().await.expect("begin read");
        read_transaction.commit().await.expect("commit read");
        let (idle, _) = recording.finish().await;
        assert_eq!(idle.statements, 0);
        assert_eq!(idle.write_transactions, 0);

        let recording = Recording::start(&pool).await;
        let empty_write = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("begin empty write");
        empty_write.commit().await.expect("commit empty write");
        let (empty, _) = recording.finish().await;
        assert_eq!(
            empty.write_transactions, 1,
            "the write lock was taken and committed"
        );

        let recording = Recording::start(&pool).await;
        let mut abandoned = pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("begin abandoned write");
        sqlx::query("DELETE FROM samples")
            .execute(&mut *abandoned)
            .await
            .expect("delete samples");
        abandoned.rollback().await.expect("roll back");
        let (rolled_back, _) = recording.finish().await;
        assert_eq!(rolled_back.write_transactions, 0);
    });
}
