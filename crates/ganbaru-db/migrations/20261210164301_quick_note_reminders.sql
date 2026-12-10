-- Reminders of a note (sync table 4): the times, in Unix milliseconds, at which the note asks to
-- be brought back. A row is written once and never edited; changing a reminder's time replaces
-- it. Two devices may add the same time concurrently, so readers treat reminders of one note at
-- one time as one reminder instead of relying on a unique index the merge could not honor.
CREATE TABLE quick_note_reminders (
  id TEXT PRIMARY KEY NOT NULL CHECK (trim(id) <> ''),
  note_id TEXT NOT NULL REFERENCES quick_notes(id) ON DELETE CASCADE,
  remind_at_ms INTEGER NOT NULL CHECK (remind_at_ms > 0)
) STRICT;
CREATE INDEX idx_quick_note_reminders_note ON quick_note_reminders(note_id, remind_at_ms);
CREATE INDEX idx_quick_note_reminders_time ON quick_note_reminders(remind_at_ms);

-- Sync triggers rendered from the vault manifest.
CREATE TRIGGER sync_values_quick_note_reminders_insert
BEFORE INSERT ON quick_note_reminders
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.note_id IS NULL OR (typeof(NEW.note_id) = 'text' AND instr(CAST(NEW.note_id AS BLOB), x'00') = 0 AND trim(NEW.note_id) <> '' AND length(CAST(NEW.note_id AS BLOB)) <= 128))
    AND (typeof(NEW.remind_at_ms) = 'integer' AND NEW.remind_at_ms BETWEEN 1 AND 253402300799999)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_quick_note_reminders_update
BEFORE UPDATE OF note_id, remind_at_ms ON quick_note_reminders
WHEN ((NEW.note_id IS NULL OR (typeof(NEW.note_id) = 'text' AND instr(CAST(NEW.note_id AS BLOB), x'00') = 0 AND trim(NEW.note_id) <> '' AND length(CAST(NEW.note_id AS BLOB)) <= 128))
    AND (typeof(NEW.remind_at_ms) = 'integer' AND NEW.remind_at_ms BETWEEN 1 AND 253402300799999)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_quick_note_reminders
BEFORE UPDATE OF id, note_id, remind_at_ms ON quick_note_reminders
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.note_id IS NOT NEW.note_id COLLATE BINARY OR OLD.remind_at_ms IS NOT NEW.remind_at_ms) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_quick_note_reminders
BEFORE INSERT ON quick_note_reminders
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 4 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM quick_note_reminders WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_quick_note_reminders_insert
AFTER INSERT ON quick_note_reminders
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (4, NEW.id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_quick_note_reminders_update
AFTER UPDATE ON quick_note_reminders
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 4, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            0
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_quick_note_reminders_delete
AFTER DELETE ON quick_note_reminders
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (4, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
