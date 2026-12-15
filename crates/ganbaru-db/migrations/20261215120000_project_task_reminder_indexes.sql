-- Task reminders are read after most Projects writes. Partial indexes over the tasks that carry a
-- reminder let that read seek by date instead of walking every task.
CREATE INDEX IF NOT EXISTS idx_project_tasks_start_reminders
    ON project_tasks(start_date) WHERE start_reminder_minutes IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_project_tasks_due_reminders
    ON project_tasks(due_date) WHERE due_reminder_minutes IS NOT NULL;
