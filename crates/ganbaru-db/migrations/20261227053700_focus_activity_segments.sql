-- A device publishes the phases of its open run with its activity, so the Calendar of its other
-- devices can draw the run before it closes and replicates.
ALTER TABLE pomodoro_device_activity ADD COLUMN segments_json TEXT;

DROP TRIGGER sync_values_pomodoro_device_activity_insert;
DROP TRIGGER sync_values_pomodoro_device_activity_update;
DROP TRIGGER sync_capture_pomodoro_device_activity_insert;
DROP TRIGGER sync_capture_pomodoro_device_activity_update;

CREATE TRIGGER sync_values_pomodoro_device_activity_insert
BEFORE INSERT ON pomodoro_device_activity
WHEN ((typeof(NEW.device_id) = 'text' AND instr(CAST(NEW.device_id AS BLOB), x'00') = 0 AND trim(NEW.device_id) <> '' AND length(CAST(NEW.device_id AS BLOB)) <= 128)
    AND (typeof(NEW.state) = 'text' AND instr(CAST(NEW.state AS BLOB), x'00') = 0 AND length(NEW.state) <= 32 AND length(CAST(NEW.state AS BLOB)) <= 262144)
    AND (NEW.run_id IS NULL OR (typeof(NEW.run_id) = 'text' AND instr(CAST(NEW.run_id AS BLOB), x'00') = 0 AND length(NEW.run_id) <= 128 AND length(CAST(NEW.run_id AS BLOB)) <= 262144))
    AND (NEW.occurrence_id IS NULL OR (typeof(NEW.occurrence_id) = 'text' AND instr(CAST(NEW.occurrence_id AS BLOB), x'00') = 0 AND length(NEW.occurrence_id) <= 262144 AND length(CAST(NEW.occurrence_id AS BLOB)) <= 262144))
    AND (NEW.event_title IS NULL OR (typeof(NEW.event_title) = 'text' AND instr(CAST(NEW.event_title AS BLOB), x'00') = 0 AND length(NEW.event_title) <= 262144 AND length(CAST(NEW.event_title AS BLOB)) <= 262144))
    AND (NEW.phase_started_at_ms IS NULL OR (typeof(NEW.phase_started_at_ms) = 'integer' AND NEW.phase_started_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (NEW.phase_ends_at_ms IS NULL OR (typeof(NEW.phase_ends_at_ms) = 'integer' AND NEW.phase_ends_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.expires_at_ms) = 'integer' AND NEW.expires_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (NEW.segments_json IS NULL OR (typeof(NEW.segments_json) = 'text' AND instr(CAST(NEW.segments_json AS BLOB), x'00') = 0 AND length(NEW.segments_json) <= 65536 AND length(CAST(NEW.segments_json AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_pomodoro_device_activity_update
BEFORE UPDATE OF state, run_id, occurrence_id, event_title, phase_started_at_ms, phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json ON pomodoro_device_activity
WHEN ((typeof(NEW.state) = 'text' AND instr(CAST(NEW.state AS BLOB), x'00') = 0 AND length(NEW.state) <= 32 AND length(CAST(NEW.state AS BLOB)) <= 262144)
    AND (NEW.run_id IS NULL OR (typeof(NEW.run_id) = 'text' AND instr(CAST(NEW.run_id AS BLOB), x'00') = 0 AND length(NEW.run_id) <= 128 AND length(CAST(NEW.run_id AS BLOB)) <= 262144))
    AND (NEW.occurrence_id IS NULL OR (typeof(NEW.occurrence_id) = 'text' AND instr(CAST(NEW.occurrence_id AS BLOB), x'00') = 0 AND length(NEW.occurrence_id) <= 262144 AND length(CAST(NEW.occurrence_id AS BLOB)) <= 262144))
    AND (NEW.event_title IS NULL OR (typeof(NEW.event_title) = 'text' AND instr(CAST(NEW.event_title AS BLOB), x'00') = 0 AND length(NEW.event_title) <= 262144 AND length(CAST(NEW.event_title AS BLOB)) <= 262144))
    AND (NEW.phase_started_at_ms IS NULL OR (typeof(NEW.phase_started_at_ms) = 'integer' AND NEW.phase_started_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (NEW.phase_ends_at_ms IS NULL OR (typeof(NEW.phase_ends_at_ms) = 'integer' AND NEW.phase_ends_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.expires_at_ms) = 'integer' AND NEW.expires_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (NEW.segments_json IS NULL OR (typeof(NEW.segments_json) = 'text' AND instr(CAST(NEW.segments_json AS BLOB), x'00') = 0 AND length(NEW.segments_json) <= 65536 AND length(CAST(NEW.segments_json AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_pomodoro_device_activity_insert
AFTER INSERT ON pomodoro_device_activity
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (227, NEW.device_id, 3, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_pomodoro_device_activity_update
AFTER UPDATE ON pomodoro_device_activity
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 227, NEW.device_id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.state IS NOT NEW.state COLLATE BINARY OR OLD.run_id IS NOT NEW.run_id COLLATE BINARY OR OLD.occurrence_id IS NOT NEW.occurrence_id COLLATE BINARY OR OLD.event_title IS NOT NEW.event_title COLLATE BINARY OR OLD.phase_started_at_ms IS NOT NEW.phase_started_at_ms OR OLD.phase_ends_at_ms IS NOT NEW.phase_ends_at_ms OR OLD.expires_at_ms IS NOT NEW.expires_at_ms OR OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 1 ELSE 0 END)
            | (CASE WHEN OLD.segments_json IS NOT NEW.segments_json COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
