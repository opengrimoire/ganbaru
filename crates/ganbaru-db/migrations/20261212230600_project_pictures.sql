-- Project groups and projects show initials on their color unless an uploaded image is set, so
-- the icon columns give way to an image with its visible crop. The crop is stored in ten
-- thousandths: the center as a part of each side and the zoom as a factor from one to four.
-- `image_enabled` keeps an image stored while the initials are shown. Uploaded icons are not
-- carried over.
DROP TRIGGER project_groups_icon_size_insert;
DROP TRIGGER project_groups_icon_size_update;
DROP TRIGGER projects_icon_size_insert;
DROP TRIGGER projects_icon_size_update;
DROP TRIGGER sync_values_project_groups_insert;
DROP TRIGGER sync_values_project_groups_update;
DROP TRIGGER sync_capture_project_groups_insert;
DROP TRIGGER sync_capture_project_groups_update;
DROP TRIGGER sync_values_projects_insert;
DROP TRIGGER sync_values_projects_update;
DROP TRIGGER sync_capture_projects_insert;
DROP TRIGGER sync_capture_projects_update;

ALTER TABLE project_groups DROP COLUMN icon_byte_size;
ALTER TABLE project_groups DROP COLUMN icon;
ALTER TABLE project_groups ADD COLUMN image_path TEXT
  CHECK (image_path IS NULL OR substr(image_path, 1, 14) = 'project-icons/');
ALTER TABLE project_groups ADD COLUMN image_byte_size INTEGER
  CHECK (
    (image_path IS NULL) = (image_byte_size IS NULL)
    AND (image_byte_size IS NULL OR image_byte_size BETWEEN 1 AND 3145728)
  );
ALTER TABLE project_groups ADD COLUMN image_center_x INTEGER NOT NULL DEFAULT 5000
  CHECK (image_center_x BETWEEN 0 AND 10000);
ALTER TABLE project_groups ADD COLUMN image_center_y INTEGER NOT NULL DEFAULT 5000
  CHECK (image_center_y BETWEEN 0 AND 10000);
ALTER TABLE project_groups ADD COLUMN image_zoom INTEGER NOT NULL DEFAULT 10000
  CHECK (image_zoom BETWEEN 10000 AND 40000);
ALTER TABLE project_groups ADD COLUMN image_enabled INTEGER NOT NULL DEFAULT 1
  CHECK (image_enabled IN (0, 1));

ALTER TABLE projects DROP COLUMN icon_byte_size;
ALTER TABLE projects DROP COLUMN icon;
ALTER TABLE projects ADD COLUMN image_path TEXT
  CHECK (image_path IS NULL OR substr(image_path, 1, 14) = 'project-icons/');
ALTER TABLE projects ADD COLUMN image_byte_size INTEGER
  CHECK (
    (image_path IS NULL) = (image_byte_size IS NULL)
    AND (image_byte_size IS NULL OR image_byte_size BETWEEN 1 AND 3145728)
  );
ALTER TABLE projects ADD COLUMN image_center_x INTEGER NOT NULL DEFAULT 5000
  CHECK (image_center_x BETWEEN 0 AND 10000);
ALTER TABLE projects ADD COLUMN image_center_y INTEGER NOT NULL DEFAULT 5000
  CHECK (image_center_y BETWEEN 0 AND 10000);
ALTER TABLE projects ADD COLUMN image_zoom INTEGER NOT NULL DEFAULT 10000
  CHECK (image_zoom BETWEEN 10000 AND 40000);
ALTER TABLE projects ADD COLUMN image_enabled INTEGER NOT NULL DEFAULT 1
  CHECK (image_enabled IN (0, 1));

CREATE TRIGGER sync_values_project_groups_insert
BEFORE INSERT ON project_groups
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 1000 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.image_path IS NULL OR (typeof(NEW.image_path) = 'text' AND instr(CAST(NEW.image_path AS BLOB), x'00') = 0 AND length(NEW.image_path) <= 500 AND length(CAST(NEW.image_path AS BLOB)) <= 262144))
    AND (NEW.image_byte_size IS NULL OR (typeof(NEW.image_byte_size) = 'integer' AND NEW.image_byte_size BETWEEN 1 AND 3145728))
    AND (typeof(NEW.image_center_x) = 'integer' AND NEW.image_center_x BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_center_y) = 'integer' AND NEW.image_center_y BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_zoom) = 'integer' AND NEW.image_zoom BETWEEN 10000 AND 40000)
    AND (typeof(NEW.image_enabled) = 'integer' AND NEW.image_enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_groups_update
BEFORE UPDATE OF created_at, name, color, order_key, updated_at, image_path, image_byte_size, image_center_x, image_center_y, image_zoom, image_enabled ON project_groups
WHEN ((typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 1000 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.image_path IS NULL OR (typeof(NEW.image_path) = 'text' AND instr(CAST(NEW.image_path AS BLOB), x'00') = 0 AND length(NEW.image_path) <= 500 AND length(CAST(NEW.image_path AS BLOB)) <= 262144))
    AND (NEW.image_byte_size IS NULL OR (typeof(NEW.image_byte_size) = 'integer' AND NEW.image_byte_size BETWEEN 1 AND 3145728))
    AND (typeof(NEW.image_center_x) = 'integer' AND NEW.image_center_x BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_center_y) = 'integer' AND NEW.image_center_y BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_zoom) = 'integer' AND NEW.image_zoom BETWEEN 10000 AND 40000)
    AND (typeof(NEW.image_enabled) = 'integer' AND NEW.image_enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_project_groups_insert
AFTER INSERT ON project_groups
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (96, NEW.id, 123, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_groups_update
AFTER UPDATE ON project_groups
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 96, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.color IS NOT NEW.color
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.order_key IS NOT NEW.order_key COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.image_path IS NOT NEW.image_path COLLATE BINARY OR OLD.image_byte_size IS NOT NEW.image_byte_size OR OLD.image_center_x IS NOT NEW.image_center_x OR OLD.image_center_y IS NOT NEW.image_center_y OR OLD.image_zoom IS NOT NEW.image_zoom OR OLD.image_enabled IS NOT NEW.image_enabled
                THEN 64 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_values_projects_insert
BEFORE INSERT ON projects
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 1000 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (NEW.default_event_duration_minutes IS NULL OR (typeof(NEW.default_event_duration_minutes) = 'integer' AND NEW.default_event_duration_minutes BETWEEN 1 AND 1440))
    AND (NEW.default_event_name IS NULL OR (typeof(NEW.default_event_name) = 'text' AND instr(CAST(NEW.default_event_name AS BLOB), x'00') = 0 AND length(NEW.default_event_name) <= 1000 AND length(CAST(NEW.default_event_name AS BLOB)) <= 262144))
    AND (typeof(NEW.default_event_time_mode) = 'text' AND instr(CAST(NEW.default_event_time_mode AS BLOB), x'00') = 0 AND length(NEW.default_event_time_mode) <= 32 AND length(CAST(NEW.default_event_time_mode AS BLOB)) <= 262144)
    AND (typeof(NEW.default_pomodoro_mode) = 'text' AND instr(CAST(NEW.default_pomodoro_mode AS BLOB), x'00') = 0 AND length(NEW.default_pomodoro_mode) <= 32 AND length(CAST(NEW.default_pomodoro_mode AS BLOB)) <= 262144)
    AND (NEW.default_pomodoro_preset_key IS NULL OR (typeof(NEW.default_pomodoro_preset_key) = 'text' AND instr(CAST(NEW.default_pomodoro_preset_key AS BLOB), x'00') = 0 AND length(NEW.default_pomodoro_preset_key) <= 32 AND length(CAST(NEW.default_pomodoro_preset_key AS BLOB)) <= 262144))
    AND (NEW.default_pomodoro_focus_minutes IS NULL OR (typeof(NEW.default_pomodoro_focus_minutes) = 'integer' AND NEW.default_pomodoro_focus_minutes BETWEEN 1 AND 120))
    AND (NEW.default_pomodoro_short_break_minutes IS NULL OR (typeof(NEW.default_pomodoro_short_break_minutes) = 'integer' AND NEW.default_pomodoro_short_break_minutes BETWEEN 1 AND 30))
    AND (NEW.default_pomodoro_long_break_minutes IS NULL OR (typeof(NEW.default_pomodoro_long_break_minutes) = 'integer' AND NEW.default_pomodoro_long_break_minutes BETWEEN 1 AND 60))
    AND (NEW.default_pomodoro_long_break_after_focus_count IS NULL OR (typeof(NEW.default_pomodoro_long_break_after_focus_count) = 'integer' AND NEW.default_pomodoro_long_break_after_focus_count BETWEEN 1 AND 12))
    AND (typeof(NEW.default_idle_settings_source) = 'text' AND instr(CAST(NEW.default_idle_settings_source AS BLOB), x'00') = 0 AND length(NEW.default_idle_settings_source) <= 32 AND length(CAST(NEW.default_idle_settings_source AS BLOB)) <= 262144)
    AND (typeof(NEW.default_idle_pause_enabled) = 'integer' AND NEW.default_idle_pause_enabled IN (0, 1))
    AND (typeof(NEW.default_idle_threshold_minutes) = 'integer' AND NEW.default_idle_threshold_minutes BETWEEN 1 AND 15)
    AND (NEW.focus_playlist_id IS NULL OR (typeof(NEW.focus_playlist_id) = 'text' AND instr(CAST(NEW.focus_playlist_id AS BLOB), x'00') = 0 AND length(NEW.focus_playlist_id) <= 128 AND length(CAST(NEW.focus_playlist_id AS BLOB)) <= 262144))
    AND (NEW.break_playlist_id IS NULL OR (typeof(NEW.break_playlist_id) = 'text' AND instr(CAST(NEW.break_playlist_id AS BLOB), x'00') = 0 AND length(NEW.break_playlist_id) <= 128 AND length(CAST(NEW.break_playlist_id AS BLOB)) <= 262144))
    AND (NEW.work_environment_id IS NULL OR (typeof(NEW.work_environment_id) = 'text' AND instr(CAST(NEW.work_environment_id AS BLOB), x'00') = 0 AND length(NEW.work_environment_id) <= 128 AND length(CAST(NEW.work_environment_id AS BLOB)) <= 262144))
    AND (NEW.blocker_ruleset_id IS NULL OR (typeof(NEW.blocker_ruleset_id) = 'text' AND instr(CAST(NEW.blocker_ruleset_id AS BLOB), x'00') = 0 AND length(NEW.blocker_ruleset_id) <= 128 AND length(CAST(NEW.blocker_ruleset_id AS BLOB)) <= 262144))
    AND (NEW.notes_default_open_mode IS NULL OR (typeof(NEW.notes_default_open_mode) = 'text' AND instr(CAST(NEW.notes_default_open_mode AS BLOB), x'00') = 0 AND length(NEW.notes_default_open_mode) <= 32 AND length(CAST(NEW.notes_default_open_mode AS BLOB)) <= 262144))
    AND (NEW.notes_history_retention_days IS NULL OR (typeof(NEW.notes_history_retention_days) = 'integer' AND NEW.notes_history_retention_days BETWEEN 0 AND 365))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.image_path IS NULL OR (typeof(NEW.image_path) = 'text' AND instr(CAST(NEW.image_path AS BLOB), x'00') = 0 AND length(NEW.image_path) <= 500 AND length(CAST(NEW.image_path AS BLOB)) <= 262144))
    AND (NEW.image_byte_size IS NULL OR (typeof(NEW.image_byte_size) = 'integer' AND NEW.image_byte_size BETWEEN 1 AND 3145728))
    AND (typeof(NEW.image_center_x) = 'integer' AND NEW.image_center_x BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_center_y) = 'integer' AND NEW.image_center_y BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_zoom) = 'integer' AND NEW.image_zoom BETWEEN 10000 AND 40000)
    AND (typeof(NEW.image_enabled) = 'integer' AND NEW.image_enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_projects_update
BEFORE UPDATE OF created_at, name, color, status, default_event_duration_minutes, default_event_name, default_event_time_mode, default_pomodoro_mode, default_pomodoro_preset_key, default_pomodoro_focus_minutes, default_pomodoro_short_break_minutes, default_pomodoro_long_break_minutes, default_pomodoro_long_break_after_focus_count, default_idle_settings_source, default_idle_pause_enabled, default_idle_threshold_minutes, focus_playlist_id, break_playlist_id, work_environment_id, blocker_ruleset_id, notes_default_open_mode, notes_history_retention_days, updated_at, image_path, image_byte_size, image_center_x, image_center_y, image_zoom, image_enabled ON projects
WHEN ((typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 1000 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (NEW.default_event_duration_minutes IS NULL OR (typeof(NEW.default_event_duration_minutes) = 'integer' AND NEW.default_event_duration_minutes BETWEEN 1 AND 1440))
    AND (NEW.default_event_name IS NULL OR (typeof(NEW.default_event_name) = 'text' AND instr(CAST(NEW.default_event_name AS BLOB), x'00') = 0 AND length(NEW.default_event_name) <= 1000 AND length(CAST(NEW.default_event_name AS BLOB)) <= 262144))
    AND (typeof(NEW.default_event_time_mode) = 'text' AND instr(CAST(NEW.default_event_time_mode AS BLOB), x'00') = 0 AND length(NEW.default_event_time_mode) <= 32 AND length(CAST(NEW.default_event_time_mode AS BLOB)) <= 262144)
    AND (typeof(NEW.default_pomodoro_mode) = 'text' AND instr(CAST(NEW.default_pomodoro_mode AS BLOB), x'00') = 0 AND length(NEW.default_pomodoro_mode) <= 32 AND length(CAST(NEW.default_pomodoro_mode AS BLOB)) <= 262144)
    AND (NEW.default_pomodoro_preset_key IS NULL OR (typeof(NEW.default_pomodoro_preset_key) = 'text' AND instr(CAST(NEW.default_pomodoro_preset_key AS BLOB), x'00') = 0 AND length(NEW.default_pomodoro_preset_key) <= 32 AND length(CAST(NEW.default_pomodoro_preset_key AS BLOB)) <= 262144))
    AND (NEW.default_pomodoro_focus_minutes IS NULL OR (typeof(NEW.default_pomodoro_focus_minutes) = 'integer' AND NEW.default_pomodoro_focus_minutes BETWEEN 1 AND 120))
    AND (NEW.default_pomodoro_short_break_minutes IS NULL OR (typeof(NEW.default_pomodoro_short_break_minutes) = 'integer' AND NEW.default_pomodoro_short_break_minutes BETWEEN 1 AND 30))
    AND (NEW.default_pomodoro_long_break_minutes IS NULL OR (typeof(NEW.default_pomodoro_long_break_minutes) = 'integer' AND NEW.default_pomodoro_long_break_minutes BETWEEN 1 AND 60))
    AND (NEW.default_pomodoro_long_break_after_focus_count IS NULL OR (typeof(NEW.default_pomodoro_long_break_after_focus_count) = 'integer' AND NEW.default_pomodoro_long_break_after_focus_count BETWEEN 1 AND 12))
    AND (typeof(NEW.default_idle_settings_source) = 'text' AND instr(CAST(NEW.default_idle_settings_source AS BLOB), x'00') = 0 AND length(NEW.default_idle_settings_source) <= 32 AND length(CAST(NEW.default_idle_settings_source AS BLOB)) <= 262144)
    AND (typeof(NEW.default_idle_pause_enabled) = 'integer' AND NEW.default_idle_pause_enabled IN (0, 1))
    AND (typeof(NEW.default_idle_threshold_minutes) = 'integer' AND NEW.default_idle_threshold_minutes BETWEEN 1 AND 15)
    AND (NEW.focus_playlist_id IS NULL OR (typeof(NEW.focus_playlist_id) = 'text' AND instr(CAST(NEW.focus_playlist_id AS BLOB), x'00') = 0 AND length(NEW.focus_playlist_id) <= 128 AND length(CAST(NEW.focus_playlist_id AS BLOB)) <= 262144))
    AND (NEW.break_playlist_id IS NULL OR (typeof(NEW.break_playlist_id) = 'text' AND instr(CAST(NEW.break_playlist_id AS BLOB), x'00') = 0 AND length(NEW.break_playlist_id) <= 128 AND length(CAST(NEW.break_playlist_id AS BLOB)) <= 262144))
    AND (NEW.work_environment_id IS NULL OR (typeof(NEW.work_environment_id) = 'text' AND instr(CAST(NEW.work_environment_id AS BLOB), x'00') = 0 AND length(NEW.work_environment_id) <= 128 AND length(CAST(NEW.work_environment_id AS BLOB)) <= 262144))
    AND (NEW.blocker_ruleset_id IS NULL OR (typeof(NEW.blocker_ruleset_id) = 'text' AND instr(CAST(NEW.blocker_ruleset_id AS BLOB), x'00') = 0 AND length(NEW.blocker_ruleset_id) <= 128 AND length(CAST(NEW.blocker_ruleset_id AS BLOB)) <= 262144))
    AND (NEW.notes_default_open_mode IS NULL OR (typeof(NEW.notes_default_open_mode) = 'text' AND instr(CAST(NEW.notes_default_open_mode AS BLOB), x'00') = 0 AND length(NEW.notes_default_open_mode) <= 32 AND length(CAST(NEW.notes_default_open_mode AS BLOB)) <= 262144))
    AND (NEW.notes_history_retention_days IS NULL OR (typeof(NEW.notes_history_retention_days) = 'integer' AND NEW.notes_history_retention_days BETWEEN 0 AND 365))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.image_path IS NULL OR (typeof(NEW.image_path) = 'text' AND instr(CAST(NEW.image_path AS BLOB), x'00') = 0 AND length(NEW.image_path) <= 500 AND length(CAST(NEW.image_path AS BLOB)) <= 262144))
    AND (NEW.image_byte_size IS NULL OR (typeof(NEW.image_byte_size) = 'integer' AND NEW.image_byte_size BETWEEN 1 AND 3145728))
    AND (typeof(NEW.image_center_x) = 'integer' AND NEW.image_center_x BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_center_y) = 'integer' AND NEW.image_center_y BETWEEN 0 AND 10000)
    AND (typeof(NEW.image_zoom) = 'integer' AND NEW.image_zoom BETWEEN 10000 AND 40000)
    AND (typeof(NEW.image_enabled) = 'integer' AND NEW.image_enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_projects_insert
AFTER INSERT ON projects
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (97, NEW.id, 131029, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_projects_update
AFTER UPDATE ON projects
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 97, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.color IS NOT NEW.color
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.status IS NOT NEW.status COLLATE BINARY
                THEN 64 ELSE 0 END)
            | (CASE WHEN OLD.default_event_duration_minutes IS NOT NEW.default_event_duration_minutes OR OLD.default_event_name IS NOT NEW.default_event_name COLLATE BINARY OR OLD.default_event_time_mode IS NOT NEW.default_event_time_mode COLLATE BINARY
                THEN 128 ELSE 0 END)
            | (CASE WHEN OLD.default_pomodoro_mode IS NOT NEW.default_pomodoro_mode COLLATE BINARY OR OLD.default_pomodoro_preset_key IS NOT NEW.default_pomodoro_preset_key COLLATE BINARY OR OLD.default_pomodoro_focus_minutes IS NOT NEW.default_pomodoro_focus_minutes OR OLD.default_pomodoro_short_break_minutes IS NOT NEW.default_pomodoro_short_break_minutes OR OLD.default_pomodoro_long_break_minutes IS NOT NEW.default_pomodoro_long_break_minutes OR OLD.default_pomodoro_long_break_after_focus_count IS NOT NEW.default_pomodoro_long_break_after_focus_count
                THEN 256 ELSE 0 END)
            | (CASE WHEN OLD.default_idle_settings_source IS NOT NEW.default_idle_settings_source COLLATE BINARY OR OLD.default_idle_pause_enabled IS NOT NEW.default_idle_pause_enabled OR OLD.default_idle_threshold_minutes IS NOT NEW.default_idle_threshold_minutes
                THEN 512 ELSE 0 END)
            | (CASE WHEN OLD.focus_playlist_id IS NOT NEW.focus_playlist_id COLLATE BINARY
                THEN 1024 ELSE 0 END)
            | (CASE WHEN OLD.break_playlist_id IS NOT NEW.break_playlist_id COLLATE BINARY
                THEN 2048 ELSE 0 END)
            | (CASE WHEN OLD.work_environment_id IS NOT NEW.work_environment_id COLLATE BINARY
                THEN 4096 ELSE 0 END)
            | (CASE WHEN OLD.blocker_ruleset_id IS NOT NEW.blocker_ruleset_id COLLATE BINARY
                THEN 8192 ELSE 0 END)
            | (CASE WHEN OLD.notes_default_open_mode IS NOT NEW.notes_default_open_mode COLLATE BINARY OR OLD.notes_history_retention_days IS NOT NEW.notes_history_retention_days
                THEN 16384 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 32768 ELSE 0 END)
            | (CASE WHEN OLD.image_path IS NOT NEW.image_path COLLATE BINARY OR OLD.image_byte_size IS NOT NEW.image_byte_size OR OLD.image_center_x IS NOT NEW.image_center_x OR OLD.image_center_y IS NOT NEW.image_center_y OR OLD.image_zoom IS NOT NEW.image_zoom OR OLD.image_enabled IS NOT NEW.image_enabled
                THEN 65536 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
