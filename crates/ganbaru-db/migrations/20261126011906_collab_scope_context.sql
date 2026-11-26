-- Scope context of shared spaces (sync table 451): the kind, title, icon, and color of the
-- nearest ancestors of a space's shared root that its managers choose to show, one row per space
-- and position, nearest at 0. A member who cannot see the ancestors still gets a place to show
-- the root. The row lives in the space it names and only a person holding `manage_space` writes
-- it. A space id is 32 lowercase hexadecimal characters.

CREATE TABLE collab_scope_context (
  space_id TEXT NOT NULL CHECK (length(space_id) = 32 AND space_id NOT GLOB '*[^0-9a-f]*'),
  position INTEGER NOT NULL CHECK (position BETWEEN 0 AND 3),
  kind TEXT NOT NULL CHECK (kind IN ('project', 'notes_folder')),
  title TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 200),
  icon TEXT CHECK (icon IS NULL OR length(icon) <= 128),
  color INTEGER CHECK (color IS NULL OR color BETWEEN 0 AND 31),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (space_id, position)
) STRICT;
CREATE UNIQUE INDEX idx_collab_scope_context_sync_key ON collab_scope_context(sync_key);

CREATE TRIGGER collab_scope_context_sync_key_insert
BEFORE INSERT ON collab_scope_context
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Scope context sync key is required');
END;

CREATE TRIGGER collab_scope_context_sync_key_update
BEFORE UPDATE OF sync_key ON collab_scope_context
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Scope context sync key is required');
END;

CREATE TRIGGER sync_values_collab_scope_context_insert
BEFORE INSERT ON collab_scope_context
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.position) = 'integer' AND NEW.position BETWEEN 0 AND 3)
    AND (typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 12 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(trim(NEW.title)) BETWEEN 1 AND 200 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (NEW.icon IS NULL OR (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(NEW.icon) <= 128 AND length(CAST(NEW.icon AS BLOB)) <= 262144))
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collab_scope_context_update
BEFORE UPDATE OF space_id, position, kind, title, icon, color ON collab_scope_context
WHEN ((typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.position) = 'integer' AND NEW.position BETWEEN 0 AND 3)
    AND (typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 12 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.title) = 'text' AND instr(CAST(NEW.title AS BLOB), x'00') = 0 AND length(trim(NEW.title)) BETWEEN 1 AND 200 AND length(CAST(NEW.title AS BLOB)) <= 262144)
    AND (NEW.icon IS NULL OR (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(NEW.icon) <= 128 AND length(CAST(NEW.icon AS BLOB)) <= 262144))
    AND (NEW.color IS NULL OR (typeof(NEW.color) = 'integer' AND NEW.color BETWEEN 0 AND 31))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_collab_scope_context
BEFORE UPDATE OF sync_key, space_id, position ON collab_scope_context
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.space_id IS NOT NEW.space_id COLLATE BINARY OR OLD.position IS NOT NEW.position) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_collab_scope_context_insert
AFTER INSERT ON collab_scope_context
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (451, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_scope_context_update
AFTER UPDATE ON collab_scope_context
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 451, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.kind IS NOT NEW.kind COLLATE BINARY OR OLD.title IS NOT NEW.title COLLATE BINARY OR OLD.icon IS NOT NEW.icon COLLATE BINARY OR OLD.color IS NOT NEW.color
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 451, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_collab_scope_context_delete
AFTER DELETE ON collab_scope_context
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (451, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
