-- The design a note shows behind its content, or null for the note color alone (sync table 2,
-- group 9). The value guards and the capture triggers are recreated because they name the
-- columns and groups of the note.

ALTER TABLE quick_notes ADD COLUMN background TEXT
  CHECK (background IS NULL OR (length(background) BETWEEN 1 AND 32));

DROP TRIGGER sync_values_quick_notes_insert;
DROP TRIGGER sync_values_quick_notes_update;
DROP TRIGGER sync_capture_quick_notes_update;
DROP TRIGGER sync_capture_quick_notes_insert;

CREATE TRIGGER sync_values_quick_notes_insert
BEFORE INSERT ON quick_notes
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 200 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31)
    AND (NEW.tag_id IS NULL OR (typeof(NEW.tag_id) = 'text' AND instr(CAST(NEW.tag_id AS BLOB), x'00') = 0 AND trim(NEW.tag_id) <> '' AND length(CAST(NEW.tag_id AS BLOB)) <= 128))
    AND (typeof(NEW.pinned) = 'integer' AND NEW.pinned IN (0, 1))
    AND (typeof(NEW.archived) = 'integer' AND NEW.archived IN (0, 1))
    AND (NEW.trashed_at IS NULL OR (typeof(NEW.trashed_at) = 'text' AND instr(CAST(NEW.trashed_at AS BLOB), x'00') = 0 AND trim(NEW.trashed_at) <> '' AND length(CAST(NEW.trashed_at AS BLOB)) <= 64))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.background IS NULL OR (typeof(NEW.background) = 'text' AND instr(CAST(NEW.background AS BLOB), x'00') = 0 AND length(NEW.background) <= 32 AND length(CAST(NEW.background AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_quick_notes_update
BEFORE UPDATE OF created_at, title, color, tag_id, pinned, archived, trashed_at, order_key, updated_at, background ON quick_notes
WHEN ((typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 200 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31)
    AND (NEW.tag_id IS NULL OR (typeof(NEW.tag_id) = 'text' AND instr(CAST(NEW.tag_id AS BLOB), x'00') = 0 AND trim(NEW.tag_id) <> '' AND length(CAST(NEW.tag_id AS BLOB)) <= 128))
    AND (typeof(NEW.pinned) = 'integer' AND NEW.pinned IN (0, 1))
    AND (typeof(NEW.archived) = 'integer' AND NEW.archived IN (0, 1))
    AND (NEW.trashed_at IS NULL OR (typeof(NEW.trashed_at) = 'text' AND instr(CAST(NEW.trashed_at AS BLOB), x'00') = 0 AND trim(NEW.trashed_at) <> '' AND length(CAST(NEW.trashed_at AS BLOB)) <= 64))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.background IS NULL OR (typeof(NEW.background) = 'text' AND instr(CAST(NEW.background AS BLOB), x'00') = 0 AND length(NEW.background) <= 32 AND length(CAST(NEW.background AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_quick_notes_update
AFTER UPDATE ON quick_notes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 2, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.title IS NOT NEW.title COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.color IS NOT NEW.color
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.tag_id IS NOT NEW.tag_id COLLATE BINARY
                AND NOT (NEW.tag_id IS NULL AND NOT EXISTS (SELECT 1 FROM quick_note_tags WHERE id = OLD.tag_id))
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.pinned IS NOT NEW.pinned OR OLD.archived IS NOT NEW.archived OR OLD.trashed_at IS NOT NEW.trashed_at COLLATE BINARY
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.order_key IS NOT NEW.order_key COLLATE BINARY
                THEN 64 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 128 ELSE 0 END)
            | (CASE WHEN OLD.background IS NOT NEW.background COLLATE BINARY
                THEN 512 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_quick_notes_insert
AFTER INSERT ON quick_notes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (2, NEW.id, 1023, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;
