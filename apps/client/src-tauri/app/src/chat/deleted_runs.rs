//! Removes what deleted agent runs leave on this device.
//!
//! Deleting a conversation, locally or by sync, cascades away its runs. The provider thread a run
//! used outside private scratch, the thread's managed runtime directory, and the directory of a
//! deleted scratch generation belong to this device, so no cascade reaches them. Database triggers
//! queue each one in `chat_deleted_run_cleanup_jobs`, and the revocation drain removes them after
//! it stopped the orphaned runs that could still use them.

use super::{scratch, threads};
use crate::chat::context::AgentRuns;
use ganbaru_chat::repository::reads;
use ganbaru_chat_contracts::models::{
    ChatError, ChatErrorCode, ChatResult, ChatThreadId, ChatThreadShellRead,
};
use sqlx::SqlitePool;

const THREAD_TARGET: &str = "thread";
const SCRATCH_GENERATION_TARGET: &str = "scratch_generation";

/// Device state the cleanup removes.
pub(super) trait DeletedRunHost {
    /// Stops and deletes a thread together with its provider session.
    async fn delete_thread(&self, shell: &ChatThreadShellRead) -> ChatResult<()>;
    /// Removes the managed runtime directory of a deleted thread, if it has one.
    fn remove_thread_runtime(&self, thread_id: &ChatThreadId) -> ChatResult<()>;
    /// Removes the directory of a deleted scratch generation, if it has one.
    fn remove_scratch_generation(&self, scratch_generation_id: &str) -> ChatResult<()>;
}

/// [`DeletedRunHost`] over the running app.
pub(super) struct AppDeletedRunHost<'a> {
    pub(super) runs: &'a AgentRuns,
    pub(super) pool: &'a SqlitePool,
}

impl DeletedRunHost for AppDeletedRunHost<'_> {
    async fn delete_thread(&self, shell: &ChatThreadShellRead) -> ChatResult<()> {
        threads::delete_thread(self.runs, self.pool, shell, shell.revision).await
    }

    fn remove_thread_runtime(&self, thread_id: &ChatThreadId) -> ChatResult<()> {
        scratch::remove_conversation_runtime(self.runs.store(), thread_id)
    }

    fn remove_scratch_generation(&self, scratch_generation_id: &str) -> ChatResult<()> {
        scratch::remove_deleted_generation(self.runs.store(), scratch_generation_id)
    }
}

/// Runs every queued cleanup. A failed one is logged and stays queued without skipping the rest.
/// Returns whether any is left for a later pass.
pub(super) async fn clean_up_deleted_runs(host: &impl DeletedRunHost, pool: &SqlitePool) -> bool {
    let jobs: Vec<(String, String)> = match sqlx::query_as(
        "SELECT target_kind, target_id FROM chat_deleted_run_cleanup_jobs
         ORDER BY queued_at, target_kind, target_id",
    )
    .fetch_all(pool)
    .await
    {
        Ok(jobs) => jobs,
        Err(_) => {
            eprintln!("Chat could not read the cleanup of deleted runs");
            return true;
        }
    };
    let mut left = false;
    for (kind, id) in &jobs {
        if let Err(error) = clean_up(host, pool, kind, id).await {
            eprintln!(
                "Chat could not clean up after a deleted run: code {:?}",
                error.code
            );
            left = true;
        }
    }
    left
}

/// Removes one target unless something uses it again, then its job.
async fn clean_up(
    host: &impl DeletedRunHost,
    pool: &SqlitePool,
    kind: &str,
    id: &str,
) -> ChatResult<()> {
    match kind {
        THREAD_TARGET => clean_up_thread(host, pool, id).await?,
        SCRATCH_GENERATION_TARGET => {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM chat_scratch_generations WHERE id = ?)",
            )
            .bind(id)
            .fetch_one(pool)
            .await
            .map_err(persistence_error)?;
            if !exists {
                host.remove_scratch_generation(id)?;
            }
        }
        _ => {
            return Err(ChatError::new(
                ChatErrorCode::Persistence,
                "A deleted run cleanup has an unknown target",
                false,
            ));
        }
    }
    sqlx::query(
        "DELETE FROM chat_deleted_run_cleanup_jobs WHERE target_kind = ? AND target_id = ?",
    )
    .bind(kind)
    .bind(id)
    .execute(pool)
    .await
    .map_err(persistence_error)?;
    Ok(())
}

/// Deletes a thread no run uses any more, and its runtime directory. A thread of a scratch
/// generation stays, because it goes with the generation.
async fn clean_up_thread(
    host: &impl DeletedRunHost,
    pool: &SqlitePool,
    id: &str,
) -> ChatResult<()> {
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM chat_agent_runs WHERE provider_thread_id = ?)",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(persistence_error)?;
    if used {
        return Ok(());
    }
    let thread_id = ChatThreadId::new(id.to_string())
        .map_err(|_| persistence_error("a queued thread id is invalid"))?;
    match reads::read_thread_shell(pool, &thread_id).await {
        Ok(shell) if shell.scratch_generation_id.is_some() => return Ok(()),
        Ok(shell) => host.delete_thread(&shell).await?,
        Err(error) if error.code == ChatErrorCode::NotFound => {}
        Err(error) => return Err(error),
    }
    host.remove_thread_runtime(&thread_id)
}

fn persistence_error<T>(_error: T) -> ChatError {
    ChatError::new(
        ChatErrorCode::Persistence,
        "Chat could not clean up after deleted runs",
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::{DeletedRunHost, clean_up_deleted_runs};
    use crate::chat::revocation::tests::{delete_run_conversation, pool_with_folder_runs};
    use ganbaru_chat_contracts::models::{
        ChatError, ChatErrorCode, ChatResult, ChatThreadId, ChatThreadShellRead,
    };
    use sqlx::SqlitePool;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Records what the cleanup removed, and fails every removal while `failing` holds.
    struct RecordingHost {
        pool: SqlitePool,
        removed: Mutex<Vec<String>>,
        failing: AtomicBool,
    }

    impl RecordingHost {
        fn new(pool: &SqlitePool) -> Self {
            Self {
                pool: pool.clone(),
                removed: Mutex::default(),
                failing: AtomicBool::new(false),
            }
        }

        fn record(&self, removal: String) -> ChatResult<()> {
            if self.failing.load(Ordering::SeqCst) {
                return Err(ChatError::new(ChatErrorCode::Internal, "failing", true));
            }
            self.removed.lock().unwrap().push(removal);
            Ok(())
        }

        fn removed(&self) -> Vec<String> {
            std::mem::take(&mut *self.removed.lock().unwrap())
        }
    }

    impl DeletedRunHost for RecordingHost {
        async fn delete_thread(&self, shell: &ChatThreadShellRead) -> ChatResult<()> {
            self.record(format!("thread {}", shell.id.as_str()))?;
            sqlx::query("DELETE FROM chat_threads WHERE id = ?")
                .bind(shell.id.as_str())
                .execute(&self.pool)
                .await
                .unwrap();
            Ok(())
        }

        fn remove_thread_runtime(&self, thread_id: &ChatThreadId) -> ChatResult<()> {
            self.record(format!("runtime {}", thread_id.as_str()))
        }

        fn remove_scratch_generation(&self, scratch_generation_id: &str) -> ChatResult<()> {
            self.record(format!("scratch {scratch_generation_id}"))
        }
    }

    async fn queued(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM chat_deleted_run_cleanup_jobs")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_deleted_conversation_takes_the_threads_of_its_runs_with_it() {
        for applying in [false, true] {
            let pool = pool_with_folder_runs().await;
            let host = RecordingHost::new(&pool);
            assert!(!clean_up_deleted_runs(&host, &pool).await);
            assert!(host.removed().is_empty());

            delete_run_conversation(&pool, applying).await;
            assert!(!clean_up_deleted_runs(&host, &pool).await);

            assert_eq!(
                host.removed(),
                ["thread thread-1", "runtime thread-1"],
                "applying: {applying}"
            );
            assert_eq!(queued(&pool).await, 0);
        }
    }

    #[tokio::test]
    async fn a_thread_another_run_uses_stays() {
        let pool = pool_with_folder_runs().await;
        let host = RecordingHost::new(&pool);
        sqlx::query("DELETE FROM chat_agent_runs WHERE id = 'run:queued'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(queued(&pool).await, 1);

        assert!(!clean_up_deleted_runs(&host, &pool).await);

        assert!(host.removed().is_empty());
        assert_eq!(queued(&pool).await, 0);
    }

    #[tokio::test]
    async fn a_failed_cleanup_stays_queued_for_the_next_pass() {
        let pool = pool_with_folder_runs().await;
        let host = RecordingHost::new(&pool);
        delete_run_conversation(&pool, false).await;
        sqlx::query(
            "INSERT INTO chat_deleted_run_cleanup_jobs (target_kind, target_id, queued_at)
             VALUES ('scratch_generation', 'generation:gone', '2026-10-20T12:00:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();

        host.failing.store(true, Ordering::SeqCst);
        assert!(clean_up_deleted_runs(&host, &pool).await);
        assert_eq!(queued(&pool).await, 2);

        host.failing.store(false, Ordering::SeqCst);
        assert!(!clean_up_deleted_runs(&host, &pool).await);
        assert_eq!(
            host.removed(),
            [
                "scratch generation:gone",
                "thread thread-1",
                "runtime thread-1"
            ]
        );
        assert_eq!(queued(&pool).await, 0);
    }
}
