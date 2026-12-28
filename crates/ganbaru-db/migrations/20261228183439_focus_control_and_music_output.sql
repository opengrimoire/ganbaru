-- A device can ask the device that executes a Focus run to act on it, a device publishes what
-- others need to follow its run, and an event names the kind of device that plays its music.

-- One row per requesting device. A null request_id means that no request is pending.
CREATE TABLE pomodoro_control_requests (
  device_id TEXT PRIMARY KEY,
  request_id TEXT,
  target_device_id TEXT,
  run_id TEXT,
  intent TEXT CHECK (intent IS NULL OR intent IN (
    'pause', 'resume', 'stop', 'advance', 'skip_break', 'extend_break', 'extend_focus'
  )),
  seconds INTEGER CHECK (seconds IS NULL OR seconds >= 0),
  seen_updated_at_ms INTEGER CHECK (seen_updated_at_ms IS NULL OR seen_updated_at_ms >= 0),
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms >= 0),
  CHECK (
    (request_id IS NULL AND target_device_id IS NULL AND run_id IS NULL AND intent IS NULL
      AND seconds IS NULL AND seen_updated_at_ms IS NULL)
    OR (request_id IS NOT NULL AND target_device_id IS NOT NULL AND run_id IS NOT NULL
      AND intent IS NOT NULL AND seen_updated_at_ms IS NOT NULL)
  )
);

ALTER TABLE pomodoro_device_activity ADD COLUMN companion_json TEXT;

-- Null means desktop.
ALTER TABLE calendar_events ADD COLUMN music_output_device TEXT
  CHECK (music_output_device IS NULL OR music_output_device IN ('desktop', 'mobile'));
ALTER TABLE calendar_event_archives ADD COLUMN music_output_device TEXT
  CHECK (music_output_device IS NULL OR music_output_device IN ('desktop', 'mobile'));

DROP TRIGGER sync_values_pomodoro_device_activity_insert;
DROP TRIGGER sync_values_pomodoro_device_activity_update;
DROP TRIGGER sync_capture_pomodoro_device_activity_insert;
DROP TRIGGER sync_capture_pomodoro_device_activity_update;
DROP TRIGGER sync_values_calendar_events_insert;
DROP TRIGGER sync_values_calendar_events_update;
DROP TRIGGER sync_capture_calendar_events_insert;
DROP TRIGGER sync_capture_calendar_events_update;
DROP TRIGGER sync_values_calendar_event_archives_insert;
DROP TRIGGER sync_values_calendar_event_archives_update;
DROP TRIGGER sync_capture_calendar_event_archives_insert;
DROP TRIGGER sync_capture_calendar_event_archives_update;

CREATE TRIGGER sync_values_calendar_events_insert
BEFORE INSERT ON calendar_events
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (NEW.source_uid IS NULL OR (typeof(NEW.source_uid) = 'text' AND instr(CAST(NEW.source_uid AS BLOB), x'00') = 0 AND length(NEW.source_uid) <= 262144 AND length(CAST(NEW.source_uid AS BLOB)) <= 262144))
    AND (NEW.icalendar_component_id IS NULL OR (typeof(NEW.icalendar_component_id) = 'text' AND instr(CAST(NEW.icalendar_component_id AS BLOB), x'00') = 0 AND trim(NEW.icalendar_component_id) <> '' AND length(CAST(NEW.icalendar_component_id AS BLOB)) <= 128))
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 262144 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.description) = 'text' AND instr(CAST(NEW.description AS BLOB), x'00') = 0 AND length(NEW.description) <= 262144 AND length(CAST(NEW.description AS BLOB)) <= 262144)
    AND (typeof(NEW.start_time) = 'text' AND instr(CAST(NEW.start_time AS BLOB), x'00') = 0 AND length(trim(NEW.start_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.start_time AS BLOB)) <= 262144)
    AND (typeof(NEW.end_time) = 'text' AND instr(CAST(NEW.end_time AS BLOB), x'00') = 0 AND length(trim(NEW.end_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.end_time AS BLOB)) <= 262144)
    AND (typeof(NEW.timezone) = 'text' AND instr(CAST(NEW.timezone AS BLOB), x'00') = 0 AND length(trim(NEW.timezone)) BETWEEN 1 AND 262144 AND length(CAST(NEW.timezone AS BLOB)) <= 262144)
    AND (typeof(NEW.all_day) = 'integer' AND NEW.all_day IN (0, 1))
    AND (NEW.rrule IS NULL OR (typeof(NEW.rrule) = 'text' AND instr(CAST(NEW.rrule AS BLOB), x'00') = 0 AND length(NEW.rrule) <= 262144 AND length(CAST(NEW.rrule AS BLOB)) <= 262144))
    AND (NEW.repeat_until IS NULL OR (typeof(NEW.repeat_until) = 'text' AND instr(CAST(NEW.repeat_until AS BLOB), x'00') = 0 AND length(NEW.repeat_until) <= 262144 AND length(CAST(NEW.repeat_until AS BLOB)) <= 262144))
    AND (NEW.calendar_id IS NULL OR (typeof(NEW.calendar_id) = 'text' AND instr(CAST(NEW.calendar_id AS BLOB), x'00') = 0 AND trim(NEW.calendar_id) <> '' AND length(CAST(NEW.calendar_id AS BLOB)) <= 128))
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))
    AND (typeof(NEW.location) = 'text' AND instr(CAST(NEW.location AS BLOB), x'00') = 0 AND length(NEW.location) <= 262144 AND length(CAST(NEW.location AS BLOB)) <= 262144)
    AND (NEW.geo_lat IS NULL OR (typeof(NEW.geo_lat) = 'integer' AND NEW.geo_lat BETWEEN -90000000 AND 90000000))
    AND (NEW.geo_lng IS NULL OR (typeof(NEW.geo_lng) = 'integer' AND NEW.geo_lng BETWEEN -180000000 AND 180000000))
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.transparency) = 'text' AND instr(CAST(NEW.transparency AS BLOB), x'00') = 0 AND length(NEW.transparency) <= 32 AND length(CAST(NEW.transparency AS BLOB)) <= 262144)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (typeof(NEW.visibility) = 'text' AND instr(CAST(NEW.visibility AS BLOB), x'00') = 0 AND length(NEW.visibility) <= 32 AND length(CAST(NEW.visibility AS BLOB)) <= 262144)
    AND (NEW.priority IS NULL OR (typeof(NEW.priority) = 'integer' AND NEW.priority BETWEEN 0 AND 9))
    AND (typeof(NEW.url) = 'text' AND instr(CAST(NEW.url AS BLOB), x'00') = 0 AND length(NEW.url) <= 262144 AND length(CAST(NEW.url AS BLOB)) <= 262144)
    AND (typeof(NEW.meeting_enabled) = 'integer' AND NEW.meeting_enabled IN (0, 1))
    AND (typeof(NEW.guest_can_modify) = 'integer' AND NEW.guest_can_modify IN (0, 1))
    AND (typeof(NEW.guest_can_invite_others) = 'integer' AND NEW.guest_can_invite_others IN (0, 1))
    AND (typeof(NEW.guest_can_see_other_guests) = 'integer' AND NEW.guest_can_see_other_guests IN (0, 1))
    AND (NEW.local_rsvp_status IS NULL OR (typeof(NEW.local_rsvp_status) = 'text' AND instr(CAST(NEW.local_rsvp_status AS BLOB), x'00') = 0 AND length(NEW.local_rsvp_status) <= 32 AND length(CAST(NEW.local_rsvp_status AS BLOB)) <= 262144))
    AND (typeof(NEW.sequence) = 'integer' AND NEW.sequence BETWEEN 0 AND 9223372036854775807)
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 262144 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (NEW.environment_id IS NULL OR (typeof(NEW.environment_id) = 'text' AND instr(CAST(NEW.environment_id AS BLOB), x'00') = 0 AND length(NEW.environment_id) <= 262144 AND length(CAST(NEW.environment_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND trim(NEW.project_group_id) <> '' AND length(CAST(NEW.project_group_id AS BLOB)) <= 128))
    AND (NEW.music_output_device IS NULL OR (typeof(NEW.music_output_device) = 'text' AND instr(CAST(NEW.music_output_device AS BLOB), x'00') = 0 AND length(NEW.music_output_device) <= 32 AND length(CAST(NEW.music_output_device AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_calendar_events_update
BEFORE UPDATE OF created_at, source_uid, icalendar_component_id, title, description, start_time, end_time, timezone, all_day, rrule, repeat_until, calendar_id, project_id, location, geo_lat, geo_lng, color, transparency, status, visibility, priority, url, meeting_enabled, guest_can_modify, guest_can_invite_others, guest_can_see_other_guests, local_rsvp_status, sequence, playlist_id, environment_id, updated_at, project_group_id, music_output_device ON calendar_events
WHEN ((typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (NEW.source_uid IS NULL OR (typeof(NEW.source_uid) = 'text' AND instr(CAST(NEW.source_uid AS BLOB), x'00') = 0 AND length(NEW.source_uid) <= 262144 AND length(CAST(NEW.source_uid AS BLOB)) <= 262144))
    AND (NEW.icalendar_component_id IS NULL OR (typeof(NEW.icalendar_component_id) = 'text' AND instr(CAST(NEW.icalendar_component_id AS BLOB), x'00') = 0 AND trim(NEW.icalendar_component_id) <> '' AND length(CAST(NEW.icalendar_component_id AS BLOB)) <= 128))
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 262144 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.description) = 'text' AND instr(CAST(NEW.description AS BLOB), x'00') = 0 AND length(NEW.description) <= 262144 AND length(CAST(NEW.description AS BLOB)) <= 262144)
    AND (typeof(NEW.start_time) = 'text' AND instr(CAST(NEW.start_time AS BLOB), x'00') = 0 AND length(trim(NEW.start_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.start_time AS BLOB)) <= 262144)
    AND (typeof(NEW.end_time) = 'text' AND instr(CAST(NEW.end_time AS BLOB), x'00') = 0 AND length(trim(NEW.end_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.end_time AS BLOB)) <= 262144)
    AND (typeof(NEW.timezone) = 'text' AND instr(CAST(NEW.timezone AS BLOB), x'00') = 0 AND length(trim(NEW.timezone)) BETWEEN 1 AND 262144 AND length(CAST(NEW.timezone AS BLOB)) <= 262144)
    AND (typeof(NEW.all_day) = 'integer' AND NEW.all_day IN (0, 1))
    AND (NEW.rrule IS NULL OR (typeof(NEW.rrule) = 'text' AND instr(CAST(NEW.rrule AS BLOB), x'00') = 0 AND length(NEW.rrule) <= 262144 AND length(CAST(NEW.rrule AS BLOB)) <= 262144))
    AND (NEW.repeat_until IS NULL OR (typeof(NEW.repeat_until) = 'text' AND instr(CAST(NEW.repeat_until AS BLOB), x'00') = 0 AND length(NEW.repeat_until) <= 262144 AND length(CAST(NEW.repeat_until AS BLOB)) <= 262144))
    AND (NEW.calendar_id IS NULL OR (typeof(NEW.calendar_id) = 'text' AND instr(CAST(NEW.calendar_id AS BLOB), x'00') = 0 AND trim(NEW.calendar_id) <> '' AND length(CAST(NEW.calendar_id AS BLOB)) <= 128))
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))
    AND (typeof(NEW.location) = 'text' AND instr(CAST(NEW.location AS BLOB), x'00') = 0 AND length(NEW.location) <= 262144 AND length(CAST(NEW.location AS BLOB)) <= 262144)
    AND (NEW.geo_lat IS NULL OR (typeof(NEW.geo_lat) = 'integer' AND NEW.geo_lat BETWEEN -90000000 AND 90000000))
    AND (NEW.geo_lng IS NULL OR (typeof(NEW.geo_lng) = 'integer' AND NEW.geo_lng BETWEEN -180000000 AND 180000000))
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.transparency) = 'text' AND instr(CAST(NEW.transparency AS BLOB), x'00') = 0 AND length(NEW.transparency) <= 32 AND length(CAST(NEW.transparency AS BLOB)) <= 262144)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (typeof(NEW.visibility) = 'text' AND instr(CAST(NEW.visibility AS BLOB), x'00') = 0 AND length(NEW.visibility) <= 32 AND length(CAST(NEW.visibility AS BLOB)) <= 262144)
    AND (NEW.priority IS NULL OR (typeof(NEW.priority) = 'integer' AND NEW.priority BETWEEN 0 AND 9))
    AND (typeof(NEW.url) = 'text' AND instr(CAST(NEW.url AS BLOB), x'00') = 0 AND length(NEW.url) <= 262144 AND length(CAST(NEW.url AS BLOB)) <= 262144)
    AND (typeof(NEW.meeting_enabled) = 'integer' AND NEW.meeting_enabled IN (0, 1))
    AND (typeof(NEW.guest_can_modify) = 'integer' AND NEW.guest_can_modify IN (0, 1))
    AND (typeof(NEW.guest_can_invite_others) = 'integer' AND NEW.guest_can_invite_others IN (0, 1))
    AND (typeof(NEW.guest_can_see_other_guests) = 'integer' AND NEW.guest_can_see_other_guests IN (0, 1))
    AND (NEW.local_rsvp_status IS NULL OR (typeof(NEW.local_rsvp_status) = 'text' AND instr(CAST(NEW.local_rsvp_status AS BLOB), x'00') = 0 AND length(NEW.local_rsvp_status) <= 32 AND length(CAST(NEW.local_rsvp_status AS BLOB)) <= 262144))
    AND (typeof(NEW.sequence) = 'integer' AND NEW.sequence BETWEEN 0 AND 9223372036854775807)
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 262144 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (NEW.environment_id IS NULL OR (typeof(NEW.environment_id) = 'text' AND instr(CAST(NEW.environment_id AS BLOB), x'00') = 0 AND length(NEW.environment_id) <= 262144 AND length(CAST(NEW.environment_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND trim(NEW.project_group_id) <> '' AND length(CAST(NEW.project_group_id AS BLOB)) <= 128))
    AND (NEW.music_output_device IS NULL OR (typeof(NEW.music_output_device) = 'text' AND instr(CAST(NEW.music_output_device AS BLOB), x'00') = 0 AND length(NEW.music_output_device) <= 32 AND length(CAST(NEW.music_output_device AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_calendar_events_insert
AFTER INSERT ON calendar_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (163, NEW.id, 536870911, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = CASE WHEN held_until_ms IS NULL THEN 1 ELSE created END, deleted = 0,
        held_until_ms = NULL;
END;

CREATE TRIGGER sync_capture_calendar_events_update
AFTER UPDATE ON calendar_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 163, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.source_uid IS NOT NEW.source_uid COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.icalendar_component_id IS NOT NEW.icalendar_component_id COLLATE BINARY
                AND NOT (NEW.icalendar_component_id IS NULL AND NOT EXISTS (SELECT 1 FROM icalendar_components WHERE id = OLD.icalendar_component_id))
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.title IS NOT NEW.title COLLATE BINARY
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.description IS NOT NEW.description COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.start_time IS NOT NEW.start_time COLLATE BINARY OR OLD.end_time IS NOT NEW.end_time COLLATE BINARY OR OLD.timezone IS NOT NEW.timezone COLLATE BINARY OR OLD.all_day IS NOT NEW.all_day OR OLD.rrule IS NOT NEW.rrule COLLATE BINARY OR OLD.repeat_until IS NOT NEW.repeat_until COLLATE BINARY
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.calendar_id IS NOT NEW.calendar_id COLLATE BINARY
                AND NOT (NEW.calendar_id IS NULL AND NOT EXISTS (SELECT 1 FROM calendars WHERE id = OLD.calendar_id))
                THEN 64 ELSE 0 END)
            | (CASE WHEN OLD.project_id IS NOT NEW.project_id COLLATE BINARY
                AND NOT (NEW.project_id IS NULL AND NOT EXISTS (SELECT 1 FROM projects WHERE id = OLD.project_id))
                THEN 128 ELSE 0 END)
            | (CASE WHEN OLD.location IS NOT NEW.location COLLATE BINARY OR OLD.geo_lat IS NOT NEW.geo_lat OR OLD.geo_lng IS NOT NEW.geo_lng
                THEN 256 ELSE 0 END)
            | (CASE WHEN OLD.color IS NOT NEW.color
                THEN 512 ELSE 0 END)
            | (CASE WHEN OLD.transparency IS NOT NEW.transparency COLLATE BINARY OR OLD.status IS NOT NEW.status COLLATE BINARY
                THEN 1024 ELSE 0 END)
            | (CASE WHEN OLD.visibility IS NOT NEW.visibility COLLATE BINARY
                THEN 2048 ELSE 0 END)
            | (CASE WHEN OLD.priority IS NOT NEW.priority
                THEN 4096 ELSE 0 END)
            | (CASE WHEN OLD.url IS NOT NEW.url COLLATE BINARY OR OLD.meeting_enabled IS NOT NEW.meeting_enabled
                THEN 8192 ELSE 0 END)
            | (CASE WHEN OLD.guest_can_modify IS NOT NEW.guest_can_modify OR OLD.guest_can_invite_others IS NOT NEW.guest_can_invite_others OR OLD.guest_can_see_other_guests IS NOT NEW.guest_can_see_other_guests
                THEN 16384 ELSE 0 END)
            | (CASE WHEN OLD.local_rsvp_status IS NOT NEW.local_rsvp_status COLLATE BINARY
                THEN 32768 ELSE 0 END)
            | (CASE WHEN OLD.sequence IS NOT NEW.sequence
                THEN 65536 ELSE 0 END)
            | (CASE WHEN OLD.playlist_id IS NOT NEW.playlist_id COLLATE BINARY
                THEN 131072 ELSE 0 END)
            | (CASE WHEN OLD.environment_id IS NOT NEW.environment_id COLLATE BINARY
                THEN 262144 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 67108864 ELSE 0 END)
            | (CASE WHEN OLD.project_group_id IS NOT NEW.project_group_id COLLATE BINARY
                AND NOT (NEW.project_group_id IS NULL AND NOT EXISTS (SELECT 1 FROM project_groups WHERE id = OLD.project_group_id))
                THEN 134217728 ELSE 0 END)
            | (CASE WHEN OLD.music_output_device IS NOT NEW.music_output_device COLLATE BINARY
                THEN 268435456 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_values_calendar_event_archives_insert
BEFORE INSERT ON calendar_event_archives
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.source_event_id) = 'text' AND instr(CAST(NEW.source_event_id AS BLOB), x'00') = 0 AND length(trim(NEW.source_event_id)) BETWEEN 1 AND 262144 AND length(CAST(NEW.source_event_id AS BLOB)) <= 262144)
    AND (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64)
    AND (NEW.original_occurrence_id IS NULL OR (typeof(NEW.original_occurrence_id) = 'text' AND instr(CAST(NEW.original_occurrence_id AS BLOB), x'00') = 0 AND length(NEW.original_occurrence_id) <= 262144 AND length(CAST(NEW.original_occurrence_id AS BLOB)) <= 262144))
    AND (NEW.recurrence_date IS NULL OR (typeof(NEW.recurrence_date) = 'text' AND instr(CAST(NEW.recurrence_date AS BLOB), x'00') = 0 AND length(NEW.recurrence_date) <= 262144 AND length(CAST(NEW.recurrence_date AS BLOB)) <= 262144))
    AND (typeof(NEW.calendar_id) = 'text' AND instr(CAST(NEW.calendar_id AS BLOB), x'00') = 0 AND length(trim(NEW.calendar_id)) BETWEEN 1 AND 262144 AND length(CAST(NEW.calendar_id AS BLOB)) <= 262144)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND length(NEW.project_id) <= 262144 AND length(CAST(NEW.project_id AS BLOB)) <= 262144))
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 262144 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (NEW.environment_id IS NULL OR (typeof(NEW.environment_id) = 'text' AND instr(CAST(NEW.environment_id AS BLOB), x'00') = 0 AND length(NEW.environment_id) <= 262144 AND length(CAST(NEW.environment_id AS BLOB)) <= 262144))
    AND (NEW.source_uid IS NULL OR (typeof(NEW.source_uid) = 'text' AND instr(CAST(NEW.source_uid AS BLOB), x'00') = 0 AND length(NEW.source_uid) <= 262144 AND length(CAST(NEW.source_uid AS BLOB)) <= 262144))
    AND (NEW.icalendar_component_id IS NULL OR (typeof(NEW.icalendar_component_id) = 'text' AND instr(CAST(NEW.icalendar_component_id AS BLOB), x'00') = 0 AND length(NEW.icalendar_component_id) <= 262144 AND length(CAST(NEW.icalendar_component_id AS BLOB)) <= 262144))
    AND (typeof(NEW.sequence) = 'integer' AND NEW.sequence BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 262144 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.start_time) = 'text' AND instr(CAST(NEW.start_time AS BLOB), x'00') = 0 AND length(trim(NEW.start_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.start_time AS BLOB)) <= 262144)
    AND (typeof(NEW.end_time) = 'text' AND instr(CAST(NEW.end_time AS BLOB), x'00') = 0 AND length(trim(NEW.end_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.end_time AS BLOB)) <= 262144)
    AND (typeof(NEW.timezone) = 'text' AND instr(CAST(NEW.timezone AS BLOB), x'00') = 0 AND length(trim(NEW.timezone)) BETWEEN 1 AND 262144 AND length(CAST(NEW.timezone AS BLOB)) <= 262144)
    AND (typeof(NEW.all_day) = 'integer' AND NEW.all_day IN (0, 1))
    AND (NEW.rrule IS NULL OR (typeof(NEW.rrule) = 'text' AND instr(CAST(NEW.rrule AS BLOB), x'00') = 0 AND length(NEW.rrule) <= 262144 AND length(CAST(NEW.rrule AS BLOB)) <= 262144))
    AND (NEW.repeat_until IS NULL OR (typeof(NEW.repeat_until) = 'text' AND instr(CAST(NEW.repeat_until AS BLOB), x'00') = 0 AND length(NEW.repeat_until) <= 262144 AND length(CAST(NEW.repeat_until AS BLOB)) <= 262144))
    AND (typeof(NEW.description) = 'text' AND instr(CAST(NEW.description AS BLOB), x'00') = 0 AND length(NEW.description) <= 262144 AND length(CAST(NEW.description AS BLOB)) <= 262144)
    AND (typeof(NEW.location) = 'text' AND instr(CAST(NEW.location AS BLOB), x'00') = 0 AND length(NEW.location) <= 262144 AND length(CAST(NEW.location AS BLOB)) <= 262144)
    AND (typeof(NEW.url) = 'text' AND instr(CAST(NEW.url AS BLOB), x'00') = 0 AND length(NEW.url) <= 262144 AND length(CAST(NEW.url AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.transparency) = 'text' AND instr(CAST(NEW.transparency AS BLOB), x'00') = 0 AND length(NEW.transparency) <= 32 AND length(CAST(NEW.transparency AS BLOB)) <= 262144)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (typeof(NEW.visibility) = 'text' AND instr(CAST(NEW.visibility AS BLOB), x'00') = 0 AND length(NEW.visibility) <= 32 AND length(CAST(NEW.visibility AS BLOB)) <= 262144)
    AND (NEW.priority IS NULL OR (typeof(NEW.priority) = 'integer' AND NEW.priority BETWEEN 0 AND 9))
    AND (NEW.geo_lat IS NULL OR (typeof(NEW.geo_lat) = 'integer' AND NEW.geo_lat BETWEEN -90000000 AND 90000000))
    AND (NEW.geo_lng IS NULL OR (typeof(NEW.geo_lng) = 'integer' AND NEW.geo_lng BETWEEN -180000000 AND 180000000))
    AND (NEW.local_rsvp_status IS NULL OR (typeof(NEW.local_rsvp_status) = 'text' AND instr(CAST(NEW.local_rsvp_status AS BLOB), x'00') = 0 AND length(NEW.local_rsvp_status) <= 32 AND length(CAST(NEW.local_rsvp_status AS BLOB)) <= 262144))
    AND (typeof(NEW.meeting_enabled) = 'integer' AND NEW.meeting_enabled IN (0, 1))
    AND (typeof(NEW.guest_can_modify) = 'integer' AND NEW.guest_can_modify IN (0, 1))
    AND (typeof(NEW.guest_can_invite_others) = 'integer' AND NEW.guest_can_invite_others IN (0, 1))
    AND (typeof(NEW.guest_can_see_other_guests) = 'integer' AND NEW.guest_can_see_other_guests IN (0, 1))
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND length(NEW.project_group_id) <= 262144 AND length(CAST(NEW.project_group_id AS BLOB)) <= 262144))
    AND (NEW.music_output_device IS NULL OR (typeof(NEW.music_output_device) = 'text' AND instr(CAST(NEW.music_output_device AS BLOB), x'00') = 0 AND length(NEW.music_output_device) <= 32 AND length(CAST(NEW.music_output_device AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_calendar_event_archives_update
BEFORE UPDATE OF source_event_id, archived_at, original_occurrence_id, recurrence_date, calendar_id, project_id, playlist_id, environment_id, source_uid, icalendar_component_id, sequence, created_at, updated_at, title, start_time, end_time, timezone, all_day, rrule, repeat_until, description, location, url, color, transparency, status, visibility, priority, geo_lat, geo_lng, local_rsvp_status, meeting_enabled, guest_can_modify, guest_can_invite_others, guest_can_see_other_guests, project_group_id, music_output_device ON calendar_event_archives
WHEN ((typeof(NEW.source_event_id) = 'text' AND instr(CAST(NEW.source_event_id AS BLOB), x'00') = 0 AND length(trim(NEW.source_event_id)) BETWEEN 1 AND 262144 AND length(CAST(NEW.source_event_id AS BLOB)) <= 262144)
    AND (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64)
    AND (NEW.original_occurrence_id IS NULL OR (typeof(NEW.original_occurrence_id) = 'text' AND instr(CAST(NEW.original_occurrence_id AS BLOB), x'00') = 0 AND length(NEW.original_occurrence_id) <= 262144 AND length(CAST(NEW.original_occurrence_id AS BLOB)) <= 262144))
    AND (NEW.recurrence_date IS NULL OR (typeof(NEW.recurrence_date) = 'text' AND instr(CAST(NEW.recurrence_date AS BLOB), x'00') = 0 AND length(NEW.recurrence_date) <= 262144 AND length(CAST(NEW.recurrence_date AS BLOB)) <= 262144))
    AND (typeof(NEW.calendar_id) = 'text' AND instr(CAST(NEW.calendar_id AS BLOB), x'00') = 0 AND length(trim(NEW.calendar_id)) BETWEEN 1 AND 262144 AND length(CAST(NEW.calendar_id AS BLOB)) <= 262144)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND length(NEW.project_id) <= 262144 AND length(CAST(NEW.project_id AS BLOB)) <= 262144))
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 262144 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (NEW.environment_id IS NULL OR (typeof(NEW.environment_id) = 'text' AND instr(CAST(NEW.environment_id AS BLOB), x'00') = 0 AND length(NEW.environment_id) <= 262144 AND length(CAST(NEW.environment_id AS BLOB)) <= 262144))
    AND (NEW.source_uid IS NULL OR (typeof(NEW.source_uid) = 'text' AND instr(CAST(NEW.source_uid AS BLOB), x'00') = 0 AND length(NEW.source_uid) <= 262144 AND length(CAST(NEW.source_uid AS BLOB)) <= 262144))
    AND (NEW.icalendar_component_id IS NULL OR (typeof(NEW.icalendar_component_id) = 'text' AND instr(CAST(NEW.icalendar_component_id AS BLOB), x'00') = 0 AND length(NEW.icalendar_component_id) <= 262144 AND length(CAST(NEW.icalendar_component_id AS BLOB)) <= 262144))
    AND (typeof(NEW.sequence) = 'integer' AND NEW.sequence BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(NEW.title) <= 262144 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (typeof(NEW.start_time) = 'text' AND instr(CAST(NEW.start_time AS BLOB), x'00') = 0 AND length(trim(NEW.start_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.start_time AS BLOB)) <= 262144)
    AND (typeof(NEW.end_time) = 'text' AND instr(CAST(NEW.end_time AS BLOB), x'00') = 0 AND length(trim(NEW.end_time)) BETWEEN 1 AND 262144 AND length(CAST(NEW.end_time AS BLOB)) <= 262144)
    AND (typeof(NEW.timezone) = 'text' AND instr(CAST(NEW.timezone AS BLOB), x'00') = 0 AND length(trim(NEW.timezone)) BETWEEN 1 AND 262144 AND length(CAST(NEW.timezone AS BLOB)) <= 262144)
    AND (typeof(NEW.all_day) = 'integer' AND NEW.all_day IN (0, 1))
    AND (NEW.rrule IS NULL OR (typeof(NEW.rrule) = 'text' AND instr(CAST(NEW.rrule AS BLOB), x'00') = 0 AND length(NEW.rrule) <= 262144 AND length(CAST(NEW.rrule AS BLOB)) <= 262144))
    AND (NEW.repeat_until IS NULL OR (typeof(NEW.repeat_until) = 'text' AND instr(CAST(NEW.repeat_until AS BLOB), x'00') = 0 AND length(NEW.repeat_until) <= 262144 AND length(CAST(NEW.repeat_until AS BLOB)) <= 262144))
    AND (typeof(NEW.description) = 'text' AND instr(CAST(NEW.description AS BLOB), x'00') = 0 AND length(NEW.description) <= 262144 AND length(CAST(NEW.description AS BLOB)) <= 262144)
    AND (typeof(NEW.location) = 'text' AND instr(CAST(NEW.location AS BLOB), x'00') = 0 AND length(NEW.location) <= 262144 AND length(CAST(NEW.location AS BLOB)) <= 262144)
    AND (typeof(NEW.url) = 'text' AND instr(CAST(NEW.url AS BLOB), x'00') = 0 AND length(NEW.url) <= 262144 AND length(CAST(NEW.url AS BLOB)) <= 262144)
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))
    AND (typeof(NEW.transparency) = 'text' AND instr(CAST(NEW.transparency AS BLOB), x'00') = 0 AND length(NEW.transparency) <= 32 AND length(CAST(NEW.transparency AS BLOB)) <= 262144)
    AND (typeof(NEW.status) = 'text' AND instr(CAST(NEW.status AS BLOB), x'00') = 0 AND length(NEW.status) <= 32 AND length(CAST(NEW.status AS BLOB)) <= 262144)
    AND (typeof(NEW.visibility) = 'text' AND instr(CAST(NEW.visibility AS BLOB), x'00') = 0 AND length(NEW.visibility) <= 32 AND length(CAST(NEW.visibility AS BLOB)) <= 262144)
    AND (NEW.priority IS NULL OR (typeof(NEW.priority) = 'integer' AND NEW.priority BETWEEN 0 AND 9))
    AND (NEW.geo_lat IS NULL OR (typeof(NEW.geo_lat) = 'integer' AND NEW.geo_lat BETWEEN -90000000 AND 90000000))
    AND (NEW.geo_lng IS NULL OR (typeof(NEW.geo_lng) = 'integer' AND NEW.geo_lng BETWEEN -180000000 AND 180000000))
    AND (NEW.local_rsvp_status IS NULL OR (typeof(NEW.local_rsvp_status) = 'text' AND instr(CAST(NEW.local_rsvp_status AS BLOB), x'00') = 0 AND length(NEW.local_rsvp_status) <= 32 AND length(CAST(NEW.local_rsvp_status AS BLOB)) <= 262144))
    AND (typeof(NEW.meeting_enabled) = 'integer' AND NEW.meeting_enabled IN (0, 1))
    AND (typeof(NEW.guest_can_modify) = 'integer' AND NEW.guest_can_modify IN (0, 1))
    AND (typeof(NEW.guest_can_invite_others) = 'integer' AND NEW.guest_can_invite_others IN (0, 1))
    AND (typeof(NEW.guest_can_see_other_guests) = 'integer' AND NEW.guest_can_see_other_guests IN (0, 1))
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND length(NEW.project_group_id) <= 262144 AND length(CAST(NEW.project_group_id AS BLOB)) <= 262144))
    AND (NEW.music_output_device IS NULL OR (typeof(NEW.music_output_device) = 'text' AND instr(CAST(NEW.music_output_device AS BLOB), x'00') = 0 AND length(NEW.music_output_device) <= 32 AND length(CAST(NEW.music_output_device AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_calendar_event_archives_insert
AFTER INSERT ON calendar_event_archives
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (164, NEW.id, 262143, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = CASE WHEN held_until_ms IS NULL THEN 1 ELSE created END, deleted = 0,
        held_until_ms = NULL;
END;

CREATE TRIGGER sync_capture_calendar_event_archives_update
AFTER UPDATE ON calendar_event_archives
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 164, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.project_group_id IS NOT NEW.project_group_id COLLATE BINARY
                THEN 65536 ELSE 0 END)
            | (CASE WHEN OLD.music_output_device IS NOT NEW.music_output_device COLLATE BINARY
                THEN 131072 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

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
    AND (NEW.segments_json IS NULL OR (typeof(NEW.segments_json) = 'text' AND instr(CAST(NEW.segments_json AS BLOB), x'00') = 0 AND length(NEW.segments_json) <= 65536 AND length(CAST(NEW.segments_json AS BLOB)) <= 262144))
    AND (NEW.companion_json IS NULL OR (typeof(NEW.companion_json) = 'text' AND instr(CAST(NEW.companion_json AS BLOB), x'00') = 0 AND length(NEW.companion_json) <= 16384 AND length(CAST(NEW.companion_json AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_pomodoro_device_activity_update
BEFORE UPDATE OF state, run_id, occurrence_id, event_title, phase_started_at_ms, phase_ends_at_ms, expires_at_ms, updated_at_ms, segments_json, companion_json ON pomodoro_device_activity
WHEN ((typeof(NEW.state) = 'text' AND instr(CAST(NEW.state AS BLOB), x'00') = 0 AND length(NEW.state) <= 32 AND length(CAST(NEW.state AS BLOB)) <= 262144)
    AND (NEW.run_id IS NULL OR (typeof(NEW.run_id) = 'text' AND instr(CAST(NEW.run_id AS BLOB), x'00') = 0 AND length(NEW.run_id) <= 128 AND length(CAST(NEW.run_id AS BLOB)) <= 262144))
    AND (NEW.occurrence_id IS NULL OR (typeof(NEW.occurrence_id) = 'text' AND instr(CAST(NEW.occurrence_id AS BLOB), x'00') = 0 AND length(NEW.occurrence_id) <= 262144 AND length(CAST(NEW.occurrence_id AS BLOB)) <= 262144))
    AND (NEW.event_title IS NULL OR (typeof(NEW.event_title) = 'text' AND instr(CAST(NEW.event_title AS BLOB), x'00') = 0 AND length(NEW.event_title) <= 262144 AND length(CAST(NEW.event_title AS BLOB)) <= 262144))
    AND (NEW.phase_started_at_ms IS NULL OR (typeof(NEW.phase_started_at_ms) = 'integer' AND NEW.phase_started_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (NEW.phase_ends_at_ms IS NULL OR (typeof(NEW.phase_ends_at_ms) = 'integer' AND NEW.phase_ends_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.expires_at_ms) = 'integer' AND NEW.expires_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 0 AND 9223372036854775807)
    AND (NEW.segments_json IS NULL OR (typeof(NEW.segments_json) = 'text' AND instr(CAST(NEW.segments_json AS BLOB), x'00') = 0 AND length(NEW.segments_json) <= 65536 AND length(CAST(NEW.segments_json AS BLOB)) <= 262144))
    AND (NEW.companion_json IS NULL OR (typeof(NEW.companion_json) = 'text' AND instr(CAST(NEW.companion_json AS BLOB), x'00') = 0 AND length(NEW.companion_json) <= 16384 AND length(CAST(NEW.companion_json AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_pomodoro_device_activity_insert
AFTER INSERT ON pomodoro_device_activity
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (227, NEW.device_id, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
            | (CASE WHEN OLD.companion_json IS NOT NEW.companion_json COLLATE BINARY
                THEN 4 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_values_pomodoro_control_requests_insert
BEFORE INSERT ON pomodoro_control_requests
WHEN ((typeof(NEW.device_id) = 'text' AND instr(CAST(NEW.device_id AS BLOB), x'00') = 0 AND trim(NEW.device_id) <> '' AND length(CAST(NEW.device_id AS BLOB)) <= 128)
    AND (NEW.request_id IS NULL OR (typeof(NEW.request_id) = 'text' AND instr(CAST(NEW.request_id AS BLOB), x'00') = 0 AND length(NEW.request_id) <= 128 AND length(CAST(NEW.request_id AS BLOB)) <= 262144))
    AND (NEW.target_device_id IS NULL OR (typeof(NEW.target_device_id) = 'text' AND instr(CAST(NEW.target_device_id AS BLOB), x'00') = 0 AND length(NEW.target_device_id) <= 128 AND length(CAST(NEW.target_device_id AS BLOB)) <= 262144))
    AND (NEW.run_id IS NULL OR (typeof(NEW.run_id) = 'text' AND instr(CAST(NEW.run_id AS BLOB), x'00') = 0 AND length(NEW.run_id) <= 128 AND length(CAST(NEW.run_id AS BLOB)) <= 262144))
    AND (NEW.intent IS NULL OR (typeof(NEW.intent) = 'text' AND instr(CAST(NEW.intent AS BLOB), x'00') = 0 AND length(NEW.intent) <= 32 AND length(CAST(NEW.intent AS BLOB)) <= 262144))
    AND (NEW.seconds IS NULL OR (typeof(NEW.seconds) = 'integer' AND NEW.seconds BETWEEN 0 AND 9223372036854775807))
    AND (NEW.seen_updated_at_ms IS NULL OR (typeof(NEW.seen_updated_at_ms) = 'integer' AND NEW.seen_updated_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 0 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_pomodoro_control_requests_update
BEFORE UPDATE OF request_id, target_device_id, run_id, intent, seconds, seen_updated_at_ms, updated_at_ms ON pomodoro_control_requests
WHEN ((NEW.request_id IS NULL OR (typeof(NEW.request_id) = 'text' AND instr(CAST(NEW.request_id AS BLOB), x'00') = 0 AND length(NEW.request_id) <= 128 AND length(CAST(NEW.request_id AS BLOB)) <= 262144))
    AND (NEW.target_device_id IS NULL OR (typeof(NEW.target_device_id) = 'text' AND instr(CAST(NEW.target_device_id AS BLOB), x'00') = 0 AND length(NEW.target_device_id) <= 128 AND length(CAST(NEW.target_device_id AS BLOB)) <= 262144))
    AND (NEW.run_id IS NULL OR (typeof(NEW.run_id) = 'text' AND instr(CAST(NEW.run_id AS BLOB), x'00') = 0 AND length(NEW.run_id) <= 128 AND length(CAST(NEW.run_id AS BLOB)) <= 262144))
    AND (NEW.intent IS NULL OR (typeof(NEW.intent) = 'text' AND instr(CAST(NEW.intent AS BLOB), x'00') = 0 AND length(NEW.intent) <= 32 AND length(CAST(NEW.intent AS BLOB)) <= 262144))
    AND (NEW.seconds IS NULL OR (typeof(NEW.seconds) = 'integer' AND NEW.seconds BETWEEN 0 AND 9223372036854775807))
    AND (NEW.seen_updated_at_ms IS NULL OR (typeof(NEW.seen_updated_at_ms) = 'integer' AND NEW.seen_updated_at_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 0 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_pomodoro_control_requests_insert
AFTER INSERT ON pomodoro_control_requests
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (228, NEW.device_id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_pomodoro_control_requests_update
AFTER UPDATE ON pomodoro_control_requests
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 228, NEW.device_id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.request_id IS NOT NEW.request_id COLLATE BINARY OR OLD.target_device_id IS NOT NEW.target_device_id COLLATE BINARY OR OLD.run_id IS NOT NEW.run_id COLLATE BINARY OR OLD.intent IS NOT NEW.intent COLLATE BINARY OR OLD.seconds IS NOT NEW.seconds OR OLD.seen_updated_at_ms IS NOT NEW.seen_updated_at_ms OR OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 1 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_pomodoro_control_requests_delete
AFTER DELETE ON pomodoro_control_requests
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (228, OLD.device_id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_immutable_pomodoro_control_requests
BEFORE UPDATE OF device_id ON pomodoro_control_requests
WHEN OLD.device_id IS NOT NEW.device_id COLLATE BINARY
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_pomodoro_control_requests
BEFORE INSERT ON pomodoro_control_requests
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 228 AND row_key = NEW.device_id)
    AND NOT EXISTS (SELECT 1 FROM pomodoro_control_requests WHERE device_id = NEW.device_id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;
