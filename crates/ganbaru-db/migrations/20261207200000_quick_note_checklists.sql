-- Checklist items of a note (sync table 3). Each item replicates as its own row, so a check on
-- one device and an edit of another item on a second device merge without a conflict. The note
-- search index covers item text: the note triggers and the item triggers rebuild the note's row
-- from its body and its items in list order.

CREATE TABLE quick_note_checklist_items (
  id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
  note_id TEXT NOT NULL REFERENCES quick_notes(id) ON DELETE CASCADE,
  text TEXT NOT NULL DEFAULT '' CHECK (length(text) <= 2000),
  checked INTEGER NOT NULL DEFAULT 0 CHECK (checked IN (0, 1)),
  order_key TEXT NOT NULL CHECK (length(order_key) BETWEEN 1 AND 128)
);
CREATE INDEX idx_quick_note_checklist_items_note
  ON quick_note_checklist_items(note_id, order_key, id);

DROP TRIGGER quick_notes_search_insert;
DROP TRIGGER quick_notes_search_update;

CREATE TRIGGER quick_notes_search_insert AFTER INSERT ON quick_notes
BEGIN
    INSERT INTO quick_notes_search_fts(note_id, title, body)
    VALUES (
        NEW.id,
        NEW.title,
        NEW.body_plain_text || coalesce((
            SELECT char(10) || group_concat(text, char(10)) FROM (
                SELECT text FROM quick_note_checklist_items
                WHERE note_id = NEW.id ORDER BY order_key, id
            )
        ), '')
    );
END;

CREATE TRIGGER quick_notes_search_update AFTER UPDATE OF title, body_plain_text ON quick_notes
BEGIN
    DELETE FROM quick_notes_search_fts WHERE note_id = OLD.id;
    INSERT INTO quick_notes_search_fts(note_id, title, body)
    VALUES (
        NEW.id,
        NEW.title,
        NEW.body_plain_text || coalesce((
            SELECT char(10) || group_concat(text, char(10)) FROM (
                SELECT text FROM quick_note_checklist_items
                WHERE note_id = NEW.id ORDER BY order_key, id
            )
        ), '')
    );
END;

CREATE TRIGGER quick_note_checklist_items_search_insert AFTER INSERT ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts WHERE note_id = NEW.note_id;
    INSERT INTO quick_notes_search_fts(note_id, title, body)
    SELECT note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note WHERE note.id = NEW.note_id;
END;

CREATE TRIGGER quick_note_checklist_items_search_update
AFTER UPDATE OF text, order_key ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts WHERE note_id = NEW.note_id;
    INSERT INTO quick_notes_search_fts(note_id, title, body)
    SELECT note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note WHERE note.id = NEW.note_id;
END;

CREATE TRIGGER quick_note_checklist_items_search_delete AFTER DELETE ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts WHERE note_id = OLD.note_id;
    INSERT INTO quick_notes_search_fts(note_id, title, body)
    SELECT note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note WHERE note.id = OLD.note_id;
END;

CREATE TRIGGER sync_values_quick_note_checklist_items_insert
BEFORE INSERT ON quick_note_checklist_items
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.note_id IS NULL OR (typeof(NEW.note_id) = 'text' AND instr(CAST(NEW.note_id AS BLOB), x'00') = 0 AND trim(NEW.note_id) <> '' AND length(CAST(NEW.note_id AS BLOB)) <= 128))
    AND (typeof(NEW.text) = 'text' AND instr(CAST(NEW.text AS BLOB), x'00') = 0 AND length(NEW.text) <= 2000 AND length(CAST(NEW.text AS BLOB)) <= 262144)
    AND (typeof(NEW.checked) = 'integer' AND NEW.checked IN (0, 1))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_quick_note_checklist_items_update
BEFORE UPDATE OF note_id, text, checked, order_key ON quick_note_checklist_items
WHEN ((NEW.note_id IS NULL OR (typeof(NEW.note_id) = 'text' AND instr(CAST(NEW.note_id AS BLOB), x'00') = 0 AND trim(NEW.note_id) <> '' AND length(CAST(NEW.note_id AS BLOB)) <= 128))
    AND (typeof(NEW.text) = 'text' AND instr(CAST(NEW.text AS BLOB), x'00') = 0 AND length(NEW.text) <= 2000 AND length(CAST(NEW.text AS BLOB)) <= 262144)
    AND (typeof(NEW.checked) = 'integer' AND NEW.checked IN (0, 1))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_quick_note_checklist_items
BEFORE UPDATE OF id, note_id ON quick_note_checklist_items
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.note_id IS NOT NEW.note_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_quick_note_checklist_items
BEFORE INSERT ON quick_note_checklist_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 3 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM quick_note_checklist_items WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_quick_note_checklist_items_insert
AFTER INSERT ON quick_note_checklist_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (3, NEW.id, 15, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_quick_note_checklist_items_update
AFTER UPDATE ON quick_note_checklist_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 3, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.text IS NOT NEW.text COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.checked IS NOT NEW.checked
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.order_key IS NOT NEW.order_key COLLATE BINARY
                THEN 8 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_quick_note_checklist_items_delete
AFTER DELETE ON quick_note_checklist_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (3, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
