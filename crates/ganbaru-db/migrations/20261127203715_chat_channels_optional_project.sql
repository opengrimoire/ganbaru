-- no-transaction
-- A Chat channel and its conversation may be held without their project: a guest of a channel
-- share receives the channel's rows but never the project, so `project_id` is nullable and a
-- deleted project sets it null instead of cascading. The project delete path deletes a
-- project's conversations itself. The project replicates as its own group instead of being fixed
-- at creation, so local triggers keep a row from moving to another project, and the channel
-- conversation check compares projects with IS so a project-less channel applies.
--
-- The rebuilt replicated tables drop their sync bookkeeping and seeded marks, so the next vault
-- open republishes their rows in the new shape. Rebuilding tables that other tables cascade from
-- would drop their rows, so foreign keys are off for this connection and the whole change
-- commits as one transaction. Rows are copied back before the triggers are recreated, so the
-- copy is not captured as local edits.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE chat_conversations_previous AS SELECT * FROM chat_conversations;
CREATE TABLE chat_channels_previous AS SELECT * FROM chat_channels;
DROP TABLE chat_channels;
DROP TABLE chat_conversations;

CREATE TABLE chat_conversations (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 1024),
  project_id TEXT REFERENCES projects(id) ON UPDATE CASCADE ON DELETE SET NULL,
  conversation_kind TEXT NOT NULL CHECK (
      conversation_kind IN ('channel', 'direct_message', 'task_discussion')
  ),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  last_activity_at TEXT NOT NULL CHECK (length(last_activity_at) >= 20),
  archived_at TEXT CHECK (archived_at IS NULL OR length(archived_at) >= 20),
  created_at TEXT NOT NULL CHECK (length(created_at) >= 20),
  updated_at TEXT NOT NULL CHECK (length(updated_at) >= 20),
  UNIQUE (id, project_id)
) STRICT;

CREATE TABLE chat_channels (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 1024),
  project_id TEXT REFERENCES projects(id) ON UPDATE CASCADE ON DELETE SET NULL,
  conversation_id TEXT NOT NULL REFERENCES chat_conversations(id)
      ON UPDATE CASCADE ON DELETE CASCADE,
  name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
  topic TEXT NOT NULL DEFAULT '' CHECK (length(topic) <= 250),
  is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  archived_at TEXT CHECK (archived_at IS NULL OR length(archived_at) >= 20),
  created_at TEXT NOT NULL CHECK (length(created_at) >= 20),
  updated_at TEXT NOT NULL CHECK (length(updated_at) >= 20),
  agent_access TEXT CHECK (
      agent_access IS NULL OR agent_access IN ('talk', 'read', 'ask', 'own')
  ),
  agent_instructions TEXT NOT NULL DEFAULT '' CHECK (length(agent_instructions) <= 16384)
) STRICT;

INSERT INTO chat_conversations (
  id, project_id, conversation_kind, revision, last_activity_at, archived_at, created_at,
  updated_at
)
SELECT
  id, project_id, conversation_kind, revision, last_activity_at, archived_at, created_at,
  updated_at
FROM chat_conversations_previous;

INSERT INTO chat_channels (
  id, project_id, conversation_id, name, topic, is_default, revision, archived_at, created_at,
  updated_at, agent_access, agent_instructions
)
SELECT
  id, project_id, conversation_id, name, topic, is_default, revision, archived_at, created_at,
  updated_at, agent_access, agent_instructions
FROM chat_channels_previous;

DROP TABLE chat_channels_previous;
DROP TABLE chat_conversations_previous;

CREATE INDEX idx_chat_channels_active_project
ON chat_channels(project_id, archived_at, updated_at DESC, id);

CREATE INDEX idx_chat_channels_conversation
ON chat_channels(conversation_id, id);

CREATE INDEX idx_chat_channels_project_default
ON chat_channels(project_id, is_default, id);

DELETE FROM sync_baseline_verdicts WHERE table_id IN (360, 364);
DELETE FROM sync_capture WHERE table_id IN (360, 364);
DELETE FROM sync_contested_classes WHERE table_id IN (360, 364);
DELETE FROM sync_denied_edits WHERE table_id IN (360, 364);
DELETE FROM sync_displaced_versions WHERE table_id IN (360, 364);
DELETE FROM sync_key_collisions WHERE table_id IN (360, 364);
DELETE FROM sync_late_changes WHERE table_id IN (360, 364);
DELETE FROM sync_refused_rows WHERE table_id IN (360, 364);
DELETE FROM sync_register_versions WHERE table_id IN (360, 364);
DELETE FROM sync_restated_groups WHERE table_id IN (360, 364);
DELETE FROM sync_row_creations WHERE table_id IN (360, 364);
DELETE FROM sync_stale_rows WHERE table_id IN (360, 364);
DELETE FROM sync_tombstones WHERE table_id IN (360, 364);
DELETE FROM sync_unique_classes WHERE table_id IN (360, 364);
DELETE FROM sync_version_assets WHERE table_id IN (360, 364);
DELETE FROM sync_version_refs WHERE table_id IN (360, 364);
DELETE FROM sync_seeded_tables WHERE table_id IN (360, 364);
DELETE FROM sync_rows WHERE table_id IN (360, 364);

CREATE TRIGGER chat_conversation_create_audience_state
AFTER INSERT ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO chat_conversation_audience_state (conversation_id, updated_at)
    VALUES (NEW.id, NEW.updated_at);
END;

CREATE TRIGGER chat_conversations_project_fixed_update
BEFORE UPDATE OF project_id ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.project_id IS NOT NULL AND NEW.project_id IS NOT OLD.project_id
BEGIN
    SELECT RAISE(ABORT, 'A Chat conversation cannot move to another project');
END;

CREATE TRIGGER chat_channels_conversation_kind_insert
BEFORE INSERT ON chat_channels
WHEN NOT EXISTS (
    SELECT 1 FROM chat_conversations conversation
    WHERE conversation.id = NEW.conversation_id
      AND conversation.project_id IS NEW.project_id
      AND conversation.conversation_kind = 'channel'
)
BEGIN
    SELECT RAISE(ABORT, 'Chat channel conversation is invalid');
END;

CREATE TRIGGER chat_channels_default_name_insert
BEFORE INSERT ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.is_default = 1 AND NEW.name != 'general'
BEGIN
    SELECT RAISE(ABORT, 'The default Chat channel must be named general');
END;

CREATE TRIGGER chat_channels_default_protected_update
BEFORE UPDATE OF name, is_default, archived_at ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND OLD.is_default = 1 AND (
    NEW.name != OLD.name OR NEW.is_default != 1 OR NEW.archived_at IS NOT NULL
)
BEGIN
    SELECT RAISE(ABORT, 'The default Chat channel is protected');
END;

CREATE TRIGGER chat_channels_project_fixed_update
BEFORE UPDATE OF project_id ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.project_id IS NOT NULL AND NEW.project_id IS NOT OLD.project_id
BEGIN
    SELECT RAISE(ABORT, 'A Chat channel cannot move to another project');
END;

CREATE TRIGGER chat_channels_single_conversation_insert
BEFORE INSERT ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND EXISTS (
    SELECT 1 FROM chat_channels other WHERE other.conversation_id = NEW.conversation_id
)
BEGIN
    SELECT RAISE(ABORT, 'A Chat conversation has one channel');
END;

CREATE TRIGGER chat_channels_single_default_insert
BEFORE INSERT ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.is_default = 1 AND EXISTS (
    SELECT 1 FROM chat_channels other
    WHERE other.project_id = NEW.project_id AND other.is_default = 1
)
BEGIN
    SELECT RAISE(ABORT, 'A project has one default Chat channel');
END;

CREATE TRIGGER sync_values_chat_conversations_insert
BEFORE INSERT ON chat_conversations
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.conversation_kind) = 'text' AND instr(CAST(NEW.conversation_kind AS BLOB), x'00') = 0 AND length(NEW.conversation_kind) <= 32 AND length(CAST(NEW.conversation_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.last_activity_at) = 'text' AND instr(CAST(NEW.last_activity_at AS BLOB), x'00') = 0 AND trim(NEW.last_activity_at) <> '' AND length(CAST(NEW.last_activity_at AS BLOB)) <= 64)
    AND (NEW.archived_at IS NULL OR (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_conversations_update
BEFORE UPDATE OF conversation_kind, created_at, last_activity_at, archived_at, updated_at, project_id ON chat_conversations
WHEN ((typeof(NEW.conversation_kind) = 'text' AND instr(CAST(NEW.conversation_kind AS BLOB), x'00') = 0 AND length(NEW.conversation_kind) <= 32 AND length(CAST(NEW.conversation_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.last_activity_at) = 'text' AND instr(CAST(NEW.last_activity_at AS BLOB), x'00') = 0 AND trim(NEW.last_activity_at) <> '' AND length(CAST(NEW.last_activity_at AS BLOB)) <= 64)
    AND (NEW.archived_at IS NULL OR (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_chat_conversations
BEFORE UPDATE OF id, conversation_kind, created_at ON chat_conversations
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.conversation_kind IS NOT NEW.conversation_kind COLLATE BINARY OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_chat_conversations
BEFORE INSERT ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 360 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM chat_conversations WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_chat_conversations_insert
AFTER INSERT ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (360, NEW.id, 31, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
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
            | (CASE WHEN OLD.project_id IS NOT NEW.project_id COLLATE BINARY
                AND NOT (NEW.project_id IS NULL AND NOT EXISTS (SELECT 1 FROM projects WHERE id = OLD.project_id))
                THEN 16 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_conversations_delete
AFTER DELETE ON chat_conversations
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (360, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_chat_channels_insert
BEFORE INSERT ON chat_channels
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.conversation_id IS NULL OR (typeof(NEW.conversation_id) = 'text' AND instr(CAST(NEW.conversation_id AS BLOB), x'00') = 0 AND trim(NEW.conversation_id) <> '' AND length(CAST(NEW.conversation_id AS BLOB)) <= 128))
    AND (typeof(NEW.is_default) = 'integer' AND NEW.is_default IN (0, 1))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 80 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.topic) = 'text' AND instr(CAST(NEW.topic AS BLOB), x'00') = 0 AND length(NEW.topic) <= 250 AND length(CAST(NEW.topic AS BLOB)) <= 262144)
    AND (NEW.archived_at IS NULL OR (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.agent_access IS NULL OR (typeof(NEW.agent_access) = 'text' AND instr(CAST(NEW.agent_access AS BLOB), x'00') = 0 AND length(NEW.agent_access) <= 32 AND length(CAST(NEW.agent_access AS BLOB)) <= 262144))
    AND (typeof(NEW.agent_instructions) = 'text' AND instr(CAST(NEW.agent_instructions AS BLOB), x'00') = 0 AND length(NEW.agent_instructions) <= 16384 AND length(CAST(NEW.agent_instructions AS BLOB)) <= 262144)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_channels_update
BEFORE UPDATE OF conversation_id, is_default, created_at, name, topic, archived_at, updated_at, agent_access, agent_instructions, project_id ON chat_channels
WHEN ((NEW.conversation_id IS NULL OR (typeof(NEW.conversation_id) = 'text' AND instr(CAST(NEW.conversation_id AS BLOB), x'00') = 0 AND trim(NEW.conversation_id) <> '' AND length(CAST(NEW.conversation_id AS BLOB)) <= 128))
    AND (typeof(NEW.is_default) = 'integer' AND NEW.is_default IN (0, 1))
    AND (typeof(NEW.created_at) = 'text' AND instr(CAST(NEW.created_at AS BLOB), x'00') = 0 AND trim(NEW.created_at) <> '' AND length(CAST(NEW.created_at AS BLOB)) <= 64)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(NEW.name) <= 80 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.topic) = 'text' AND instr(CAST(NEW.topic AS BLOB), x'00') = 0 AND length(NEW.topic) <= 250 AND length(CAST(NEW.topic AS BLOB)) <= 262144)
    AND (NEW.archived_at IS NULL OR (typeof(NEW.archived_at) = 'text' AND instr(CAST(NEW.archived_at AS BLOB), x'00') = 0 AND trim(NEW.archived_at) <> '' AND length(CAST(NEW.archived_at AS BLOB)) <= 64))
    AND (typeof(NEW.updated_at) = 'text' AND instr(CAST(NEW.updated_at AS BLOB), x'00') = 0 AND trim(NEW.updated_at) <> '' AND length(CAST(NEW.updated_at AS BLOB)) <= 64)
    AND (NEW.agent_access IS NULL OR (typeof(NEW.agent_access) = 'text' AND instr(CAST(NEW.agent_access AS BLOB), x'00') = 0 AND length(NEW.agent_access) <= 32 AND length(CAST(NEW.agent_access AS BLOB)) <= 262144))
    AND (typeof(NEW.agent_instructions) = 'text' AND instr(CAST(NEW.agent_instructions AS BLOB), x'00') = 0 AND length(NEW.agent_instructions) <= 16384 AND length(CAST(NEW.agent_instructions AS BLOB)) <= 262144)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_chat_channels
BEFORE UPDATE OF id, conversation_id, is_default, created_at ON chat_channels
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.conversation_id IS NOT NEW.conversation_id COLLATE BINARY OR OLD.is_default IS NOT NEW.is_default OR OLD.created_at IS NOT NEW.created_at COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_chat_channels
BEFORE INSERT ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 364 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM chat_channels WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_chat_channels_insert
AFTER INSERT ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (364, NEW.id, 127, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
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
            | (CASE WHEN OLD.project_id IS NOT NEW.project_id COLLATE BINARY
                AND NOT (NEW.project_id IS NULL AND NOT EXISTS (SELECT 1 FROM projects WHERE id = OLD.project_id))
                THEN 64 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_chat_channels_delete
AFTER DELETE ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (364, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

COMMIT;

PRAGMA foreign_keys = ON;
