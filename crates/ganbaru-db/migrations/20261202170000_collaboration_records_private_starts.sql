-- Collaboration records also hold private conversation starts: a request one of the person's
-- devices records for another of them, a desktop, to found a private channel or direct
-- conversation on its behalf. SQLite widens the kind CHECK only by rebuilding the table, so the
-- rows are copied as they are, without capture, and the sync triggers are recreated unchanged.

DROP TRIGGER sync_values_collaboration_records_insert;
DROP TRIGGER sync_values_collaboration_records_update;
DROP TRIGGER sync_immutable_collaboration_records;
DROP TRIGGER sync_recreate_collaboration_records;
DROP TRIGGER sync_capture_collaboration_records_insert;
DROP TRIGGER sync_capture_collaboration_records_update;
DROP TRIGGER sync_capture_collaboration_records_delete;

CREATE TABLE collaboration_records_next (
  key TEXT PRIMARY KEY NOT NULL CHECK (length(key) <= 41),
  kind TEXT NOT NULL CHECK (kind IN ('issued', 'code', 'received', 'join', 'start')),
  record TEXT NOT NULL CHECK (length(record) BETWEEN 2 AND 16332),
  state TEXT NOT NULL CHECK (length(state) BETWEEN 2 AND 4096)
) STRICT;

INSERT INTO collaboration_records_next (key, kind, record, state)
SELECT key, kind, record, state FROM collaboration_records;

DROP TABLE collaboration_records;

ALTER TABLE collaboration_records_next RENAME TO collaboration_records;
CREATE TRIGGER sync_values_collaboration_records_insert
BEFORE INSERT ON collaboration_records
WHEN ((typeof(NEW.key) = 'text' AND instr(CAST(NEW.key AS BLOB), x'00') = 0 AND trim(NEW.key) <> '' AND length(CAST(NEW.key AS BLOB)) <= 128)
    AND (typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 8 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.record) = 'text' AND instr(CAST(NEW.record AS BLOB), x'00') = 0 AND length(NEW.record) <= 16332 AND length(CAST(NEW.record AS BLOB)) <= 262144)
    AND (typeof(NEW.state) = 'text' AND instr(CAST(NEW.state AS BLOB), x'00') = 0 AND length(NEW.state) <= 4096 AND length(CAST(NEW.state AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collaboration_records_update
BEFORE UPDATE OF kind, record, state ON collaboration_records
WHEN ((typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 8 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.record) = 'text' AND instr(CAST(NEW.record AS BLOB), x'00') = 0 AND length(NEW.record) <= 16332 AND length(CAST(NEW.record AS BLOB)) <= 262144)
    AND (typeof(NEW.state) = 'text' AND instr(CAST(NEW.state AS BLOB), x'00') = 0 AND length(NEW.state) <= 4096 AND length(CAST(NEW.state AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_collaboration_records
BEFORE UPDATE OF key, kind, record ON collaboration_records
WHEN OLD.key IS NOT NEW.key COLLATE BINARY
    OR ((OLD.kind IS NOT NEW.kind COLLATE BINARY OR OLD.record IS NOT NEW.record COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_collaboration_records
BEFORE INSERT ON collaboration_records
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 449 AND row_key = NEW.key)
    AND NOT EXISTS (SELECT 1 FROM collaboration_records WHERE key = NEW.key)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_collaboration_records_insert
AFTER INSERT ON collaboration_records
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (449, NEW.key, 3, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collaboration_records_update
AFTER UPDATE ON collaboration_records
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 449, NEW.key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.state IS NOT NEW.state COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_collaboration_records_delete
AFTER DELETE ON collaboration_records
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (449, OLD.key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

