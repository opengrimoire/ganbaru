-- The project of a Chat channel and its conversation replicates as a group fixed at creation, so
-- the immutable triggers cover `project_id` and update capture leaves it out. Applying a
-- replicated row may still materialize a project the device does not hold as null.

DROP TRIGGER IF EXISTS sync_immutable_chat_conversations;
DROP TRIGGER IF EXISTS sync_capture_chat_conversations_update;
DROP TRIGGER IF EXISTS sync_immutable_chat_channels;
DROP TRIGGER IF EXISTS sync_capture_chat_channels_update;

CREATE TRIGGER sync_immutable_chat_conversations
BEFORE UPDATE OF id, conversation_kind, created_at, project_id ON chat_conversations
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.conversation_kind IS NOT NEW.conversation_kind COLLATE BINARY OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY OR OLD.project_id IS NOT NEW.project_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_chat_conversations_update
AFTER UPDATE ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 360, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.last_activity_at IS NOT NEW.last_activity_at COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.archived_at IS NOT NEW.archived_at COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 8 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_immutable_chat_channels
BEFORE UPDATE OF id, conversation_id, is_default, created_at, project_id ON chat_channels
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.conversation_id IS NOT NEW.conversation_id COLLATE BINARY OR OLD.is_default IS NOT NEW.is_default OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY OR OLD.project_id IS NOT NEW.project_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_chat_channels_update
AFTER UPDATE ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 364, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY OR OLD.topic IS NOT NEW.topic COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.archived_at IS NOT NEW.archived_at COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.agent_access IS NOT NEW.agent_access COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.agent_instructions IS NOT NEW.agent_instructions COLLATE BINARY
                THEN 32 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
