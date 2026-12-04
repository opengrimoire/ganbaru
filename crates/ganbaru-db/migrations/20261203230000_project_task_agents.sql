-- Task people name Chat agents as well as people. A task person row names its participant by id:
-- a person id, or the participant id of a named, built-in line, catalog, or published agent, the
-- id's form alone telling a person from an agent. Existing rows keep their sync keys, which are
-- derived from the task, role, and participant id. A person custom field entry gains an agent id
-- beside the person id and the outside name. The replication guards that name the changed columns
-- are recreated, and the sync bookkeeping of both tables is cleared so every row is captured again
-- in the new shape.

CREATE TABLE project_task_people_next (
  task_id TEXT NOT NULL REFERENCES project_tasks(id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('assignee', 'reviewer')),
  participant_id TEXT NOT NULL CHECK (
    (length(participant_id) = 39 AND substr(participant_id, 1, 7) = 'person:')
    OR (length(participant_id) = 38 AND substr(participant_id, 1, 6) = 'agent:'
      AND substr(participant_id, 7) NOT GLOB '*[^0-9a-f]*')
    OR (length(participant_id) = 44 AND substr(participant_id, 1, 12) = 'agent-model:'
      AND substr(participant_id, 13) NOT GLOB '*[^0-9a-f]*')
    OR (length(participant_id) = 46 AND substr(participant_id, 1, 14) = 'agent-catalog:'
      AND substr(participant_id, 15) NOT GLOB '*[^0-9a-f]*')
    OR (length(participant_id) = 74 AND substr(participant_id, 1, 9) = 'agent-of:'
      AND substr(participant_id, 42, 1) = ':' AND substr(participant_id, 43) NOT GLOB '*[^0-9a-f]*')
  ),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> ''),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (task_id, role, participant_id)
);

INSERT INTO project_task_people_next (task_id, role, participant_id, created_at, sync_key)
SELECT task_id, role, person_id, created_at, sync_key
FROM project_task_people;

DROP TABLE project_task_people;
ALTER TABLE project_task_people_next RENAME TO project_task_people;

CREATE INDEX idx_project_task_people_participant ON project_task_people(participant_id, task_id);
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

CREATE TRIGGER sync_values_project_task_people_insert
BEFORE INSERT ON project_task_people
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.role) = 'text' AND instr(CAST(NEW.role AS BLOB), x'00') = 0 AND length(NEW.role) <= 32 AND length(CAST(NEW.role AS BLOB)) <= 262144)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_task_people_update
BEFORE UPDATE OF task_id, role, participant_id, created_at ON project_task_people
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.role) = 'text' AND instr(CAST(NEW.role AS BLOB), x'00') = 0 AND length(NEW.role) <= 32 AND length(CAST(NEW.role AS BLOB)) <= 262144)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_task_people
BEFORE UPDATE OF sync_key, task_id, role, participant_id ON project_task_people
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.role IS NOT NEW.role COLLATE BINARY OR OLD.participant_id IS NOT NEW.participant_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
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

-- Like person_id beside it, agent_id takes its shape from the Projects domain and the sync
-- validation of person field entries, since the generic owned-row codec carries any text.
ALTER TABLE project_custom_field_person_values ADD COLUMN agent_id TEXT;

DROP TRIGGER sync_values_project_custom_field_person_values_insert;
DROP TRIGGER sync_values_project_custom_field_person_values_update;

CREATE TRIGGER sync_values_project_custom_field_person_values_insert
BEFORE INSERT ON project_custom_field_person_values
WHEN ((NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (NEW.agent_id IS NULL OR (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 128 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144))
    AND (NEW.name IS NULL OR (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 200 AND length(CAST(NEW.name AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_custom_field_person_values_update
BEFORE UPDATE OF person_id, agent_id, name ON project_custom_field_person_values
WHEN ((NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (NEW.agent_id IS NULL OR (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 128 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144))
    AND (NEW.name IS NULL OR (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 200 AND length(CAST(NEW.name AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

DELETE FROM sync_baseline_verdicts WHERE table_id IN (110, 115);
DELETE FROM sync_capture WHERE table_id IN (110, 115);
DELETE FROM sync_contested_classes WHERE table_id IN (110, 115);
DELETE FROM sync_denied_edits WHERE table_id IN (110, 115);
DELETE FROM sync_displaced_versions WHERE table_id IN (110, 115);
DELETE FROM sync_key_collisions WHERE table_id IN (110, 115);
DELETE FROM sync_late_changes WHERE table_id IN (110, 115);
DELETE FROM sync_refused_rows WHERE table_id IN (110, 115);
DELETE FROM sync_register_versions WHERE table_id IN (110, 115);
DELETE FROM sync_restated_groups WHERE table_id IN (110, 115);
DELETE FROM sync_row_creations WHERE table_id IN (110, 115);
DELETE FROM sync_stale_rows WHERE table_id IN (110, 115);
DELETE FROM sync_tombstones WHERE table_id IN (110, 115);
DELETE FROM sync_unique_classes WHERE table_id IN (110, 115);
DELETE FROM sync_version_assets WHERE table_id IN (110, 115);
DELETE FROM sync_version_refs WHERE table_id IN (110, 115);
DELETE FROM sync_seeded_tables WHERE table_id IN (110, 115);
DELETE FROM sync_rows WHERE table_id IN (110, 115);
