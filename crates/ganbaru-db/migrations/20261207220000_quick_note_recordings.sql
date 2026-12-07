-- Voice recordings of a note (sync table 2, group 10): ordered references to content-addressed
-- audio files under assets/quick-notes/recordings/. The note insert capture trigger is recreated
-- because its mask names every group of the note.

CREATE TABLE quick_note_recordings (
  note_id TEXT NOT NULL REFERENCES quick_notes(id) ON DELETE CASCADE,
  sort_order INTEGER NOT NULL CHECK (sort_order >= 0),
  sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
  content_type TEXT NOT NULL CHECK (content_type IN ('audio/webm', 'audio/ogg', 'audio/mp4')),
  byte_size INTEGER NOT NULL CHECK (byte_size > 0),
  duration_ms INTEGER NOT NULL CHECK (duration_ms > 0),
  PRIMARY KEY (note_id, sort_order)
);
CREATE INDEX idx_quick_note_recordings_sha256 ON quick_note_recordings(sha256);

DROP TRIGGER sync_capture_quick_notes_insert;

CREATE TRIGGER sync_capture_quick_notes_insert
AFTER INSERT ON quick_notes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (2, NEW.id, 2047, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_quick_note_recordings_insert
AFTER INSERT ON quick_note_recordings
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (2, NEW.note_id, 1024, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_quick_note_recordings_update
AFTER UPDATE ON quick_note_recordings
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 2, parent.key, 1024, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (SELECT NEW.note_id AS key UNION SELECT OLD.note_id) AS parent
    WHERE true
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_quick_note_recordings_delete
AFTER DELETE ON quick_note_recordings
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (2, OLD.note_id, 1024, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
