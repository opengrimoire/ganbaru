-- Task activity that records which Calendar event a task was scheduled on or unlinked from names a
-- personal event, so it stays a local draft on the device that wrote it and never enters any sync
-- space. The capture triggers take the publication predicate, a published row cannot become such a
-- draft, and captures this device holds for such rows are dropped before they seal.
DROP TRIGGER sync_capture_project_task_change_events_insert;
DROP TRIGGER sync_capture_project_task_change_events_update;
DROP TRIGGER sync_capture_project_task_change_events_delete;

DELETE FROM sync_capture
WHERE table_id = 111
    AND NOT EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 111 AND row_key = sync_capture.row_key)
    AND EXISTS (
        SELECT 1 FROM project_task_change_events AS activity
        WHERE activity.id = sync_capture.row_key
            AND activity.event_type IN ('scheduled', 'event_unlinked')
            AND activity.field_name IS 'event_id'
    );

CREATE TRIGGER sync_publish_project_task_change_events
BEFORE UPDATE ON project_task_change_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM (SELECT OLD.id AS id, OLD.task_id AS task_id, OLD.event_type AS event_type, OLD.field_name AS field_name, OLD.old_value AS old_value, OLD.new_value AS new_value, OLD.reason AS reason, OLD.actor_person_id AS actor_person_id, OLD.occurred_at AS occurred_at) WHERE NOT (event_type IN ('scheduled', 'event_unlinked') AND field_name IS 'event_id'))
    AND NOT EXISTS (SELECT 1 FROM (SELECT NEW.id AS id, NEW.task_id AS task_id, NEW.event_type AS event_type, NEW.field_name AS field_name, NEW.old_value AS old_value, NEW.new_value AS new_value, NEW.reason AS reason, NEW.actor_person_id AS actor_person_id, NEW.occurred_at AS occurred_at) WHERE NOT (event_type IN ('scheduled', 'event_unlinked') AND field_name IS 'event_id'))
BEGIN
    SELECT RAISE(ABORT, 'A published row cannot become a draft again');
END;

CREATE TRIGGER sync_capture_project_task_change_events_insert
AFTER INSERT ON project_task_change_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM (SELECT NEW.id AS id, NEW.task_id AS task_id, NEW.event_type AS event_type, NEW.field_name AS field_name, NEW.old_value AS old_value, NEW.new_value AS new_value, NEW.reason AS reason, NEW.actor_person_id AS actor_person_id, NEW.occurred_at AS occurred_at) WHERE NOT (event_type IN ('scheduled', 'event_unlinked') AND field_name IS 'event_id'))
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (111, NEW.id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_change_events_update
AFTER UPDATE ON project_task_change_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM (SELECT NEW.id AS id, NEW.task_id AS task_id, NEW.event_type AS event_type, NEW.field_name AS field_name, NEW.old_value AS old_value, NEW.new_value AS new_value, NEW.reason AS reason, NEW.actor_person_id AS actor_person_id, NEW.occurred_at AS occurred_at) WHERE NOT (event_type IN ('scheduled', 'event_unlinked') AND field_name IS 'event_id'))
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 111, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            0
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 111, NEW.id, 1, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE NOT EXISTS (SELECT 1 FROM (SELECT OLD.id AS id, OLD.task_id AS task_id, OLD.event_type AS event_type, OLD.field_name AS field_name, OLD.old_value AS old_value, OLD.new_value AS new_value, OLD.reason AS reason, OLD.actor_person_id AS actor_person_id, OLD.occurred_at AS occurred_at) WHERE NOT (event_type IN ('scheduled', 'event_unlinked') AND field_name IS 'event_id'))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_task_change_events_delete
AFTER DELETE ON project_task_change_events
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND (EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 111 AND row_key = OLD.id)
        OR EXISTS (SELECT 1 FROM sync_capture WHERE table_id = 111 AND row_key = OLD.id))
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (111, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
