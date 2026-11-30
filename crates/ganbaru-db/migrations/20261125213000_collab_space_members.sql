-- Member directory of shared spaces (sync table 450): the display name and color each member
-- publishes in a space, one row per space and person. The row lives in the space it names and
-- only that member writes it, so people who are not contacts still show a name. A person id is
-- `person:` plus the key digest and a space id is 32 lowercase hexadecimal characters.

CREATE TABLE collab_space_members (
  space_id TEXT NOT NULL CHECK (length(space_id) = 32 AND space_id NOT GLOB '*[^0-9a-f]*'),
  person_id TEXT NOT NULL CHECK (length(person_id) = 39 AND substr(person_id, 1, 7) = 'person:'),
  name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 40),
  hue INTEGER NOT NULL CHECK (hue BETWEEN 0 AND 359),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (space_id, person_id)
) STRICT;
CREATE UNIQUE INDEX idx_collab_space_members_sync_key ON collab_space_members(sync_key);

CREATE TRIGGER collab_space_members_sync_key_insert
BEFORE INSERT ON collab_space_members
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Space member sync key is required');
END;

CREATE TRIGGER collab_space_members_sync_key_update
BEFORE UPDATE OF sync_key ON collab_space_members
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Space member sync key is required');
END;

CREATE TRIGGER sync_values_collab_space_members_insert
BEFORE INSERT ON collab_space_members
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collab_space_members_update
BEFORE UPDATE OF space_id, person_id, name, hue ON collab_space_members
WHEN ((typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_collab_space_members
BEFORE UPDATE OF sync_key, space_id, person_id ON collab_space_members
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.space_id IS NOT NEW.space_id COLLATE BINARY OR OLD.person_id IS NOT NEW.person_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_collab_space_members_insert
AFTER INSERT ON collab_space_members
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (450, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_space_members_update
AFTER UPDATE ON collab_space_members
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 450, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY OR OLD.hue IS NOT NEW.hue
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 450, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_space_members_delete
AFTER DELETE ON collab_space_members
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (450, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
