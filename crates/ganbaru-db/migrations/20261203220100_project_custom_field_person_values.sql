-- Person custom fields hold several entries: each is a project member, by person id, or an outside
-- name. Entries are rows owned by their value, in order, like selected options, and like them carry
-- no checks across columns, because replication writes a value's entries at once; the commands and
-- the replication adapter accept only an entry with exactly one of a well-formed person id or a
-- non-blank name. Each existing person value becomes one entry, its person id or its text label,
-- and the value row keeps no person data. The value table's replication guards and capture
-- triggers name its columns, so they are recreated around the column drop, and its sync
-- bookkeeping is cleared so every value is captured again in the new shape.

CREATE TABLE project_custom_field_person_values (
  value_key TEXT NOT NULL REFERENCES project_custom_field_values(sync_key) ON UPDATE CASCADE ON DELETE CASCADE,
  ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
  person_id TEXT,
  name TEXT,
  PRIMARY KEY (value_key, ordinal)
);

DROP TRIGGER sync_values_project_custom_field_values_insert;
DROP TRIGGER sync_values_project_custom_field_values_update;
DROP TRIGGER sync_immutable_project_custom_field_values;
DROP TRIGGER sync_capture_project_custom_field_values_insert;
DROP TRIGGER sync_capture_project_custom_field_values_update;
DROP TRIGGER sync_capture_project_custom_field_values_delete;

INSERT INTO project_custom_field_person_values (value_key, ordinal, person_id, name)
SELECT value.sync_key, 0, value.person_id,
       CASE WHEN value.person_id IS NULL THEN substr(trim(value.text_value), 1, 200) END
FROM project_custom_field_values AS value
JOIN project_custom_fields AS field ON field.id = value.field_id
WHERE field.field_type = 'person'
  AND (value.person_id IS NOT NULL OR trim(COALESCE(value.text_value, '')) <> '');

DELETE FROM project_custom_field_values
WHERE field_id IN (SELECT id FROM project_custom_fields WHERE field_type = 'person')
  AND NOT EXISTS (
    SELECT 1 FROM project_custom_field_person_values AS entry
    WHERE entry.value_key = project_custom_field_values.sync_key
  );

UPDATE project_custom_field_values
SET text_value = NULL, number_value = NULL, date_value = NULL, checkbox_value = NULL
WHERE field_id IN (SELECT id FROM project_custom_fields WHERE field_type = 'person');

ALTER TABLE project_custom_field_values DROP COLUMN person_id;

CREATE TRIGGER sync_values_project_custom_field_values_insert
BEFORE INSERT ON project_custom_field_values
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.field_id IS NULL OR (typeof(NEW.field_id) = 'text' AND instr(CAST(NEW.field_id AS BLOB), x'00') = 0 AND trim(NEW.field_id) <> '' AND length(CAST(NEW.field_id AS BLOB)) <= 128))
    AND (NEW.text_value IS NULL OR (typeof(NEW.text_value) = 'text' AND instr(CAST(NEW.text_value AS BLOB), x'00') = 0 AND length(NEW.text_value) <= 65536 AND length(CAST(NEW.text_value AS BLOB)) <= 262144))
    AND (NEW.number_value IS NULL OR (typeof(NEW.number_value) = 'integer' AND NEW.number_value BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.date_value IS NULL OR (typeof(NEW.date_value) = 'text' AND instr(CAST(NEW.date_value AS BLOB), x'00') = 0 AND length(NEW.date_value) <= 32 AND length(CAST(NEW.date_value AS BLOB)) <= 262144))
    AND (NEW.checkbox_value IS NULL OR (typeof(NEW.checkbox_value) = 'integer' AND NEW.checkbox_value BETWEEN 0 AND 1))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_custom_field_values_update
BEFORE UPDATE OF task_id, field_id, text_value, number_value, date_value, checkbox_value, updated_at ON project_custom_field_values
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.field_id IS NULL OR (typeof(NEW.field_id) = 'text' AND instr(CAST(NEW.field_id AS BLOB), x'00') = 0 AND trim(NEW.field_id) <> '' AND length(CAST(NEW.field_id AS BLOB)) <= 128))
    AND (NEW.text_value IS NULL OR (typeof(NEW.text_value) = 'text' AND instr(CAST(NEW.text_value AS BLOB), x'00') = 0 AND length(NEW.text_value) <= 65536 AND length(CAST(NEW.text_value AS BLOB)) <= 262144))
    AND (NEW.number_value IS NULL OR (typeof(NEW.number_value) = 'integer' AND NEW.number_value BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.date_value IS NULL OR (typeof(NEW.date_value) = 'text' AND instr(CAST(NEW.date_value AS BLOB), x'00') = 0 AND length(NEW.date_value) <= 32 AND length(CAST(NEW.date_value AS BLOB)) <= 262144))
    AND (NEW.checkbox_value IS NULL OR (typeof(NEW.checkbox_value) = 'integer' AND NEW.checkbox_value BETWEEN 0 AND 1))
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

CREATE TRIGGER sync_capture_project_custom_field_values_insert
AFTER INSERT ON project_custom_field_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (110, NEW.sync_key, 15, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_custom_field_values_update
AFTER UPDATE ON project_custom_field_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 110, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.text_value IS NOT NEW.text_value COLLATE BINARY OR OLD.number_value IS NOT NEW.number_value OR OLD.date_value IS NOT NEW.date_value COLLATE BINARY OR OLD.checkbox_value IS NOT NEW.checkbox_value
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

CREATE TRIGGER sync_capture_project_custom_field_values_delete
AFTER DELETE ON project_custom_field_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (110, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_project_custom_field_person_values_insert
BEFORE INSERT ON project_custom_field_person_values
WHEN ((NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (NEW.name IS NULL OR (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 200 AND length(CAST(NEW.name AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_custom_field_person_values_update
BEFORE UPDATE OF person_id, name ON project_custom_field_person_values
WHEN ((NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 128 AND length(CAST(NEW.person_id AS BLOB)) <= 262144))
    AND (NEW.name IS NULL OR (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 200 AND length(CAST(NEW.name AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_project_custom_field_person_values_insert
AFTER INSERT ON project_custom_field_person_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (110, NEW.value_key, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_project_custom_field_person_values_update
AFTER UPDATE ON project_custom_field_person_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 110, parent.key, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (SELECT NEW.value_key AS key UNION SELECT OLD.value_key) AS parent
    WHERE true
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_project_custom_field_person_values_delete
AFTER DELETE ON project_custom_field_person_values
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (110, OLD.value_key, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;


DELETE FROM sync_baseline_verdicts WHERE table_id = 110;
DELETE FROM sync_capture WHERE table_id = 110;
DELETE FROM sync_contested_classes WHERE table_id = 110;
DELETE FROM sync_denied_edits WHERE table_id = 110;
DELETE FROM sync_displaced_versions WHERE table_id = 110;
DELETE FROM sync_key_collisions WHERE table_id = 110;
DELETE FROM sync_late_changes WHERE table_id = 110;
DELETE FROM sync_refused_rows WHERE table_id = 110;
DELETE FROM sync_register_versions WHERE table_id = 110;
DELETE FROM sync_restated_groups WHERE table_id = 110;
DELETE FROM sync_row_creations WHERE table_id = 110;
DELETE FROM sync_stale_rows WHERE table_id = 110;
DELETE FROM sync_tombstones WHERE table_id = 110;
DELETE FROM sync_unique_classes WHERE table_id = 110;
DELETE FROM sync_version_assets WHERE table_id = 110;
DELETE FROM sync_version_refs WHERE table_id = 110;
DELETE FROM sync_seeded_tables WHERE table_id = 110;
DELETE FROM sync_rows WHERE table_id = 110;
