CREATE TABLE distractions_device_apps (
  device_id TEXT PRIMARY KEY,
  apps_json TEXT NOT NULL
);

CREATE TRIGGER sync_values_distractions_device_apps_insert
BEFORE INSERT ON distractions_device_apps
WHEN ((typeof(NEW.device_id) = 'text' AND instr(CAST(NEW.device_id AS BLOB), x'00') = 0 AND trim(NEW.device_id) <> '' AND length(CAST(NEW.device_id AS BLOB)) <= 128)
    AND (typeof(NEW.apps_json) = 'text' AND instr(CAST(NEW.apps_json AS BLOB), x'00') = 0 AND length(NEW.apps_json) <= 131072 AND length(CAST(NEW.apps_json AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_distractions_device_apps_update
BEFORE UPDATE OF apps_json ON distractions_device_apps
WHEN ((typeof(NEW.apps_json) = 'text' AND instr(CAST(NEW.apps_json AS BLOB), x'00') = 0 AND length(NEW.apps_json) <= 131072 AND length(CAST(NEW.apps_json AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_distractions_device_apps
BEFORE UPDATE OF device_id ON distractions_device_apps
WHEN OLD.device_id IS NOT NEW.device_id COLLATE BINARY
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_distractions_device_apps
BEFORE INSERT ON distractions_device_apps
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 280 AND row_key = NEW.device_id)
    AND NOT EXISTS (SELECT 1 FROM distractions_device_apps WHERE device_id = NEW.device_id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_distractions_device_apps_insert
AFTER INSERT ON distractions_device_apps
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (280, NEW.device_id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_distractions_device_apps_update
AFTER UPDATE ON distractions_device_apps
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 280, NEW.device_id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.apps_json IS NOT NEW.apps_json COLLATE BINARY
                THEN 1 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_distractions_device_apps_delete
AFTER DELETE ON distractions_device_apps
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (280, OLD.device_id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
