-- What deleted agent runs leave on this device: the provider thread a run used in a working folder,
-- which no conversation row owns, and the private scratch directory of a deleted generation. The
-- deletes arrive by cascade, locally or from another device, so the triggers record them also while
-- remote operations apply, and cleanup checks again that nothing uses the target before removing it.
CREATE TABLE chat_deleted_run_cleanup_jobs (
  target_kind TEXT NOT NULL CHECK (target_kind IN ('thread', 'scratch_generation')),
  target_id TEXT NOT NULL CHECK (length(target_id) BETWEEN 1 AND 1024),
  queued_at TEXT NOT NULL CHECK (length(queued_at) >= 20),
  PRIMARY KEY (target_kind, target_id)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER chat_agent_runs_deleted_cleanup
AFTER DELETE ON chat_agent_runs
WHEN OLD.provider_thread_id IS NOT NULL
BEGIN
    INSERT INTO chat_deleted_run_cleanup_jobs (target_kind, target_id, queued_at)
    VALUES ('thread', OLD.provider_thread_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (target_kind, target_id) DO NOTHING;
END;

CREATE TRIGGER chat_scratch_generations_deleted_cleanup
AFTER DELETE ON chat_scratch_generations
BEGIN
    INSERT INTO chat_deleted_run_cleanup_jobs (target_kind, target_id, queued_at)
    VALUES ('scratch_generation', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (target_kind, target_id) DO NOTHING;
END;
