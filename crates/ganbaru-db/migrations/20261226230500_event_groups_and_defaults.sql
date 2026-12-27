-- Calendar events can belong to a project group instead of a project, and project groups and
-- events with no project have event defaults of their own.

ALTER TABLE calendar_events
  ADD COLUMN project_group_id TEXT REFERENCES project_groups(id) ON DELETE SET NULL;
CREATE INDEX idx_calendar_events_project_group
  ON calendar_events(project_group_id) WHERE project_group_id IS NOT NULL;

ALTER TABLE calendar_event_archives ADD COLUMN project_group_id TEXT;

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
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND trim(NEW.project_group_id) <> '' AND length(CAST(NEW.project_group_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_calendar_events_update
BEFORE UPDATE OF created_at, source_uid, icalendar_component_id, title, description, start_time, end_time, timezone, all_day, rrule, repeat_until, calendar_id, project_id, location, geo_lat, geo_lng, color, transparency, status, visibility, priority, url, meeting_enabled, guest_can_modify, guest_can_invite_others, guest_can_see_other_guests, local_rsvp_status, sequence, playlist_id, environment_id, updated_at, project_group_id ON calendar_events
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
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND trim(NEW.project_group_id) <> '' AND length(CAST(NEW.project_group_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_calendar_events_insert
AFTER INSERT ON calendar_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (163, NEW.id, 268435455, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND length(NEW.project_group_id) <= 262144 AND length(CAST(NEW.project_group_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_calendar_event_archives_update
BEFORE UPDATE OF source_event_id, archived_at, original_occurrence_id, recurrence_date, calendar_id, project_id, playlist_id, environment_id, source_uid, icalendar_component_id, sequence, created_at, updated_at, title, start_time, end_time, timezone, all_day, rrule, repeat_until, description, location, url, color, transparency, status, visibility, priority, geo_lat, geo_lng, local_rsvp_status, meeting_enabled, guest_can_modify, guest_can_invite_others, guest_can_see_other_guests, project_group_id ON calendar_event_archives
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
    AND (NEW.project_group_id IS NULL OR (typeof(NEW.project_group_id) = 'text' AND instr(CAST(NEW.project_group_id AS BLOB), x'00') = 0 AND length(NEW.project_group_id) <= 262144 AND length(CAST(NEW.project_group_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_calendar_event_archives_insert
AFTER INSERT ON calendar_event_archives
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (164, NEW.id, 131071, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

-- The defaults of events assigned to a project group, keyed by the group's id, and of events with
-- no project, keyed by 'no-project'.
CREATE TABLE event_defaults (
  id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
  default_event_duration_minutes INTEGER CHECK (
      default_event_duration_minutes IS NULL
      OR (default_event_duration_minutes > 0 AND default_event_duration_minutes <= 1440)
  ),
  default_event_name TEXT CHECK (
      default_event_name IS NULL OR trim(default_event_name) <> ''
  ),
  default_event_time_mode TEXT NOT NULL CHECK (default_event_time_mode IN ('timed', 'all_day')),
  default_pomodoro_mode TEXT NOT NULL CHECK (
      default_pomodoro_mode IN ('none', 'preset', 'custom')
  ),
  default_pomodoro_preset_key TEXT CHECK (
      default_pomodoro_preset_key IS NULL
      OR default_pomodoro_preset_key IN ('adaptive', 'creative', 'balanced', 'deep', 'extended')
  ),
  default_pomodoro_focus_minutes INTEGER CHECK (
      default_pomodoro_focus_minutes IS NULL
      OR (default_pomodoro_focus_minutes >= 1 AND default_pomodoro_focus_minutes <= 120)
  ),
  default_pomodoro_short_break_minutes INTEGER CHECK (
      default_pomodoro_short_break_minutes IS NULL
      OR (default_pomodoro_short_break_minutes >= 1 AND default_pomodoro_short_break_minutes <= 30)
  ),
  default_pomodoro_long_break_minutes INTEGER CHECK (
      default_pomodoro_long_break_minutes IS NULL
      OR (default_pomodoro_long_break_minutes >= 1 AND default_pomodoro_long_break_minutes <= 60)
  ),
  default_pomodoro_long_break_after_focus_count INTEGER CHECK (
      default_pomodoro_long_break_after_focus_count IS NULL
      OR (
          default_pomodoro_long_break_after_focus_count >= 1
          AND default_pomodoro_long_break_after_focus_count <= 12
      )
  ),
  default_idle_settings_source TEXT NOT NULL
      CHECK (default_idle_settings_source IN ('global', 'custom')),
  default_idle_pause_enabled INTEGER NOT NULL
      CHECK (default_idle_pause_enabled IN (0, 1)),
  default_idle_threshold_minutes INTEGER NOT NULL
      CHECK (default_idle_threshold_minutes IN (1, 2, 3, 4, 5, 10, 15)),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> ''),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(updated_at) <> ''),
  CHECK (
      (
          default_pomodoro_mode = 'none'
          AND default_pomodoro_preset_key IS NULL
          AND default_pomodoro_focus_minutes IS NULL
          AND default_pomodoro_short_break_minutes IS NULL
          AND default_pomodoro_long_break_minutes IS NULL
          AND default_pomodoro_long_break_after_focus_count IS NULL
      )
      OR (
          default_pomodoro_mode = 'preset'
          AND default_pomodoro_preset_key IS NOT NULL
          AND default_pomodoro_focus_minutes IS NULL
          AND default_pomodoro_short_break_minutes IS NULL
          AND default_pomodoro_long_break_minutes IS NULL
          AND default_pomodoro_long_break_after_focus_count IS NULL
      )
      OR (
          default_pomodoro_mode = 'custom'
          AND default_pomodoro_preset_key IS NULL
          AND default_pomodoro_focus_minutes IS NOT NULL
          AND default_pomodoro_short_break_minutes IS NOT NULL
          AND default_pomodoro_long_break_minutes IS NOT NULL
          AND default_pomodoro_long_break_after_focus_count IS NOT NULL
      )
  )
);

CREATE TRIGGER sync_values_event_defaults_insert
BEFORE INSERT ON event_defaults
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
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
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_event_defaults_update
BEFORE UPDATE OF created_at, default_event_duration_minutes, default_event_name, default_event_time_mode, default_pomodoro_mode, default_pomodoro_preset_key, default_pomodoro_focus_minutes, default_pomodoro_short_break_minutes, default_pomodoro_long_break_minutes, default_pomodoro_long_break_after_focus_count, default_idle_settings_source, default_idle_pause_enabled, default_idle_threshold_minutes, updated_at ON event_defaults
WHEN ((typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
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
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_event_defaults
BEFORE UPDATE OF id, created_at ON event_defaults
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.created_at IS NOT NEW.created_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_event_defaults
BEFORE INSERT ON event_defaults
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 118 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM event_defaults WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_event_defaults_insert
AFTER INSERT ON event_defaults
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (118, NEW.id, 31, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_event_defaults_update
AFTER UPDATE ON event_defaults
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 118, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.default_event_duration_minutes IS NOT NEW.default_event_duration_minutes OR OLD.default_event_name IS NOT NEW.default_event_name COLLATE BINARY OR OLD.default_event_time_mode IS NOT NEW.default_event_time_mode COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.default_pomodoro_mode IS NOT NEW.default_pomodoro_mode COLLATE BINARY OR OLD.default_pomodoro_preset_key IS NOT NEW.default_pomodoro_preset_key COLLATE BINARY OR OLD.default_pomodoro_focus_minutes IS NOT NEW.default_pomodoro_focus_minutes OR OLD.default_pomodoro_short_break_minutes IS NOT NEW.default_pomodoro_short_break_minutes OR OLD.default_pomodoro_long_break_minutes IS NOT NEW.default_pomodoro_long_break_minutes OR OLD.default_pomodoro_long_break_after_focus_count IS NOT NEW.default_pomodoro_long_break_after_focus_count
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.default_idle_settings_source IS NOT NEW.default_idle_settings_source COLLATE BINARY OR OLD.default_idle_pause_enabled IS NOT NEW.default_idle_pause_enabled OR OLD.default_idle_threshold_minutes IS NOT NEW.default_idle_threshold_minutes
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 16 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_event_defaults_delete
AFTER DELETE ON event_defaults
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (118, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

-- Those defaults have Music assignments too. SQLite cannot change a CHECK, so the assignments
-- table is built again. No foreign key names it, and its triggers return only after the rows are
-- back, so copying them is not captured as a change.
CREATE TEMP TABLE music_context_assignments_copy AS SELECT * FROM main.music_context_assignments;
DROP TABLE main.music_context_assignments;

CREATE TABLE music_context_assignments (
  owner_kind TEXT NOT NULL CHECK (owner_kind IN (
          'project-default',
          'event-default',
          'event-snapshot',
          'event-override',
          'work-environment'
      )),
  owner_id TEXT NOT NULL CHECK (trim(owner_id) <> ''),
  phase TEXT NOT NULL CHECK (phase IN ('focus', 'short-break', 'long-break')),
  sync_key TEXT NOT NULL UNIQUE,
  behavior TEXT NOT NULL CHECK (behavior IN (
          'inherit',
          'play-automatically',
          'prepare-silently',
          'pause-music',
          'keep-current-music'
      )),
  playlist_id TEXT,
  provenance_kind TEXT NOT NULL CHECK (provenance_kind IN (
          'explicit',
          'copied-project',
          'work-environment'
      )),
  provenance_id TEXT,
  version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
  soundscape_behavior TEXT NOT NULL DEFAULT 'inherit'
      CHECK (soundscape_behavior IN (
          'inherit',
          'play-selected',
          'pause-soundscape',
          'keep-current-soundscape'
      )),
  soundscape_preset_id TEXT,
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0),
  PRIMARY KEY (owner_kind, owner_id, phase),
  CHECK (playlist_id IS NULL OR trim(playlist_id) <> ''),
  CHECK (soundscape_preset_id IS NULL OR trim(soundscape_preset_id) <> ''),
  CHECK (provenance_id IS NULL OR trim(provenance_id) <> '')
);
CREATE INDEX idx_music_context_assignments_playlist
  ON music_context_assignments(playlist_id, owner_kind, owner_id);

INSERT INTO music_context_assignments (
  owner_kind, owner_id, phase, sync_key, behavior, playlist_id, provenance_kind, provenance_id,
  version, soundscape_behavior, soundscape_preset_id, updated_at_ms
)
SELECT
  owner_kind, owner_id, phase, sync_key, behavior, playlist_id, provenance_kind, provenance_id,
  version, soundscape_behavior, soundscape_preset_id, updated_at_ms
FROM temp.music_context_assignments_copy;
DROP TABLE temp.music_context_assignments_copy;

CREATE TRIGGER sync_values_music_context_assignments_insert
BEFORE INSERT ON music_context_assignments
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.owner_kind) = 'text' AND instr(CAST(NEW.owner_kind AS BLOB), x'00') = 0 AND length(NEW.owner_kind) <= 32 AND length(CAST(NEW.owner_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.owner_id) = 'text' AND instr(CAST(NEW.owner_id AS BLOB), x'00') = 0 AND length(trim(NEW.owner_id)) BETWEEN 1 AND 128 AND length(CAST(NEW.owner_id AS BLOB)) <= 262144)
    AND (typeof(NEW.phase) = 'text' AND instr(CAST(NEW.phase AS BLOB), x'00') = 0 AND length(NEW.phase) <= 32 AND length(CAST(NEW.phase AS BLOB)) <= 262144)
    AND (typeof(NEW.behavior) = 'text' AND instr(CAST(NEW.behavior AS BLOB), x'00') = 0 AND length(NEW.behavior) <= 32 AND length(CAST(NEW.behavior AS BLOB)) <= 262144)
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 128 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (typeof(NEW.soundscape_behavior) = 'text' AND instr(CAST(NEW.soundscape_behavior AS BLOB), x'00') = 0 AND length(NEW.soundscape_behavior) <= 32 AND length(CAST(NEW.soundscape_behavior AS BLOB)) <= 262144)
    AND (NEW.soundscape_preset_id IS NULL OR (typeof(NEW.soundscape_preset_id) = 'text' AND instr(CAST(NEW.soundscape_preset_id AS BLOB), x'00') = 0 AND length(NEW.soundscape_preset_id) <= 128 AND length(CAST(NEW.soundscape_preset_id AS BLOB)) <= 262144))
    AND (typeof(NEW.provenance_kind) = 'text' AND instr(CAST(NEW.provenance_kind AS BLOB), x'00') = 0 AND length(NEW.provenance_kind) <= 32 AND length(CAST(NEW.provenance_kind AS BLOB)) <= 262144)
    AND (NEW.provenance_id IS NULL OR (typeof(NEW.provenance_id) = 'text' AND instr(CAST(NEW.provenance_id AS BLOB), x'00') = 0 AND length(NEW.provenance_id) <= 128 AND length(CAST(NEW.provenance_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_context_assignments_update
BEFORE UPDATE OF owner_kind, owner_id, phase, behavior, playlist_id, soundscape_behavior, soundscape_preset_id, provenance_kind, provenance_id, updated_at_ms ON music_context_assignments
WHEN ((typeof(NEW.owner_kind) = 'text' AND instr(CAST(NEW.owner_kind AS BLOB), x'00') = 0 AND length(NEW.owner_kind) <= 32 AND length(CAST(NEW.owner_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.owner_id) = 'text' AND instr(CAST(NEW.owner_id AS BLOB), x'00') = 0 AND length(trim(NEW.owner_id)) BETWEEN 1 AND 128 AND length(CAST(NEW.owner_id AS BLOB)) <= 262144)
    AND (typeof(NEW.phase) = 'text' AND instr(CAST(NEW.phase AS BLOB), x'00') = 0 AND length(NEW.phase) <= 32 AND length(CAST(NEW.phase AS BLOB)) <= 262144)
    AND (typeof(NEW.behavior) = 'text' AND instr(CAST(NEW.behavior AS BLOB), x'00') = 0 AND length(NEW.behavior) <= 32 AND length(CAST(NEW.behavior AS BLOB)) <= 262144)
    AND (NEW.playlist_id IS NULL OR (typeof(NEW.playlist_id) = 'text' AND instr(CAST(NEW.playlist_id AS BLOB), x'00') = 0 AND length(NEW.playlist_id) <= 128 AND length(CAST(NEW.playlist_id AS BLOB)) <= 262144))
    AND (typeof(NEW.soundscape_behavior) = 'text' AND instr(CAST(NEW.soundscape_behavior AS BLOB), x'00') = 0 AND length(NEW.soundscape_behavior) <= 32 AND length(CAST(NEW.soundscape_behavior AS BLOB)) <= 262144)
    AND (NEW.soundscape_preset_id IS NULL OR (typeof(NEW.soundscape_preset_id) = 'text' AND instr(CAST(NEW.soundscape_preset_id AS BLOB), x'00') = 0 AND length(NEW.soundscape_preset_id) <= 128 AND length(CAST(NEW.soundscape_preset_id AS BLOB)) <= 262144))
    AND (typeof(NEW.provenance_kind) = 'text' AND instr(CAST(NEW.provenance_kind AS BLOB), x'00') = 0 AND length(NEW.provenance_kind) <= 32 AND length(CAST(NEW.provenance_kind AS BLOB)) <= 262144)
    AND (NEW.provenance_id IS NULL OR (typeof(NEW.provenance_id) = 'text' AND instr(CAST(NEW.provenance_id AS BLOB), x'00') = 0 AND length(NEW.provenance_id) <= 128 AND length(CAST(NEW.provenance_id AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_music_context_assignments
BEFORE UPDATE OF sync_key, owner_kind, owner_id, phase ON music_context_assignments
WHEN OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    OR ((OLD.owner_kind IS NOT NEW.owner_kind COLLATE BINARY OR OLD.owner_id IS NOT NEW.owner_id COLLATE BINARY OR OLD.phase IS NOT NEW.phase COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_music_context_assignments_insert
AFTER INSERT ON music_context_assignments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (62, NEW.sync_key, 255, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_context_assignments_update
AFTER UPDATE ON music_context_assignments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 62, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.behavior IS NOT NEW.behavior COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.playlist_id IS NOT NEW.playlist_id COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.soundscape_behavior IS NOT NEW.soundscape_behavior COLLATE BINARY
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.soundscape_preset_id IS NOT NEW.soundscape_preset_id COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.provenance_kind IS NOT NEW.provenance_kind COLLATE BINARY OR OLD.provenance_id IS NOT NEW.provenance_id COLLATE BINARY
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 64 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_context_assignments_delete
AFTER DELETE ON music_context_assignments
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (62, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
