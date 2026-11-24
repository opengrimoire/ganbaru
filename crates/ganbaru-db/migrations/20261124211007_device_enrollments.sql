-- Device enrollment requests (sync table 448). A desktop that holds the person key writes the
-- charter of a shared space and a person-signed certificate for each device of the person the
-- space lacks; the device writes back its signed person device proposal, which an enrolled
-- sibling forwards to the space's anchor. Values are lowercase hex of the contract encodings.

CREATE TABLE device_enrollments (
  key TEXT PRIMARY KEY NOT NULL CHECK (length(key) = 64),
  charter TEXT NOT NULL CHECK (length(charter) BETWEEN 2 AND 1178),
  certificate TEXT NOT NULL CHECK (length(certificate) BETWEEN 2 AND 726),
  proposal TEXT CHECK (proposal IS NULL OR length(proposal) BETWEEN 2 AND 33970)
) STRICT;

CREATE TRIGGER sync_values_device_enrollments_insert
BEFORE INSERT ON device_enrollments
WHEN ((typeof(NEW.key) = 'text' AND instr(CAST(NEW.key AS BLOB), x'00') = 0 AND trim(NEW.key) <> '' AND length(CAST(NEW.key AS BLOB)) <= 128)
    AND (typeof(NEW.charter) = 'text' AND instr(CAST(NEW.charter AS BLOB), x'00') = 0 AND length(NEW.charter) <= 1178 AND length(CAST(NEW.charter AS BLOB)) <= 262144)
    AND (typeof(NEW.certificate) = 'text' AND instr(CAST(NEW.certificate AS BLOB), x'00') = 0 AND length(NEW.certificate) <= 726 AND length(CAST(NEW.certificate AS BLOB)) <= 262144)
    AND (NEW.proposal IS NULL OR (typeof(NEW.proposal) = 'text' AND instr(CAST(NEW.proposal AS BLOB), x'00') = 0 AND length(NEW.proposal) <= 33970 AND length(CAST(NEW.proposal AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_device_enrollments_update
BEFORE UPDATE OF charter, certificate, proposal ON device_enrollments
WHEN ((typeof(NEW.charter) = 'text' AND instr(CAST(NEW.charter AS BLOB), x'00') = 0 AND length(NEW.charter) <= 1178 AND length(CAST(NEW.charter AS BLOB)) <= 262144)
    AND (typeof(NEW.certificate) = 'text' AND instr(CAST(NEW.certificate AS BLOB), x'00') = 0 AND length(NEW.certificate) <= 726 AND length(CAST(NEW.certificate AS BLOB)) <= 262144)
    AND (NEW.proposal IS NULL OR (typeof(NEW.proposal) = 'text' AND instr(CAST(NEW.proposal AS BLOB), x'00') = 0 AND length(NEW.proposal) <= 33970 AND length(CAST(NEW.proposal AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_device_enrollments
BEFORE UPDATE OF key ON device_enrollments
WHEN OLD.key IS NOT NEW.key COLLATE BINARY
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_device_enrollments_insert
AFTER INSERT ON device_enrollments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (448, NEW.key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_device_enrollments_update
AFTER UPDATE ON device_enrollments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 448, NEW.key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.charter IS NOT NEW.charter COLLATE BINARY OR OLD.certificate IS NOT NEW.certificate COLLATE BINARY
                THEN 1 ELSE 0 END)
            | (CASE WHEN OLD.proposal IS NOT NEW.proposal COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_device_enrollments_delete
AFTER DELETE ON device_enrollments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (448, OLD.key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
