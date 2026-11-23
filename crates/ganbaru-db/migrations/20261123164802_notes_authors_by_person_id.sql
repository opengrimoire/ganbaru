-- no-transaction
-- Notes authors are person ids. Comments, suggestions, and snapshots record the person identity of
-- the vault (`person:` plus the key digest) instead of a per-vault local user row, so an author means
-- the same person on every linked device. `notes_local_users` (sync id 288) goes away with its sync
-- bookkeeping, since the engine treats rows of a table it does not know as corrupt. The per-person
-- viewer state tables (thread mutes, thread reads, page notification settings) are device-local and
-- restart empty under the new key. Rows that already carry a legacy author id keep it as plain text;
-- SQL cannot derive a person id, and the legacy id never matches the local person.
--
-- Suggestions drop their author foreign keys, which are the only references to the retired table
-- that remain synced, so foreign keys are off for this connection and the whole change commits as
-- one transaction.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

DROP TRIGGER sync_values_notes_suggestions_insert;
DROP TRIGGER sync_values_notes_suggestions_update;
DROP TRIGGER sync_immutable_notes_suggestions;
DROP TRIGGER sync_recreate_notes_suggestions;
DROP TRIGGER sync_capture_notes_suggestions_insert;
DROP TRIGGER sync_capture_notes_suggestions_update;
DROP TRIGGER sync_capture_notes_suggestions_delete;

DROP INDEX idx_notes_suggestions_block_range;
DROP INDEX idx_notes_suggestions_page;

CREATE TABLE notes_suggestions_previous AS
SELECT * FROM notes_suggestions;
DROP TABLE notes_suggestions;

CREATE TABLE notes_suggestions (
  id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
  page_id TEXT NOT NULL DEFAULT '',
  block_id TEXT NOT NULL REFERENCES notes_blocks(id) ON DELETE CASCADE,
  created_by TEXT NOT NULL CHECK (trim(created_by) <> ''),
  display_name TEXT CHECK (display_name IS NULL OR json_valid(display_name)),
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'accepted', 'rejected')),
  range_start INTEGER NOT NULL CHECK (range_start >= 0),
  range_end INTEGER NOT NULL CHECK (range_end > range_start),
  original_text TEXT NOT NULL CHECK (trim(original_text) <> '' AND length(original_text) <= 2000),
  proposed_text TEXT NOT NULL DEFAULT '' CHECK (length(proposed_text) <= 2000),
  prefix_text TEXT NOT NULL DEFAULT '' CHECK (length(prefix_text) <= 120),
  suffix_text TEXT NOT NULL DEFAULT '' CHECK (length(suffix_text) <= 120),
  accepted_at TEXT,
  accepted_by TEXT,
  rejected_at TEXT,
  rejected_by TEXT,
  created_time TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_time) <> ''),
  last_edited_time TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(last_edited_time) <> ''),
  CHECK (
      (
          status = 'open'
          AND accepted_at IS NULL
          AND accepted_by IS NULL
          AND rejected_at IS NULL
          AND rejected_by IS NULL
      )
      OR (
          status = 'accepted'
          AND accepted_at IS NOT NULL
          AND rejected_at IS NULL
          AND rejected_by IS NULL
      )
      OR (
          status = 'rejected'
          AND rejected_at IS NOT NULL
          AND accepted_at IS NULL
          AND accepted_by IS NULL
      )
  )
);

INSERT INTO notes_suggestions (
  id, page_id, block_id, created_by, display_name, status, range_start, range_end, original_text,
  proposed_text, prefix_text, suffix_text, accepted_at, accepted_by, rejected_at, rejected_by,
  created_time, last_edited_time
)
SELECT
  id, page_id, block_id, created_by, display_name, status, range_start, range_end, original_text,
  proposed_text, prefix_text, suffix_text, accepted_at, accepted_by, rejected_at, rejected_by,
  created_time, last_edited_time
FROM notes_suggestions_previous;
DROP TABLE notes_suggestions_previous;

CREATE INDEX idx_notes_suggestions_block_range
    ON notes_suggestions(block_id, range_start, range_end, status);
CREATE INDEX idx_notes_suggestions_page
    ON notes_suggestions(page_id, status, created_time, id);

DROP INDEX idx_notes_comment_thread_mutes_user;
DROP TABLE notes_comment_thread_mutes;
CREATE TABLE notes_comment_thread_mutes (
  thread_id TEXT NOT NULL REFERENCES notes_comment_threads(id) ON DELETE CASCADE,
  person_id TEXT NOT NULL CHECK (trim(person_id) <> ''),
  muted_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
      CHECK (trim(muted_at) <> ''),
  PRIMARY KEY (thread_id, person_id)
);
CREATE INDEX idx_notes_comment_thread_mutes_person
    ON notes_comment_thread_mutes(person_id, thread_id);

DROP INDEX idx_notes_comment_thread_reads_user;
DROP TABLE notes_comment_thread_reads;
CREATE TABLE notes_comment_thread_reads (
  thread_id TEXT NOT NULL REFERENCES notes_comment_threads(id) ON DELETE CASCADE,
  person_id TEXT NOT NULL CHECK (trim(person_id) <> ''),
  read_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(read_at) <> ''),
  PRIMARY KEY (thread_id, person_id)
);
CREATE INDEX idx_notes_comment_thread_reads_person
    ON notes_comment_thread_reads(person_id, read_at DESC, thread_id);

DROP TABLE notes_page_notification_settings;
CREATE TABLE notes_page_notification_settings (
  page_id TEXT NOT NULL REFERENCES notes_pages(id) ON DELETE CASCADE,
  person_id TEXT NOT NULL CHECK (trim(person_id) <> ''),
  level TEXT NOT NULL CHECK (level IN ('all', 'mentions', 'none')),
  updated_time TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
      CHECK (trim(updated_time) <> ''),
  PRIMARY KEY (page_id, person_id)
);

DROP TRIGGER sync_values_notes_local_users_insert;
DROP TRIGGER sync_values_notes_local_users_update;
DROP TRIGGER sync_immutable_notes_local_users;
DROP TRIGGER sync_recreate_notes_local_users;
DROP TRIGGER sync_capture_notes_local_users_insert;
DROP TRIGGER sync_capture_notes_local_users_update;
DROP TRIGGER sync_capture_notes_local_users_delete;
DROP TABLE notes_local_users;

DELETE FROM sync_capture WHERE table_id = 288;
DELETE FROM sync_version_refs WHERE table_id = 288;
DELETE FROM sync_register_versions WHERE table_id = 288;
DELETE FROM sync_row_creations WHERE table_id = 288;
DELETE FROM sync_tombstones WHERE table_id = 288;
DELETE FROM sync_contested_classes WHERE table_id = 288;
DELETE FROM sync_displaced_versions WHERE table_id = 288;
DELETE FROM sync_late_changes WHERE table_id = 288;
DELETE FROM sync_refused_rows WHERE table_id = 288;
DELETE FROM sync_restated_groups WHERE table_id = 288;
DELETE FROM sync_stale_rows WHERE table_id = 288;
DELETE FROM sync_unique_classes WHERE table_id = 288;
DELETE FROM sync_seeded_tables WHERE table_id = 288;
DELETE FROM sync_rows WHERE table_id = 288;

CREATE TRIGGER sync_values_notes_suggestions_insert
BEFORE INSERT ON notes_suggestions
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.block_id IS NULL OR (typeof(NEW.block_id) = 'text' AND instr(CAST(NEW.block_id AS BLOB), x'00') = 0 AND trim(NEW.block_id) <> '' AND length(CAST(NEW.block_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_by) = 'text' AND instr(CAST(NEW.created_by AS BLOB), x'00') = 0 AND length(NEW.created_by) <= 200 AND length(CAST(NEW.created_by AS BLOB)) <= 262144)
    AND (NEW.display_name IS NULL OR (typeof(NEW.display_name) = 'text' AND instr(CAST(NEW.display_name AS BLOB), x'00') = 0 AND length(NEW.display_name) <= 262144 AND length(CAST(NEW.display_name AS BLOB)) <= 262144))
    AND (typeof(NEW.range_start) = 'integer' AND NEW.range_start BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.range_end) = 'integer' AND NEW.range_end BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.original_text) = 'text' AND instr(CAST(NEW.original_text AS BLOB), x'00') = 0 AND length(NEW.original_text) <= 2000 AND length(CAST(NEW.original_text AS BLOB)) <= 262144)
    AND (typeof(NEW.proposed_text) = 'text' AND instr(CAST(NEW.proposed_text AS BLOB), x'00') = 0 AND length(NEW.proposed_text) <= 2000 AND length(CAST(NEW.proposed_text AS BLOB)) <= 262144)
    AND (typeof(NEW.prefix_text) = 'text' AND instr(CAST(NEW.prefix_text AS BLOB), x'00') = 0 AND length(NEW.prefix_text) <= 120 AND length(CAST(NEW.prefix_text AS BLOB)) <= 262144)
    AND (typeof(NEW.suffix_text) = 'text' AND instr(CAST(NEW.suffix_text AS BLOB), x'00') = 0 AND length(NEW.suffix_text) <= 120 AND length(CAST(NEW.suffix_text AS BLOB)) <= 262144)
    AND (typeof(NEW.created_time) = 'text' AND instr(CAST(NEW.created_time AS BLOB), x'00') = 0 AND trim(NEW.created_time) <> '' AND length(CAST(NEW.created_time AS BLOB)) <= 64)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 200 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (NEW.accepted_at IS NULL OR (typeof(NEW.accepted_at) = 'text' AND instr(CAST(NEW.accepted_at AS BLOB), x'00') = 0 AND trim(NEW.accepted_at) <> '' AND length(CAST(NEW.accepted_at AS BLOB)) <= 64))
    AND (NEW.accepted_by IS NULL OR (typeof(NEW.accepted_by) = 'text' AND instr(CAST(NEW.accepted_by AS BLOB), x'00') = 0 AND length(NEW.accepted_by) <= 200 AND length(CAST(NEW.accepted_by AS BLOB)) <= 262144))
    AND (NEW.rejected_at IS NULL OR (typeof(NEW.rejected_at) = 'text' AND instr(CAST(NEW.rejected_at AS BLOB), x'00') = 0 AND trim(NEW.rejected_at) <> '' AND length(CAST(NEW.rejected_at AS BLOB)) <= 64))
    AND (NEW.rejected_by IS NULL OR (typeof(NEW.rejected_by) = 'text' AND instr(CAST(NEW.rejected_by AS BLOB), x'00') = 0 AND length(NEW.rejected_by) <= 200 AND length(CAST(NEW.rejected_by AS BLOB)) <= 262144))
    AND (typeof(NEW.last_edited_time) = 'text' AND instr(CAST(NEW.last_edited_time AS BLOB), x'00') = 0 AND trim(NEW.last_edited_time) <> '' AND length(CAST(NEW.last_edited_time AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_notes_suggestions_update
BEFORE UPDATE OF block_id, created_by, display_name, range_start, range_end, original_text, proposed_text, prefix_text, suffix_text, created_time, status, accepted_at, accepted_by, rejected_at, rejected_by, last_edited_time ON notes_suggestions
WHEN ((NEW.block_id IS NULL OR (typeof(NEW.block_id) = 'text' AND instr(CAST(NEW.block_id AS BLOB), x'00') = 0 AND trim(NEW.block_id) <> '' AND length(CAST(NEW.block_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_by) = 'text' AND instr(CAST(NEW.created_by AS BLOB), x'00') = 0 AND length(NEW.created_by) <= 200 AND length(CAST(NEW.created_by AS BLOB)) <= 262144)
    AND (NEW.display_name IS NULL OR (typeof(NEW.display_name) = 'text' AND instr(CAST(NEW.display_name AS BLOB), x'00') = 0 AND length(NEW.display_name) <= 262144 AND length(CAST(NEW.display_name AS BLOB)) <= 262144))
    AND (typeof(NEW.range_start) = 'integer' AND NEW.range_start BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.range_end) = 'integer' AND NEW.range_end BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.original_text) = 'text' AND instr(CAST(NEW.original_text AS BLOB), x'00') = 0 AND length(NEW.original_text) <= 2000 AND length(CAST(NEW.original_text AS BLOB)) <= 262144)
    AND (typeof(NEW.proposed_text) = 'text' AND instr(CAST(NEW.proposed_text AS BLOB), x'00') = 0 AND length(NEW.proposed_text) <= 2000 AND length(CAST(NEW.proposed_text AS BLOB)) <= 262144)
    AND (typeof(NEW.prefix_text) = 'text' AND instr(CAST(NEW.prefix_text AS BLOB), x'00') = 0 AND length(NEW.prefix_text) <= 120 AND length(CAST(NEW.prefix_text AS BLOB)) <= 262144)
    AND (typeof(NEW.suffix_text) = 'text' AND instr(CAST(NEW.suffix_text AS BLOB), x'00') = 0 AND length(NEW.suffix_text) <= 120 AND length(CAST(NEW.suffix_text AS BLOB)) <= 262144)
    AND (typeof(NEW.created_time) = 'text' AND instr(CAST(NEW.created_time AS BLOB), x'00') = 0 AND trim(NEW.created_time) <> '' AND length(CAST(NEW.created_time AS BLOB)) <= 64)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 200 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (NEW.accepted_at IS NULL OR (typeof(NEW.accepted_at) = 'text' AND instr(CAST(NEW.accepted_at AS BLOB), x'00') = 0 AND trim(NEW.accepted_at) <> '' AND length(CAST(NEW.accepted_at AS BLOB)) <= 64))
    AND (NEW.accepted_by IS NULL OR (typeof(NEW.accepted_by) = 'text' AND instr(CAST(NEW.accepted_by AS BLOB), x'00') = 0 AND length(NEW.accepted_by) <= 200 AND length(CAST(NEW.accepted_by AS BLOB)) <= 262144))
    AND (NEW.rejected_at IS NULL OR (typeof(NEW.rejected_at) = 'text' AND instr(CAST(NEW.rejected_at AS BLOB), x'00') = 0 AND trim(NEW.rejected_at) <> '' AND length(CAST(NEW.rejected_at AS BLOB)) <= 64))
    AND (NEW.rejected_by IS NULL OR (typeof(NEW.rejected_by) = 'text' AND instr(CAST(NEW.rejected_by AS BLOB), x'00') = 0 AND length(NEW.rejected_by) <= 200 AND length(CAST(NEW.rejected_by AS BLOB)) <= 262144))
    AND (typeof(NEW.last_edited_time) = 'text' AND instr(CAST(NEW.last_edited_time AS BLOB), x'00') = 0 AND trim(NEW.last_edited_time) <> '' AND length(CAST(NEW.last_edited_time AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_notes_suggestions
BEFORE UPDATE OF id, block_id, created_by, display_name, range_start, range_end, original_text, proposed_text, prefix_text, suffix_text, created_time ON notes_suggestions
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.block_id IS NOT NEW.block_id COLLATE BINARY OR OLD.created_by IS NOT NEW.created_by COLLATE BINARY OR OLD.display_name IS NOT NEW.display_name COLLATE BINARY OR OLD.range_start IS NOT NEW.range_start OR OLD.range_end IS NOT NEW.range_end OR OLD.original_text IS NOT NEW.original_text COLLATE BINARY OR OLD.proposed_text IS NOT NEW.proposed_text COLLATE BINARY OR OLD.prefix_text IS NOT NEW.prefix_text COLLATE BINARY OR OLD.suffix_text IS NOT NEW.suffix_text COLLATE BINARY OR OLD.created_time IS NOT NEW.created_time COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_notes_suggestions
BEFORE INSERT ON notes_suggestions
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 307 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM notes_suggestions WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_notes_suggestions_insert
AFTER INSERT ON notes_suggestions
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (307, NEW.id, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_notes_suggestions_update
AFTER UPDATE ON notes_suggestions
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 307, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.status IS NOT NEW.status COLLATE BINARY OR OLD.accepted_at IS NOT NEW.accepted_at COLLATE BINARY OR OLD.accepted_by IS NOT NEW.accepted_by COLLATE BINARY OR OLD.rejected_at IS NOT NEW.rejected_at COLLATE BINARY OR OLD.rejected_by IS NOT NEW.rejected_by COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.last_edited_time IS NOT NEW.last_edited_time COLLATE BINARY
                THEN 4 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_notes_suggestions_delete
AFTER DELETE ON notes_suggestions
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (307, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

COMMIT;

PRAGMA foreign_keys = ON;
