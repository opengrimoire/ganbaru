-- Task people: assignees and reviewers become one relation keyed by task, role, and person, so a
-- later role needs only a new `role` value. The rows of both tables move over with placeholder
-- sync keys, which the Projects conversion pass rekeys at vault open. The relation keeps sync id
-- 115 and id 117 retires; the sync bookkeeping of both ids is cleared so the rows are captured
-- again under their new keys.

CREATE TABLE project_task_people (
  task_id TEXT NOT NULL REFERENCES project_tasks(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('assignee', 'reviewer')),
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> ''),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (task_id, role, person_id)
);
CREATE INDEX idx_project_task_people_person ON project_task_people(person_id, task_id);
CREATE UNIQUE INDEX idx_project_task_people_sync_key ON project_task_people(sync_key);

CREATE TRIGGER project_task_people_sync_key_insert
BEFORE INSERT ON project_task_people
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task person sync key is required');
END;

CREATE TRIGGER project_task_people_sync_key_update
BEFORE UPDATE OF sync_key ON project_task_people
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task person sync key is required');
END;

INSERT INTO project_task_people (task_id, role, person_id, created_at, sync_key)
SELECT task_id, 'assignee', person_id, created_at, 'pending:assignee:' || rowid
FROM project_task_assignees;

INSERT INTO project_task_people (task_id, role, person_id, created_at, sync_key)
SELECT task_id, 'reviewer', person_id, created_at, 'pending:reviewer:' || rowid
FROM project_task_reviewers;

DROP TABLE project_task_assignees;
DROP TABLE project_task_reviewers;

DELETE FROM sync_baseline_verdicts WHERE table_id IN (115, 117);
DELETE FROM sync_capture WHERE table_id IN (115, 117);
DELETE FROM sync_contested_classes WHERE table_id IN (115, 117);
DELETE FROM sync_denied_edits WHERE table_id IN (115, 117);
DELETE FROM sync_displaced_versions WHERE table_id IN (115, 117);
DELETE FROM sync_key_collisions WHERE table_id IN (115, 117);
DELETE FROM sync_late_changes WHERE table_id IN (115, 117);
DELETE FROM sync_refused_rows WHERE table_id IN (115, 117);
DELETE FROM sync_register_versions WHERE table_id IN (115, 117);
DELETE FROM sync_restated_groups WHERE table_id IN (115, 117);
DELETE FROM sync_row_creations WHERE table_id IN (115, 117);
DELETE FROM sync_stale_rows WHERE table_id IN (115, 117);
DELETE FROM sync_tombstones WHERE table_id IN (115, 117);
DELETE FROM sync_unique_classes WHERE table_id IN (115, 117);
DELETE FROM sync_version_assets WHERE table_id IN (115, 117);
DELETE FROM sync_version_refs WHERE table_id IN (115, 117);
DELETE FROM sync_seeded_tables WHERE table_id IN (115, 117);
DELETE FROM sync_rows WHERE table_id IN (115, 117);

CREATE TRIGGER sync_values_project_task_people_insert
BEFORE INSERT ON project_task_people
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.role) = 'text' AND instr(CAST(NEW.role AS BLOB), x'00') = 0 AND length(NEW.role) <= 32 AND length(CAST(NEW.role AS BLOB)) <= 262144)
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_task_people_update
BEFORE UPDATE OF task_id, role, person_id, created_at ON project_task_people
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.role) = 'text' AND instr(CAST(NEW.role AS BLOB), x'00') = 0 AND length(NEW.role) <= 32 AND length(CAST(NEW.role AS BLOB)) <= 262144)
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_task_people
BEFORE UPDATE OF sync_key, task_id, role, person_id ON project_task_people
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.role IS NOT NEW.role COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_project_task_people_insert
AFTER INSERT ON project_task_people
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (115, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_people_update
AFTER UPDATE ON project_task_people
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 115, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.created_at IS NOT NEW.created_at COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 115, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_people_delete
AFTER DELETE ON project_task_people
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (115, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
