-- no-transaction
-- A Chat scheduled message is bound to one channel, optionally in a reply thread, or to one
-- direct conversation, so `channel_id` is nullable beside a new `direct_conversation_id`. The
-- destination columns are fixed at creation and replicate in one group, so the check over them
-- holds for every winning value.
--
-- The rebuilt replicated table drops its sync bookkeeping and seeded mark, so the next vault open
-- republishes its rows in the new shape. Rebuilding a table that other tables cascade from would
-- drop their rows, so foreign keys are off for this connection and the whole change commits as
-- one transaction. Rows are copied back before the triggers are recreated, so the copy is not
-- captured as local edits.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE chat_scheduled_messages_previous AS SELECT * FROM chat_scheduled_messages;
DROP TABLE chat_scheduled_messages;

CREATE TABLE chat_scheduled_messages (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 1024),
  client_command_id TEXT NOT NULL UNIQUE CHECK (length(client_command_id) BETWEEN 1 AND 1024),
  channel_id TEXT REFERENCES chat_channels(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  direct_conversation_id TEXT REFERENCES chat_conversations(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  reply_thread_id TEXT REFERENCES chat_reply_threads(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  executing_device_id TEXT CHECK (
      executing_device_id IS NULL
      OR length(CAST(executing_device_id AS BLOB)) BETWEEN 1 AND 160
  ),
  request_schema_version INTEGER NOT NULL DEFAULT 1 CHECK (request_schema_version = 1),
  request_data TEXT NOT NULL CHECK (
      json_valid(request_data) AND json_type(request_data) = 'object'
  ),
  scheduled_for TEXT NOT NULL CHECK (length(scheduled_for) >= 20),
  failed_at TEXT CHECK (failed_at IS NULL OR length(failed_at) >= 20),
  last_error TEXT CHECK (last_error IS NULL OR length(last_error) <= 4000),
  created_at TEXT NOT NULL CHECK (length(created_at) >= 20),
  updated_at TEXT NOT NULL CHECK (length(updated_at) >= 20),
  CHECK (
      (channel_id IS NULL) <> (direct_conversation_id IS NULL)
      AND (direct_conversation_id IS NULL OR reply_thread_id IS NULL)
  )
) STRICT;

INSERT INTO chat_scheduled_messages (
  id, client_command_id, channel_id, reply_thread_id, executing_device_id,
  request_schema_version, request_data, scheduled_for, failed_at, last_error, created_at,
  updated_at
)
SELECT
  id, client_command_id, channel_id, reply_thread_id, executing_device_id,
  request_schema_version, request_data, scheduled_for, failed_at, last_error, created_at,
  updated_at
FROM chat_scheduled_messages_previous;

DROP TABLE chat_scheduled_messages_previous;

CREATE INDEX idx_chat_scheduled_messages_destination
ON chat_scheduled_messages(channel_id, reply_thread_id, scheduled_for, id);
CREATE INDEX idx_chat_scheduled_messages_direct_destination
ON chat_scheduled_messages(direct_conversation_id, scheduled_for, id);
CREATE INDEX idx_chat_scheduled_messages_device
ON chat_scheduled_messages(executing_device_id, scheduled_for, id);

DELETE FROM sync_baseline_verdicts WHERE table_id = 390;
DELETE FROM sync_capture WHERE table_id = 390;
DELETE FROM sync_contested_classes WHERE table_id = 390;
DELETE FROM sync_denied_edits WHERE table_id = 390;
DELETE FROM sync_displaced_versions WHERE table_id = 390;
DELETE FROM sync_key_collisions WHERE table_id = 390;
DELETE FROM sync_late_changes WHERE table_id = 390;
DELETE FROM sync_merge_base_frontier WHERE table_id = 390;
DELETE FROM sync_merge_bases WHERE table_id = 390;
DELETE FROM sync_refused_rows WHERE table_id = 390;
DELETE FROM sync_register_versions WHERE table_id = 390;
DELETE FROM sync_restated_groups WHERE table_id = 390;
DELETE FROM sync_row_creations WHERE table_id = 390;
DELETE FROM sync_stale_rows WHERE table_id = 390;
DELETE FROM sync_tombstones WHERE table_id = 390;
DELETE FROM sync_unique_classes WHERE table_id = 390;
DELETE FROM sync_version_assets WHERE table_id = 390;
DELETE FROM sync_version_refs WHERE table_id = 390;
DELETE FROM sync_seeded_tables WHERE table_id = 390;
DELETE FROM sync_rows WHERE table_id = 390;

CREATE TRIGGER chat_scheduled_messages_reply_thread_insert
BEFORE INSERT ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.reply_thread_id IS NOT NULL AND NOT EXISTS (
    SELECT 1
    FROM chat_reply_threads thread
    JOIN chat_channels channel ON channel.conversation_id = thread.conversation_id
    WHERE thread.id = NEW.reply_thread_id
      AND channel.id = NEW.channel_id
)
BEGIN
    SELECT RAISE(ABORT, 'Scheduled reply belongs to another channel');
END;

CREATE TRIGGER chat_scheduled_messages_direct_conversation_insert
BEFORE INSERT ON chat_scheduled_messages
WHEN NEW.direct_conversation_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM chat_conversations conversation
    WHERE conversation.id = NEW.direct_conversation_id
      AND conversation.conversation_kind = 'direct_message'
)
BEGIN
    SELECT RAISE(ABORT, 'Scheduled direct message needs a direct conversation');
END;

-- A scheduled message that failed always carries the error that failed it, so the failed state
-- it reads as can always say why. The rule guards local writers only; replicated failures are
-- checked by the Chat sync domain, which carries the failure time and error as one group.
CREATE TRIGGER chat_scheduled_messages_failure_names_its_error_insert
BEFORE INSERT ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND NEW.failed_at IS NOT NULL AND NEW.last_error IS NULL
BEGIN
    SELECT RAISE(ABORT, 'A failed Chat scheduled message must carry its error');
END;

CREATE TRIGGER chat_scheduled_messages_failure_names_its_error_update
BEFORE UPDATE OF failed_at, last_error ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND NEW.failed_at IS NOT NULL AND NEW.last_error IS NULL
BEGIN
    SELECT RAISE(ABORT, 'A failed Chat scheduled message must carry its error');
END;

CREATE TRIGGER sync_values_chat_scheduled_messages_insert
BEFORE INSERT ON chat_scheduled_messages
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.client_command_id) = 'text' AND instr(CAST(NEW.client_command_id AS BLOB), x'00') = 0 AND length(NEW.client_command_id) <= 1024 AND length(CAST(NEW.client_command_id AS BLOB)) <= 262144)
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.direct_conversation_id IS NULL OR (typeof(NEW.direct_conversation_id) = 'text' AND instr(CAST(NEW.direct_conversation_id AS BLOB), x'00') = 0 AND trim(NEW.direct_conversation_id) <> '' AND length(CAST(NEW.direct_conversation_id AS BLOB)) <= 128))
    AND (NEW.reply_thread_id IS NULL OR (typeof(NEW.reply_thread_id) = 'text' AND instr(CAST(NEW.reply_thread_id AS BLOB), x'00') = 0 AND trim(NEW.reply_thread_id) <> '' AND length(CAST(NEW.reply_thread_id AS BLOB)) <= 128))
    AND (NEW.executing_device_id IS NULL OR (typeof(NEW.executing_device_id) = 'text' AND instr(CAST(NEW.executing_device_id AS BLOB), x'00') = 0 AND length(NEW.executing_device_id) <= 160 AND length(CAST(NEW.executing_device_id AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.request_schema_version) = 'integer' AND NEW.request_schema_version BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.request_data) = 'text' AND instr(CAST(NEW.request_data AS BLOB), x'00') = 0 AND length(NEW.request_data) <= 262144 AND length(CAST(NEW.request_data AS BLOB)) <= 262144)
    AND (typeof(NEW.scheduled_for) = 'text' AND instr(CAST(NEW.scheduled_for AS BLOB), x'00') = 0 AND trim(NEW.scheduled_for) <> '' AND length(CAST(NEW.scheduled_for AS BLOB)) <= 64)
    AND (NEW.failed_at IS NULL OR (typeof(NEW.failed_at) = 'text' AND instr(CAST(NEW.failed_at AS BLOB), x'00') = 0 AND trim(NEW.failed_at) <> '' AND length(CAST(NEW.failed_at AS BLOB)) <= 64))
    AND (NEW.last_error IS NULL OR (typeof(NEW.last_error) = 'text' AND instr(CAST(NEW.last_error AS BLOB), x'00') = 0 AND length(NEW.last_error) <= 4000 AND length(CAST(NEW.last_error AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_scheduled_messages_update
BEFORE UPDATE OF client_command_id, channel_id, direct_conversation_id, reply_thread_id, executing_device_id, created_at, request_schema_version, request_data, scheduled_for, failed_at, last_error, updated_at ON chat_scheduled_messages
WHEN ((typeof(NEW.client_command_id) = 'text' AND instr(CAST(NEW.client_command_id AS BLOB), x'00') = 0 AND length(NEW.client_command_id) <= 1024 AND length(CAST(NEW.client_command_id AS BLOB)) <= 262144)
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.direct_conversation_id IS NULL OR (typeof(NEW.direct_conversation_id) = 'text' AND instr(CAST(NEW.direct_conversation_id AS BLOB), x'00') = 0 AND trim(NEW.direct_conversation_id) <> '' AND length(CAST(NEW.direct_conversation_id AS BLOB)) <= 128))
    AND (NEW.reply_thread_id IS NULL OR (typeof(NEW.reply_thread_id) = 'text' AND instr(CAST(NEW.reply_thread_id AS BLOB), x'00') = 0 AND trim(NEW.reply_thread_id) <> '' AND length(CAST(NEW.reply_thread_id AS BLOB)) <= 128))
    AND (NEW.executing_device_id IS NULL OR (typeof(NEW.executing_device_id) = 'text' AND instr(CAST(NEW.executing_device_id AS BLOB), x'00') = 0 AND length(NEW.executing_device_id) <= 160 AND length(CAST(NEW.executing_device_id AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.request_schema_version) = 'integer' AND NEW.request_schema_version BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.request_data) = 'text' AND instr(CAST(NEW.request_data AS BLOB), x'00') = 0 AND length(NEW.request_data) <= 262144 AND length(CAST(NEW.request_data AS BLOB)) <= 262144)
    AND (typeof(NEW.scheduled_for) = 'text' AND instr(CAST(NEW.scheduled_for AS BLOB), x'00') = 0 AND trim(NEW.scheduled_for) <> '' AND length(CAST(NEW.scheduled_for AS BLOB)) <= 64)
    AND (NEW.failed_at IS NULL OR (typeof(NEW.failed_at) = 'text' AND instr(CAST(NEW.failed_at AS BLOB), x'00') = 0 AND trim(NEW.failed_at) <> '' AND length(CAST(NEW.failed_at AS BLOB)) <= 64))
    AND (NEW.last_error IS NULL OR (typeof(NEW.last_error) = 'text' AND instr(CAST(NEW.last_error AS BLOB), x'00') = 0 AND length(NEW.last_error) <= 4000 AND length(CAST(NEW.last_error AS BLOB)) <= 262144))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_chat_scheduled_messages
BEFORE UPDATE OF id, client_command_id, channel_id, direct_conversation_id, reply_thread_id, executing_device_id, created_at ON chat_scheduled_messages
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.client_command_id IS NOT NEW.client_command_id COLLATE BINARY OR OLD.channel_id IS NOT NEW.channel_id COLLATE BINARY OR OLD.direct_conversation_id IS NOT NEW.direct_conversation_id COLLATE BINARY OR OLD.reply_thread_id IS NOT NEW.reply_thread_id COLLATE BINARY OR OLD.executing_device_id IS NOT NEW.executing_device_id COLLATE BINARY OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_chat_scheduled_messages
BEFORE INSERT ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 390 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM chat_scheduled_messages WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_chat_scheduled_messages_insert
AFTER INSERT ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (390, NEW.id, 15, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_chat_scheduled_messages_update
AFTER UPDATE ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 390, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.request_schema_version IS NOT NEW.request_schema_version OR OLD.request_data IS NOT NEW.request_data COLLATE BINARY OR OLD.scheduled_for IS NOT NEW.scheduled_for COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.failed_at IS NOT NEW.failed_at COLLATE BINARY OR OLD.last_error IS NOT NEW.last_error COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.updated_at IS NOT NEW.updated_at COLLATE BINARY
                THEN 8 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_scheduled_messages_delete
AFTER DELETE ON chat_scheduled_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (390, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

COMMIT;

PRAGMA foreign_keys = ON;
