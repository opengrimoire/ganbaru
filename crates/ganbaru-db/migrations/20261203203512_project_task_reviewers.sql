-- Task reviewers: the people who review a task, shaped like task assignees. A task has any number
-- of reviewers, each a person id (`person:` plus the key digest).

CREATE TABLE project_task_reviewers (
  task_id TEXT NOT NULL REFERENCES project_tasks(id) ON DELETE CASCADE,
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> ''),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (task_id, person_id)
);
CREATE INDEX idx_project_task_reviewers_person ON project_task_reviewers(person_id, task_id);
CREATE UNIQUE INDEX idx_project_task_reviewers_sync_key ON project_task_reviewers(sync_key);

CREATE TRIGGER project_task_reviewers_sync_key_insert
BEFORE INSERT ON project_task_reviewers
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task reviewer sync key is required');
END;

CREATE TRIGGER project_task_reviewers_sync_key_update
BEFORE UPDATE OF sync_key ON project_task_reviewers
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task reviewer sync key is required');
END;

CREATE TRIGGER sync_values_project_task_reviewers_insert
BEFORE INSERT ON project_task_reviewers
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_task_reviewers_update
BEFORE UPDATE OF task_id, person_id, created_at ON project_task_reviewers
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_task_reviewers
BEFORE UPDATE OF sync_key, task_id, person_id ON project_task_reviewers
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_project_task_reviewers_insert
AFTER INSERT ON project_task_reviewers
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (117, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_reviewers_update
AFTER UPDATE ON project_task_reviewers
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 117, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.created_at IS NOT NEW.created_at COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 117, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_reviewers_delete
AFTER DELETE ON project_task_reviewers
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (117, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
