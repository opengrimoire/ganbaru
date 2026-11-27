-- Published agents of shared spaces (sync table 452): the name, avatar hue, and provider label
-- of each agent a member publishes in a space, one row per space and agent. The row lives in the
-- space it names and only the member who owns the agent writes it. A published agent id is
-- `agent-of:`, the owner's 32 digest characters, `:`, and 32 hexadecimal digits; the sync
-- adapter checks that it names the row's person. Provider configuration, paths, credentials, and
-- approvals never enter this table.

CREATE TABLE collab_space_agents (
  space_id TEXT NOT NULL CHECK (length(space_id) = 32 AND space_id NOT GLOB '*[^0-9a-f]*'),
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  agent_id TEXT NOT NULL CHECK (
      length(agent_id) = 74
      AND substr(agent_id, 1, 9) = 'agent-of:'
      AND substr(agent_id, 10, 32) = substr(person_id, 8, 32)
      AND substr(agent_id, 42, 1) = ':'
      AND substr(agent_id, 43) NOT GLOB '*[^0-9a-f]*'
  ),
  name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 40),
  hue INTEGER NOT NULL CHECK (hue BETWEEN 0 AND 359),
  provider_label TEXT NOT NULL CHECK (length(trim(provider_label)) BETWEEN 1 AND 40),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (space_id, person_id, agent_id)
) STRICT;
CREATE UNIQUE INDEX idx_collab_space_agents_sync_key ON collab_space_agents(sync_key);

CREATE TRIGGER collab_space_agents_sync_key_insert
BEFORE INSERT ON collab_space_agents
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Published agent sync key is required');
END;

CREATE TRIGGER collab_space_agents_sync_key_update
BEFORE UPDATE OF sync_key ON collab_space_agents
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Published agent sync key is required');
END;

CREATE TRIGGER sync_values_collab_space_agents_insert
BEFORE INSERT ON collab_space_agents
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 74 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)
    AND (typeof(NEW.provider_label) = 'text' AND instr(CAST(NEW.provider_label AS BLOB), x'00') = 0 AND length(trim(NEW.provider_label)) BETWEEN 1 AND 40 AND length(CAST(NEW.provider_label AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collab_space_agents_update
BEFORE UPDATE OF space_id, person_id, agent_id, name, hue, provider_label ON collab_space_agents
WHEN ((typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 74 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)
    AND (typeof(NEW.provider_label) = 'text' AND instr(CAST(NEW.provider_label AS BLOB), x'00') = 0 AND length(trim(NEW.provider_label)) BETWEEN 1 AND 40 AND length(CAST(NEW.provider_label AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_collab_space_agents
BEFORE UPDATE OF sync_key, space_id, person_id, agent_id ON collab_space_agents
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.space_id IS NOT NEW.space_id COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY OR OLD.agent_id IS NOT NEW.agent_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_collab_space_agents_insert
AFTER INSERT ON collab_space_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (452, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_space_agents_update
AFTER UPDATE ON collab_space_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 452, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY OR OLD.hue IS NOT NEW.hue OR OLD.provider_label IS NOT NEW.provider_label COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 452, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_space_agents_delete
AFTER DELETE ON collab_space_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (452, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
