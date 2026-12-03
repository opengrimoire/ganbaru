-- The signed contact card a member publishes in a space, beside the display name, color, and
-- full name of the member directory (sync table 450), so the other members can send them a
-- contact request. It is empty until the member publishes one. The value guards and the update
-- capture trigger are recreated because they name the columns of the profile group.

ALTER TABLE collab_space_members ADD COLUMN card TEXT NOT NULL DEFAULT ''
  CHECK (length(card) <= 944);

DROP TRIGGER sync_values_collab_space_members_insert;
DROP TRIGGER sync_values_collab_space_members_update;
DROP TRIGGER sync_capture_collab_space_members_update;

CREATE TRIGGER sync_values_collab_space_members_insert
BEFORE INSERT ON collab_space_members
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)
    AND (typeof(NEW.full_name) = 'text' AND instr(CAST(NEW.full_name AS BLOB), x'00') = 0 AND length(NEW.full_name) <= 50 AND length(CAST(NEW.full_name AS BLOB)) <= 262144)
    AND (typeof(NEW.card) = 'text' AND instr(CAST(NEW.card AS BLOB), x'00') = 0 AND length(NEW.card) <= 944 AND length(CAST(NEW.card AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_collab_space_members_update
BEFORE UPDATE OF space_id, person_id, name, hue, full_name, card ON collab_space_members
WHEN ((typeof(NEW.space_id) = 'text' AND instr(CAST(NEW.space_id AS BLOB), x'00') = 0 AND length(NEW.space_id) <= 32 AND length(CAST(NEW.space_id AS BLOB)) <= 262144)
    AND (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND length(NEW.person_id) <= 39 AND length(CAST(NEW.person_id AS BLOB)) <= 262144)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 40 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.hue) = 'integer' AND NEW.hue BETWEEN 0 AND 359)
    AND (typeof(NEW.full_name) = 'text' AND instr(CAST(NEW.full_name AS BLOB), x'00') = 0 AND length(NEW.full_name) <= 50 AND length(CAST(NEW.full_name AS BLOB)) <= 262144)
    AND (typeof(NEW.card) = 'text' AND instr(CAST(NEW.card AS BLOB), x'00') = 0 AND length(NEW.card) <= 944 AND length(CAST(NEW.card AS BLOB)) <= 262144)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_collab_space_members_update
AFTER UPDATE ON collab_space_members
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 450, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY OR OLD.hue IS NOT NEW.hue OR OLD.full_name IS NOT NEW.full_name COLLATE BINARY OR OLD.card IS NOT NEW.card COLLATE BINARY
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
