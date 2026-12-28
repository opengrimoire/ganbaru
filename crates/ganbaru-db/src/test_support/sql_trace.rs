//! Records the statements that run on a one-connection pool, for tests that bound their number.

#![allow(
    unsafe_code,
    reason = "Retained unsafe boundary; see docs/data/security/unsafe-rust.md."
)]

use sqlx::{SqliteConnection, SqlitePool};
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

const SQLITE_OK: c_int = 0;
const SQLITE_TRACE_STMT: c_uint = 0x01;

// SAFETY: This declaration matches SQLite's public C ABI. SQLx links the same
// SQLite library, and callers below pass the locked connection's native handle.
unsafe extern "C" {
    fn sqlite3_trace_v2(
        database: *mut c_void,
        mask: c_uint,
        callback: Option<
            unsafe extern "C" fn(c_uint, *mut c_void, *mut c_void, *mut c_void) -> c_int,
        >,
        context: *mut c_void,
    ) -> c_int;
}

/// How many traced statements read and how many wrote.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct SqlStatementCounts {
    pub reads: usize,
    pub writes: usize,
}

/// What one trace recorded.
#[derive(Debug, Default)]
pub struct SqlTraceState {
    pub counts: SqlStatementCounts,
    /// The text of each statement, in the order they ran.
    pub statements: Vec<String>,
}

/// Test-only async owner for the SQLite trace registration. Callers must use
/// `finish` before dropping it. Cancellation intentionally leaves the raw Arc
/// reference live because SQLite may still hold the callback context; leaking in
/// that exceptional test path is safer than reclaiming a potentially live pointer.
///
/// The pool must hold at most one connection, so the connection that installs the
/// trace is the one every traced statement runs on.
pub struct SqlTrace {
    pool: SqlitePool,
    state: Arc<Mutex<SqlTraceState>>,
    context: *const Mutex<SqlTraceState>,
}

impl SqlTrace {
    /// Starts recording every statement that runs on `pool`.
    pub async fn start(pool: &SqlitePool) -> Self {
        let state = Arc::new(Mutex::new(SqlTraceState::default()));
        let context = Arc::into_raw(Arc::clone(&state));
        let mut connection = pool.acquire().await.expect("acquire trace connection");
        install_trace(
            &mut connection,
            Some(sql_trace_callback),
            context.cast_mut().cast(),
        )
        .await;
        drop(connection);
        Self {
            pool: pool.clone(),
            state,
            context,
        }
    }

    /// Stops recording and returns what ran.
    pub async fn finish(self) -> SqlTraceState {
        let mut connection = self
            .pool
            .acquire()
            .await
            .expect("acquire trace connection for cleanup");
        install_trace(&mut connection, None, std::ptr::null_mut()).await;
        drop(connection);

        // SAFETY: `context` came from `Arc::into_raw` in `start`. This fixture's
        // pool has one connection, SQLite invokes trace callbacks synchronously,
        // and tracing was disabled while that connection was locked. No callback
        // can still borrow the context, so this balances the raw strong reference.
        unsafe {
            drop(Arc::from_raw(self.context));
        }
        Arc::try_unwrap(self.state)
            .expect("trace counter should have one owner")
            .into_inner()
            .expect("trace counter lock should not be poisoned")
    }
}

async fn install_trace(
    connection: &mut SqliteConnection,
    callback: Option<unsafe extern "C" fn(c_uint, *mut c_void, *mut c_void, *mut c_void) -> c_int>,
    context: *mut c_void,
) {
    let mut handle = connection.lock_handle().await.expect("lock SQLite handle");
    // SAFETY: SQLx has locked the connection's live native handle for this call.
    // When installing, `context` is backed by a raw Arc strong reference retained
    // by `SqlTrace`; when removing, both callback and context are null. SQLite
    // copies those two values but neither retains the database pointer itself.
    let result = unsafe {
        sqlite3_trace_v2(
            handle.as_raw_handle().as_ptr().cast(),
            if callback.is_some() {
                SQLITE_TRACE_STMT
            } else {
                0
            },
            callback,
            context,
        )
    };
    assert_eq!(result, SQLITE_OK, "install SQLite statement trace");
}

fn run_sql_trace_callback_body(callback: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(callback)) {
        // A panic payload can have a destructor that also panics. This callback
        // is test-only and panic is already exceptional, so leak the payload
        // instead of risking a second unwind across SQLite's C ABI.
        std::mem::forget(payload);
    }
}

// SAFETY: SQLite invokes this function only for the installed trace mask and
// supplies callback-duration pointers. The body checks nullable inputs and catches
// Rust panics so no unwind can cross the C ABI boundary.
unsafe extern "C" fn sql_trace_callback(
    event: c_uint,
    context: *mut c_void,
    statement: *mut c_void,
    sql: *mut c_void,
) -> c_int {
    if event != SQLITE_TRACE_STMT || context.is_null() || statement.is_null() || sql.is_null() {
        return SQLITE_OK;
    }
    run_sql_trace_callback_body(|| {
        // SAFETY: For SQLITE_TRACE_STMT, SQLite supplies the original SQL as a
        // NUL-terminated string that remains valid for this callback invocation.
        let sql = unsafe { CStr::from_ptr(sql.cast::<c_char>()) }.to_string_lossy();
        let Some(kind) = statement_kind(&sql) else {
            return;
        };
        // SAFETY: `context` is the pointer created by `Arc::into_raw` in
        // `SqlTrace::start`. That strong reference is retained until tracing is
        // disabled, so the allocation remains live throughout this callback.
        let state = unsafe { &*context.cast::<Mutex<SqlTraceState>>() };
        let Ok(mut state) = state.lock() else {
            return;
        };
        state.statements.push(sql.into_owned());
        match kind {
            StatementKind::Read => state.counts.reads += 1,
            StatementKind::Write => state.counts.writes += 1,
        }
    });
    SQLITE_OK
}

#[derive(Clone, Copy)]
enum StatementKind {
    Read,
    Write,
}

fn statement_kind(sql: &str) -> Option<StatementKind> {
    let first_word = sql
        .trim_start()
        .split_ascii_whitespace()
        .next()?
        .to_ascii_uppercase();
    match first_word.as_str() {
        "SELECT" | "WITH" | "EXPLAIN" => Some(StatementKind::Read),
        "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "CREATE" | "DROP" | "ALTER" => {
            Some(StatementKind::Write)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_trace_callback_rejects_invalid_inputs_and_poisoned_state() {
        let mut marker = ();
        let marker_pointer = (&mut marker as *mut ()).cast::<c_void>();
        // SAFETY: Each call has an invalid event or a null required pointer, so the
        // callback returns before borrowing any supplied address.
        unsafe {
            assert_eq!(
                sql_trace_callback(0, marker_pointer, marker_pointer, marker_pointer),
                SQLITE_OK
            );
            assert_eq!(
                sql_trace_callback(
                    SQLITE_TRACE_STMT,
                    std::ptr::null_mut(),
                    marker_pointer,
                    marker_pointer,
                ),
                SQLITE_OK
            );
            assert_eq!(
                sql_trace_callback(
                    SQLITE_TRACE_STMT,
                    marker_pointer,
                    std::ptr::null_mut(),
                    marker_pointer,
                ),
                SQLITE_OK
            );
            assert_eq!(
                sql_trace_callback(
                    SQLITE_TRACE_STMT,
                    marker_pointer,
                    marker_pointer,
                    std::ptr::null_mut(),
                ),
                SQLITE_OK
            );
        }

        let state = Arc::new(Mutex::new(SqlTraceState::default()));
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = state.lock().expect("fixture state should lock once");
            panic!("poison trace state fixture");
        }));
        let context = Arc::into_raw(Arc::clone(&state));
        let sql = std::ffi::CString::new("SELECT 1").expect("fixture SQL should be valid");
        // SAFETY: `context` is backed by a retained raw Arc reference, `marker_pointer`
        // is non-null but never dereferenced, and `sql` is a live NUL-terminated string.
        // The callback is synchronous and returns without panicking on the poisoned lock.
        unsafe {
            assert_eq!(
                sql_trace_callback(
                    SQLITE_TRACE_STMT,
                    context.cast_mut().cast(),
                    marker_pointer,
                    sql.as_ptr().cast_mut().cast(),
                ),
                SQLITE_OK
            );
            drop(Arc::from_raw(context));
        }
        assert!(state.lock().is_err());
    }

    #[test]
    fn sql_trace_callback_barrier_forgets_panicking_payloads() {
        struct PanicOnDrop(Arc<std::sync::atomic::AtomicBool>);

        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
                panic!("panic payload drop fixture");
            }
        }

        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let payload = PanicOnDrop(Arc::clone(&dropped));
        run_sql_trace_callback_body(|| std::panic::panic_any(payload));
        assert!(!dropped.load(std::sync::atomic::Ordering::SeqCst));
    }
}
