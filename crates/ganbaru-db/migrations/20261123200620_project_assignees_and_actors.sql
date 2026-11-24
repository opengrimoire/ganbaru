-- Task assignees and acting people. A task has any number of assignees, each a person id (`person:`
-- plus the key digest). Task change events record the person who acted, and a person custom field
-- value holds a person id; free text that a person field held before stays in `text_value` and is
-- shown as a plain label, so a value holds at most one of its five kinds. Columns added here are
-- nullable: an event without an actor predates people, and a value without a person id is text.
--
-- The replication guards and capture triggers of the changed tables are recreated because they
-- name the columns of each table.

CREATE TABLE project_task_assignees (
  task_id TEXT NOT NULL REFERENCES project_tasks(id) ON DELETE CASCADE,
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> ''),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (task_id, person_id)
);
CREATE INDEX idx_project_task_assignees_person ON project_task_assignees(person_id, task_id);
CREATE UNIQUE INDEX idx_project_task_assignees_sync_key ON project_task_assignees(sync_key);

CREATE TRIGGER project_task_assignees_sync_key_insert
BEFORE INSERT ON project_task_assignees
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task assignee sync key is required');
END;

CREATE TRIGGER project_task_assignees_sync_key_update
BEFORE UPDATE OF sync_key ON project_task_assignees
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project task assignee sync key is required');
END;

ALTER TABLE project_task_change_events ADD COLUMN actor_person_id TEXT
  CHECK (actor_person_id IS NULL OR (length(actor_person_id) = 39 AND substr(actor_person_id, 1, 7) = 'person:'));

ALTER TABLE project_custom_field_values ADD COLUMN person_id TEXT
  CHECK (
      person_id IS NULL
      OR (
          length(person_id) = 39
          AND substr(person_id, 1, 7) = 'person:'
          AND text_value IS NULL
          AND number_value IS NULL
          AND date_value IS NULL
          AND checkbox_value IS NULL
      )
  );

DROP TRIGGER sync_values_project_task_change_events_insert;
DROP TRIGGER sync_values_project_task_change_events_update;
DROP TRIGGER sync_immutable_project_task_change_events;
DROP TRIGGER sync_values_project_custom_field_values_insert;
DROP TRIGGER sync_values_project_custom_field_values_update;
DROP TRIGGER sync_immutable_project_custom_field_values;
DROP TRIGGER sync_capture_project_custom_field_values_update;

CREATE TRIGGER sync_values_project_custom_field_values_insert
BEFORE INSERT ON project_custom_field_values
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.field_id IS NULL OR (typeof(NEW.field_id) = 'text' AND instr(CAST(NEW.field_id AS BLOB), x'00') = 0 AND trim(NEW.field_id) <> '' AND length(CAST(NEW.field_id AS BLOB)) <= 128))
    AND (NEW.text_value IS NULL OR (typeof(NEW.text_value) = 'text' AND instr(CAST(NEW.text_value AS BLOB), x'00') = 0 AND length(NEW.text_value) <= 65536 AND length(CAST(NEW.text_value AS BLOB)) <= 262144))
    AND (NEW.number_value IS NULL OR (typeof(NEW.number_value) = 'integer' AND NEW.number_value BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.date_value IS NULL OR (typeof(NEW.date_value) = 'text' AND instr(CAST(NEW.date_value AS BLOB), x'00') = 0 AND length(NEW.date_value) <= 32 AND length(CAST(NEW.date_value AS BLOB)) <= 262144))
    AND (NEW.checkbox_value IS NULL OR (typeof(NEW.checkbox_value) = 'integer' AND NEW.checkbox_value BETWEEN 0 AND 1))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_custom_field_values_update
BEFORE UPDATE OF task_id, field_id, text_value, number_value, date_value, checkbox_value, person_id, updated_at ON project_custom_field_values
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.field_id IS NULL OR (typeof(NEW.field_id) = 'text' AND instr(CAST(NEW.field_id AS BLOB), x'00') = 0 AND trim(NEW.field_id) <> '' AND length(CAST(NEW.field_id AS BLOB)) <= 128))
    AND (NEW.text_value IS NULL OR (typeof(NEW.text_value) = 'text' AND instr(CAST(NEW.text_value AS BLOB), x'00') = 0 AND length(NEW.text_value) <= 65536 AND length(CAST(NEW.text_value AS BLOB)) <= 262144))
    AND (NEW.number_value IS NULL OR (typeof(NEW.number_value) = 'integer' AND NEW.number_value BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.date_value IS NULL OR (typeof(NEW.date_value) = 'text' AND instr(CAST(NEW.date_value AS BLOB), x'00') = 0 AND length(NEW.date_value) <= 32 AND length(CAST(NEW.date_value AS BLOB)) <= 262144))
    AND (NEW.checkbox_value IS NULL OR (typeof(NEW.checkbox_value) = 'integer' AND NEW.checkbox_value BETWEEN 0 AND 1))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_custom_field_values
BEFORE UPDATE OF sync_key, task_id, field_id ON project_custom_field_values
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.field_id IS NOT NEW.field_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_project_custom_field_values_update
AFTER UPDATE ON project_custom_field_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 110, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.text_value IS NOT NEW.text_value COLLATE BINARY OR OLD.number_value IS NOT NEW.number_value OR OLD.date_value IS NOT NEW.date_value COLLATE BINARY OR OLD.checkbox_value IS NOT NEW.checkbox_value OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 4 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 110, NEW.sync_key, 15, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;


CREATE TRIGGER sync_values_project_task_change_events_insert
BEFORE INSERT ON project_task_change_events
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.event_type) = 'text' AND instr(CAST(NEW.event_type AS BLOB), x'00') = 0 AND length(NEW.event_type) <= 32 AND length(CAST(NEW.event_type AS BLOB)) <= 262144)
    AND (NEW.field_name IS NULL OR (typeof(NEW.field_name) = 'text' AND instr(CAST(NEW.field_name AS BLOB), x'00') = 0 AND length(NEW.field_name) <= 32 AND length(CAST(NEW.field_name AS BLOB)) <= 262144))
    AND (NEW.old_value IS NULL OR (typeof(NEW.old_value) = 'text' AND instr(CAST(NEW.old_value AS BLOB), x'00') = 0 AND length(NEW.old_value) <= 65536 AND length(CAST(NEW.old_value AS BLOB)) <= 262144))
    AND (NEW.new_value IS NULL OR (typeof(NEW.new_value) = 'text' AND instr(CAST(NEW.new_value AS BLOB), x'00') = 0 AND length(NEW.new_value) <= 65536 AND length(CAST(NEW.new_value AS BLOB)) <= 262144))
    AND (NEW.reason IS NULL OR (typeof(NEW.reason) = 'text' AND instr(CAST(NEW.reason AS BLOB), x'00') = 0 AND length(NEW.reason) <= 65536 AND length(CAST(NEW.reason AS BLOB)) <= 262144))
    AND (NEW.actor_person_id IS NULL OR (typeof(NEW.actor_person_id) = 'text' AND instr(CAST(NEW.actor_person_id AS BLOB), x'00') = 0 AND length(NEW.actor_person_id) <= 128 AND length(CAST(NEW.actor_person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.occurred_at) = 'text' AND instr(CAST(NEW.occurred_at AS BLOB), x'00') = 0 AND trim(NEW.occurred_at) <> '' AND length(CAST(NEW.occurred_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_task_change_events_update
BEFORE UPDATE OF task_id, event_type, field_name, old_value, new_value, reason, actor_person_id, occurred_at ON project_task_change_events
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (typeof(NEW.event_type) = 'text' AND instr(CAST(NEW.event_type AS BLOB), x'00') = 0 AND length(NEW.event_type) <= 32 AND length(CAST(NEW.event_type AS BLOB)) <= 262144)
    AND (NEW.field_name IS NULL OR (typeof(NEW.field_name) = 'text' AND instr(CAST(NEW.field_name AS BLOB), x'00') = 0 AND length(NEW.field_name) <= 32 AND length(CAST(NEW.field_name AS BLOB)) <= 262144))
    AND (NEW.old_value IS NULL OR (typeof(NEW.old_value) = 'text' AND instr(CAST(NEW.old_value AS BLOB), x'00') = 0 AND length(NEW.old_value) <= 65536 AND length(CAST(NEW.old_value AS BLOB)) <= 262144))
    AND (NEW.new_value IS NULL OR (typeof(NEW.new_value) = 'text' AND instr(CAST(NEW.new_value AS BLOB), x'00') = 0 AND length(NEW.new_value) <= 65536 AND length(CAST(NEW.new_value AS BLOB)) <= 262144))
    AND (NEW.reason IS NULL OR (typeof(NEW.reason) = 'text' AND instr(CAST(NEW.reason AS BLOB), x'00') = 0 AND length(NEW.reason) <= 65536 AND length(CAST(NEW.reason AS BLOB)) <= 262144))
    AND (NEW.actor_person_id IS NULL OR (typeof(NEW.actor_person_id) = 'text' AND instr(CAST(NEW.actor_person_id AS BLOB), x'00') = 0 AND length(NEW.actor_person_id) <= 128 AND length(CAST(NEW.actor_person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.occurred_at) = 'text' AND instr(CAST(NEW.occurred_at AS BLOB), x'00') = 0 AND trim(NEW.occurred_at) <> '' AND length(CAST(NEW.occurred_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_task_change_events
BEFORE UPDATE OF id, task_id, event_type, field_name, old_value, new_value, reason, actor_person_id, occurred_at ON project_task_change_events
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.event_type IS NOT NEW.event_type COLLATE BINARY OR OLD.field_name IS NOT NEW.field_name COLLATE BINARY OR OLD.old_value IS NOT NEW.old_value COLLATE BINARY OR OLD.new_value IS NOT NEW.new_value COLLATE BINARY OR OLD.reason IS NOT NEW.reason COLLATE BINARY OR OLD.actor_person_id IS NOT NEW.actor_person_id COLLATE BINARY OR OLD.occurred_at IS NOT NEW.occurred_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;


CREATE TRIGGER sync_values_project_task_assignees_insert
BEFORE INSERT ON project_task_assignees
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_task_assignees_update
BEFORE UPDATE OF task_id, person_id, created_at ON project_task_assignees
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_task_assignees
BEFORE UPDATE OF sync_key, task_id, person_id ON project_task_assignees
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_project_task_assignees_insert
AFTER INSERT ON project_task_assignees
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (115, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_assignees_update
AFTER UPDATE ON project_task_assignees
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

CREATE TRIGGER sync_capture_project_task_assignees_delete
AFTER DELETE ON project_task_assignees
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (115, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

