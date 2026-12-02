-- no-transaction
-- A Chat message can link a project task or a Notes page, so `chat_message_references` accepts
-- the `task` and `notes_page` kinds, each with a target table that keeps the linked id without a
-- foreign key: a deleted target leaves the label the message posted. Scheduled mentions gain the
-- same two columns.
--
-- The references table keeps its columns, so its sync bookkeeping stays valid. Rebuilding a table
-- that other tables cascade from would drop their rows, so foreign keys are off for this
-- connection and the whole change commits as one transaction. Rows are copied back before the
-- triggers are recreated, so the copy is not captured as local edits. Scheduled messages carry
-- their mentions in their own sync value, so their bookkeeping is dropped and the next vault open
-- republishes them in the new shape.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE chat_message_references_previous AS SELECT * FROM chat_message_references;
DROP TABLE chat_message_references;

CREATE TABLE chat_message_references (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 1024),
  message_revision_id TEXT NOT NULL REFERENCES chat_communication_message_revisions(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  reference_kind TEXT NOT NULL CHECK (
      reference_kind IN (
          'participant', 'channel', 'working_folder',
          'workspace_path', 'execution_environment', 'task', 'notes_page'
      )
  ),
  label_snapshot TEXT NOT NULL CHECK (length(label_snapshot) BETWEEN 1 AND 4096),
  plain_text_projection TEXT NOT NULL CHECK (length(plain_text_projection) BETWEEN 1 AND 4096),
  start_offset INTEGER NOT NULL CHECK (start_offset >= 0),
  end_offset INTEGER NOT NULL CHECK (end_offset > start_offset),
  ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
  created_at TEXT NOT NULL CHECK (length(created_at) >= 20)
) STRICT;

INSERT INTO chat_message_references (
  id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
  start_offset, end_offset, ordinal, created_at
)
SELECT
  id, message_revision_id, reference_kind, label_snapshot, plain_text_projection,
  start_offset, end_offset, ordinal, created_at
FROM chat_message_references_previous;

DROP TABLE chat_message_references_previous;

CREATE INDEX idx_chat_message_references_revision
ON chat_message_references(message_revision_id, ordinal, id);
CREATE TRIGGER sync_capture_chat_message_references_delete
AFTER DELETE ON chat_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (374, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
CREATE TRIGGER sync_capture_chat_message_references_insert
AFTER INSERT ON chat_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (374, NEW.id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;
CREATE TRIGGER sync_capture_chat_message_references_update
AFTER UPDATE ON chat_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 374, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            0
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
CREATE TRIGGER sync_immutable_chat_message_references
BEFORE UPDATE OF id, message_revision_id, reference_kind, label_snapshot, plain_text_projection, start_offset, end_offset, ordinal, created_at ON chat_message_references
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.message_revision_id IS NOT NEW.message_revision_id COLLATE BINARY OR OLD.reference_kind IS NOT NEW.reference_kind COLLATE BINARY OR OLD.label_snapshot IS NOT NEW.label_snapshot COLLATE BINARY OR OLD.plain_text_projection IS NOT NEW.plain_text_projection COLLATE BINARY OR OLD.start_offset IS NOT NEW.start_offset OR OLD.end_offset IS NOT NEW.end_offset OR OLD.ordinal IS NOT NEW.ordinal OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;
CREATE TRIGGER sync_recreate_chat_message_references
BEFORE INSERT ON chat_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 374 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM chat_message_references WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;
CREATE TRIGGER sync_values_chat_message_references_insert
BEFORE INSERT ON chat_message_references
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.message_revision_id IS NULL OR (typeof(NEW.message_revision_id) = 'text' AND instr(CAST(NEW.message_revision_id AS BLOB), x'00') = 0 AND trim(NEW.message_revision_id) <> '' AND length(CAST(NEW.message_revision_id AS BLOB)) <= 128))
    AND (typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.ordinal) = 'integer' AND NEW.ordinal BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;
CREATE TRIGGER sync_values_chat_message_references_update
BEFORE UPDATE OF message_revision_id, reference_kind, label_snapshot, plain_text_projection, start_offset, end_offset, ordinal, created_at ON chat_message_references
WHEN ((NEW.message_revision_id IS NULL OR (typeof(NEW.message_revision_id) = 'text' AND instr(CAST(NEW.message_revision_id AS BLOB), x'00') = 0 AND trim(NEW.message_revision_id) <> '' AND length(CAST(NEW.message_revision_id AS BLOB)) <= 128))
    AND (typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.ordinal) = 'integer' AND NEW.ordinal BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TABLE chat_task_reference_targets (
  reference_id TEXT PRIMARY KEY NOT NULL REFERENCES chat_message_references(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  task_id TEXT NOT NULL CHECK (length(task_id) BETWEEN 1 AND 1024)
) STRICT;

CREATE TABLE chat_notes_page_reference_targets (
  reference_id TEXT PRIMARY KEY NOT NULL REFERENCES chat_message_references(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  page_id TEXT NOT NULL CHECK (length(page_id) BETWEEN 1 AND 1024)
) STRICT;

ALTER TABLE chat_scheduled_message_references
ADD COLUMN task_id TEXT CHECK (task_id IS NULL OR length(task_id) BETWEEN 1 AND 1024);
ALTER TABLE chat_scheduled_message_references
ADD COLUMN page_id TEXT CHECK (page_id IS NULL OR length(page_id) BETWEEN 1 AND 1024);

DELETE FROM sync_baseline_verdicts WHERE table_id = 390;
DELETE FROM sync_capture WHERE table_id = 390;
DELETE FROM sync_contested_classes WHERE table_id = 390;
DELETE FROM sync_denied_edits WHERE table_id = 390;
DELETE FROM sync_displaced_versions WHERE table_id = 390;
DELETE FROM sync_key_collisions WHERE table_id = 390;
DELETE FROM sync_late_changes WHERE table_id = 390;
DELETE FROM sync_merge_base_frontier WHERE table_id = 390;
DELETE FROM sync_merge_bases WHERE table_id = 390;
DELETE FROM sync_refused_rows WHERE table_id = 390;
DELETE FROM sync_register_versions WHERE table_id = 390;
DELETE FROM sync_restated_groups WHERE table_id = 390;
DELETE FROM sync_row_creations WHERE table_id = 390;
DELETE FROM sync_stale_rows WHERE table_id = 390;
DELETE FROM sync_tombstones WHERE table_id = 390;
DELETE FROM sync_unique_classes WHERE table_id = 390;
DELETE FROM sync_version_assets WHERE table_id = 390;
DELETE FROM sync_version_refs WHERE table_id = 390;
DELETE FROM sync_seeded_tables WHERE table_id = 390;
DELETE FROM sync_rows WHERE table_id = 390;

DROP TRIGGER sync_values_chat_scheduled_message_references_insert;
DROP TRIGGER sync_values_chat_scheduled_message_references_update;
DROP TRIGGER sync_capture_chat_scheduled_message_references_insert;
DROP TRIGGER sync_capture_chat_scheduled_message_references_update;
DROP TRIGGER sync_capture_chat_scheduled_message_references_delete;

CREATE TRIGGER sync_values_chat_task_reference_targets_insert
BEFORE INSERT ON chat_task_reference_targets
WHEN ((typeof(NEW.reference_id) = 'text' AND instr(CAST(NEW.reference_id AS BLOB), x'00') = 0 AND trim(NEW.reference_id) <> '' AND length(CAST(NEW.reference_id AS BLOB)) <= 128)
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_task_reference_targets_update
BEFORE UPDATE OF task_id ON chat_task_reference_targets
WHEN ((NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_chat_task_reference_targets
BEFORE UPDATE OF reference_id, task_id ON chat_task_reference_targets
WHEN OLD.reference_id IS NOT NEW.reference_id COLLATE BINARY
    OR ((OLD.task_id IS NOT NEW.task_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_chat_task_reference_targets
BEFORE INSERT ON chat_task_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 382 AND row_key = NEW.reference_id)
    AND NOT EXISTS (SELECT 1 FROM chat_task_reference_targets WHERE reference_id = NEW.reference_id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_chat_task_reference_targets_insert
AFTER INSERT ON chat_task_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (382, NEW.reference_id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_chat_task_reference_targets_update
AFTER UPDATE ON chat_task_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 382, NEW.reference_id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            0
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_task_reference_targets_delete
AFTER DELETE ON chat_task_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (382, OLD.reference_id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_chat_notes_page_reference_targets_insert
BEFORE INSERT ON chat_notes_page_reference_targets
WHEN ((typeof(NEW.reference_id) = 'text' AND instr(CAST(NEW.reference_id AS BLOB), x'00') = 0 AND trim(NEW.reference_id) <> '' AND length(CAST(NEW.reference_id AS BLOB)) <= 128)
    AND (NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_notes_page_reference_targets_update
BEFORE UPDATE OF page_id ON chat_notes_page_reference_targets
WHEN ((NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_chat_notes_page_reference_targets
BEFORE UPDATE OF reference_id, page_id ON chat_notes_page_reference_targets
WHEN OLD.reference_id IS NOT NEW.reference_id COLLATE BINARY
    OR ((OLD.page_id IS NOT NEW.page_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_chat_notes_page_reference_targets
BEFORE INSERT ON chat_notes_page_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 383 AND row_key = NEW.reference_id)
    AND NOT EXISTS (SELECT 1 FROM chat_notes_page_reference_targets WHERE reference_id = NEW.reference_id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_chat_notes_page_reference_targets_insert
AFTER INSERT ON chat_notes_page_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (383, NEW.reference_id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_chat_notes_page_reference_targets_update
AFTER UPDATE ON chat_notes_page_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 383, NEW.reference_id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            0
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_notes_page_reference_targets_delete
AFTER DELETE ON chat_notes_page_reference_targets
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (383, OLD.reference_id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_chat_scheduled_message_references_insert
BEFORE INSERT ON chat_scheduled_message_references
WHEN ((typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (NEW.participant_kind IS NULL OR (typeof(NEW.participant_kind) = 'text' AND instr(CAST(NEW.participant_kind AS BLOB), x'00') = 0 AND length(NEW.participant_kind) <= 32 AND length(CAST(NEW.participant_kind AS BLOB)) <= 262144))
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.working_folder_id IS NULL OR (typeof(NEW.working_folder_id) = 'text' AND instr(CAST(NEW.working_folder_id AS BLOB), x'00') = 0 AND trim(NEW.working_folder_id) <> '' AND length(CAST(NEW.working_folder_id AS BLOB)) <= 128))
    AND (NEW.path_kind IS NULL OR (typeof(NEW.path_kind) = 'text' AND instr(CAST(NEW.path_kind AS BLOB), x'00') = 0 AND length(NEW.path_kind) <= 32 AND length(CAST(NEW.path_kind AS BLOB)) <= 262144))
    AND (NEW.relative_path IS NULL OR (typeof(NEW.relative_path) = 'text' AND instr(CAST(NEW.relative_path AS BLOB), x'00') = 0 AND length(NEW.relative_path) <= 4096 AND length(CAST(NEW.relative_path AS BLOB)) <= 262144))
    AND (NEW.execution_environment_id IS NULL OR (typeof(NEW.execution_environment_id) = 'text' AND instr(CAST(NEW.execution_environment_id AS BLOB), x'00') = 0 AND length(NEW.execution_environment_id) <= 2048 AND length(CAST(NEW.execution_environment_id AS BLOB)) <= 262144))
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_scheduled_message_references_update
BEFORE UPDATE OF reference_kind, label_snapshot, plain_text_projection, start_offset, end_offset, participant_id, participant_kind, channel_id, working_folder_id, path_kind, relative_path, execution_environment_id, task_id, page_id ON chat_scheduled_message_references
WHEN ((typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (NEW.participant_kind IS NULL OR (typeof(NEW.participant_kind) = 'text' AND instr(CAST(NEW.participant_kind AS BLOB), x'00') = 0 AND length(NEW.participant_kind) <= 32 AND length(CAST(NEW.participant_kind AS BLOB)) <= 262144))
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.working_folder_id IS NULL OR (typeof(NEW.working_folder_id) = 'text' AND instr(CAST(NEW.working_folder_id AS BLOB), x'00') = 0 AND trim(NEW.working_folder_id) <> '' AND length(CAST(NEW.working_folder_id AS BLOB)) <= 128))
    AND (NEW.path_kind IS NULL OR (typeof(NEW.path_kind) = 'text' AND instr(CAST(NEW.path_kind AS BLOB), x'00') = 0 AND length(NEW.path_kind) <= 32 AND length(CAST(NEW.path_kind AS BLOB)) <= 262144))
    AND (NEW.relative_path IS NULL OR (typeof(NEW.relative_path) = 'text' AND instr(CAST(NEW.relative_path AS BLOB), x'00') = 0 AND length(NEW.relative_path) <= 4096 AND length(CAST(NEW.relative_path AS BLOB)) <= 262144))
    AND (NEW.execution_environment_id IS NULL OR (typeof(NEW.execution_environment_id) = 'text' AND instr(CAST(NEW.execution_environment_id AS BLOB), x'00') = 0 AND length(NEW.execution_environment_id) <= 2048 AND length(CAST(NEW.execution_environment_id AS BLOB)) <= 262144))
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_chat_scheduled_message_references_insert
AFTER INSERT ON chat_scheduled_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (390, NEW.scheduled_message_id, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_scheduled_message_references_update
AFTER UPDATE ON chat_scheduled_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 390, parent.key, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (SELECT NEW.scheduled_message_id AS key UNION SELECT OLD.scheduled_message_id) AS parent
    WHERE true
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_scheduled_message_references_delete
AFTER DELETE ON chat_scheduled_message_references
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND NOT (OLD.participant_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM chat_participants WHERE id = OLD.participant_id))
    AND NOT (OLD.channel_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM chat_channels WHERE id = OLD.channel_id))
    AND NOT (OLD.working_folder_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM project_working_folders WHERE id = OLD.working_folder_id))
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (390, OLD.scheduled_message_id, 2, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

COMMIT;

PRAGMA foreign_keys = ON;
