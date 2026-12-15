-- Receipt retention deletes the oldest rows first, so each pass seeks past its cutoff instead of
-- reading every receipt. The tables are device-local.
CREATE INDEX idx_calendar_edit_receipts_created ON calendar_edit_receipts(created_at_ms);
CREATE INDEX idx_notes_edit_receipts_created ON notes_edit_receipts(created_at);
CREATE INDEX idx_music_session_receipts_committed ON music_session_receipts(committed_at_ms);
CREATE INDEX idx_music_transfer_receipts_committed ON music_transfer_receipts(committed_at_ms);
CREATE INDEX idx_pomodoro_execution_receipts_committed
    ON pomodoro_execution_receipts(committed_at_ms);
CREATE INDEX idx_project_task_bulk_receipts_created ON project_task_bulk_receipts(created_at);
CREATE INDEX idx_project_reorder_receipts_created ON project_reorder_receipts(created_at);
CREATE INDEX idx_project_dependency_cascade_receipts_created
    ON project_dependency_cascade_receipts(created_at);
