-- The captures a seal plans whatever the size of the backlog: everything but plain inserts.
CREATE INDEX idx_sync_capture_edits ON sync_capture(table_id, row_key)
WHERE created = 0 OR deleted = 1 OR held_until_ms IS NOT NULL;
