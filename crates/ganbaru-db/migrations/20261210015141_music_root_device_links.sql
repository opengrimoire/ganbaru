-- Which devices link a folder to each Music root, so every device can list local sources under
-- the device whose folder they come from. The folder path stays in device-local app state; only
-- the device a row names writes it, and unlinking clears `linked` instead of deleting the row.
CREATE TABLE music_root_device_links (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 128),
  device_id TEXT NOT NULL CHECK (length(trim(device_id)) BETWEEN 1 AND 128),
  root_id TEXT NOT NULL REFERENCES music_local_roots(id) ON DELETE CASCADE,
  linked INTEGER NOT NULL CHECK (linked IN (0, 1)),
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0)
) STRICT;

CREATE INDEX idx_music_root_device_links_root ON music_root_device_links(root_id);

-- Sync triggers rendered from the vault manifest.
CREATE TRIGGER sync_values_music_root_device_links_insert
BEFORE INSERT ON music_root_device_links
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.device_id) = 'text' AND instr(CAST(NEW.device_id AS BLOB), x'00') = 0 AND length(trim(NEW.device_id)) BETWEEN 1 AND 128 AND length(CAST(NEW.device_id AS BLOB)) <= 262144)
    AND (NEW.root_id IS NULL OR (typeof(NEW.root_id) = 'text' AND instr(CAST(NEW.root_id AS BLOB), x'00') = 0 AND trim(NEW.root_id) <> '' AND length(CAST(NEW.root_id AS BLOB)) <= 128))
    AND (typeof(NEW.linked) = 'integer' AND NEW.linked IN (0, 1))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_root_device_links_update
BEFORE UPDATE OF device_id, root_id, linked, updated_at_ms ON music_root_device_links
WHEN ((typeof(NEW.device_id) = 'text' AND instr(CAST(NEW.device_id AS BLOB), x'00') = 0 AND length(trim(NEW.device_id)) BETWEEN 1 AND 128 AND length(CAST(NEW.device_id AS BLOB)) <= 262144)
    AND (NEW.root_id IS NULL OR (typeof(NEW.root_id) = 'text' AND instr(CAST(NEW.root_id AS BLOB), x'00') = 0 AND trim(NEW.root_id) <> '' AND length(CAST(NEW.root_id AS BLOB)) <= 128))
    AND (typeof(NEW.linked) = 'integer' AND NEW.linked IN (0, 1))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_music_root_device_links
BEFORE UPDATE OF id, device_id, root_id ON music_root_device_links
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.device_id IS NOT NEW.device_id COLLATE BINARY OR OLD.root_id IS NOT NEW.root_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_music_root_device_links
BEFORE INSERT ON music_root_device_links
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 63 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM music_root_device_links WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_music_root_device_links_insert
AFTER INSERT ON music_root_device_links
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (63, NEW.id, 3, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_root_device_links_update
AFTER UPDATE ON music_root_device_links
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 63, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.linked IS NOT NEW.linked OR OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_root_device_links_delete
AFTER DELETE ON music_root_device_links
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (63, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
