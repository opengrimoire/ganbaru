-- Agent grants of shared spaces (sync table 453): who may ask a member's published agent for
-- work in a space and the most access that work gets. A grant names one person, or `everyone`
-- for every member of the space, and never the agent's owner. Its ceiling is talk, read, or ask;
-- own is never grantable. Only the owner writes the row, and the sync adapter checks that the
-- agent id names the row's person. A revocation keeps the row with `revoked` set, so it outranks
-- a concurrent grant when the rows merge.

CREATE TABLE collab_agent_grants (
  space_id TEXT NOT NULL CHECK (length(space_id) = 32 AND space_id NOT GLOB '*[^0-9a-f]*'),
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  agent_id TEXT NOT NULL CHECK (
      length(agent_id) = 74
      AND substr(agent_id, 1, 9) = 'agent-of:'
      AND substr(agent_id, 10, 32) = substr(person_id, 8, 32)
      AND substr(agent_id, 42, 1) = ':'
      AND substr(agent_id, 43) NOT GLOB '*[^0-9a-f]*'
  ),
  grantee TEXT NOT NULL CHECK (
      grantee <> person_id
      AND (
          grantee = 'everyone'
          OR (length(grantee) = 39 AND substr(grantee, 1, 7) = 'person:')
      )
  ),
  ceiling TEXT NOT NULL CHECK (ceiling IN ('talk', 'read', 'ask')),
  revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (space_id, person_id, agent_id, grantee)
) STRICT;
CREATE UNIQUE INDEX idx_collab_agent_grants_sync_key ON collab_agent_grants(sync_key);

CREATE TRIGGER collab_agent_grants_sync_key_insert
BEFORE INSERT ON collab_agent_grants
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Agent grant sync key is required');
END;

CREATE TRIGGER collab_agent_grants_sync_key_update
BEFORE UPDATE OF sync_key ON collab_agent_grants
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Agent grant sync key is required');
END;

CREATE TRIGGER sync_values_collab_agent_grants_insert
BEFORE INSERT ON collab_agent_grants
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 74 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144)
    AND (typeof(NEW.grantee) = 'text' AND instr(CAST(NEW.grantee AS BLOB), x'00') = 0 AND length(NEW.grantee) <= 39 AND length(CAST(NEW.grantee AS BLOB)) <= 262144)
    AND (typeof(NEW.ceiling) = 'text' AND instr(CAST(NEW.ceiling AS BLOB), x'00') = 0 AND length(NEW.ceiling) <= 4 AND length(CAST(NEW.ceiling AS BLOB)) <= 262144)
    AND (typeof(NEW.revoked) = 'integer' AND NEW.revoked BETWEEN 0 AND 1)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collab_agent_grants_update
BEFORE UPDATE OF space_id, person_id, agent_id, grantee, ceiling, revoked ON collab_agent_grants
WHEN ((typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND length(NEW.agent_id) <= 74 AND length(CAST(NEW.agent_id AS BLOB)) <= 262144)
    AND (typeof(NEW.grantee) = 'text' AND instr(CAST(NEW.grantee AS BLOB), x'00') = 0 AND length(NEW.grantee) <= 39 AND length(CAST(NEW.grantee AS BLOB)) <= 262144)
    AND (typeof(NEW.ceiling) = 'text' AND instr(CAST(NEW.ceiling AS BLOB), x'00') = 0 AND length(NEW.ceiling) <= 4 AND length(CAST(NEW.ceiling AS BLOB)) <= 262144)
    AND (typeof(NEW.revoked) = 'integer' AND NEW.revoked BETWEEN 0 AND 1)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_collab_agent_grants
BEFORE UPDATE OF sync_key, space_id, person_id, agent_id, grantee ON collab_agent_grants
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.space_id IS NOT NEW.space_id COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY OR OLD.agent_id IS NOT NEW.agent_id COLLATE BINARY OR OLD.grantee IS NOT NEW.grantee COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_collab_agent_grants_insert
AFTER INSERT ON collab_agent_grants
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (453, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_agent_grants_update
AFTER UPDATE ON collab_agent_grants
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 453, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.ceiling IS NOT NEW.ceiling COLLATE BINARY OR OLD.revoked IS NOT NEW.revoked
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 453, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_agent_grants_delete
AFTER DELETE ON collab_agent_grants
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (453, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
