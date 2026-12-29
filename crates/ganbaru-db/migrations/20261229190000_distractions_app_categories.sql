CREATE TABLE distractions_app_category_rules (
  id TEXT PRIMARY KEY,
  enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
);

CREATE TABLE distractions_app_list_rules (
  id TEXT PRIMARY KEY,
  list_kind TEXT NOT NULL CHECK (list_kind IN ('exception', 'category')),
  scope TEXT NOT NULL,
  platform TEXT NOT NULL CHECK (platform IN ('desktop', 'mobile')),
  identity TEXT NOT NULL,
  category_id TEXT REFERENCES distractions_custom_categories(id) ON DELETE CASCADE,
  display_name TEXT NOT NULL,
  match_names_json TEXT NOT NULL DEFAULT '[]',
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms > 0)
);
CREATE INDEX idx_distractions_app_list_rules_category ON distractions_app_list_rules(category_id);

CREATE TABLE distractions_usage_limit_categories (
  id TEXT PRIMARY KEY,
  limit_id TEXT NOT NULL REFERENCES distractions_usage_limits(id) ON DELETE CASCADE,
  category_id TEXT NOT NULL,
  custom_category_id TEXT REFERENCES distractions_custom_categories(id) ON DELETE CASCADE,
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms > 0)
);
CREATE INDEX idx_distractions_usage_limit_categories_limit ON distractions_usage_limit_categories(limit_id);
CREATE INDEX idx_distractions_usage_limit_categories_custom ON distractions_usage_limit_categories(custom_category_id);

CREATE TRIGGER sync_values_distractions_app_category_rules_insert
BEFORE INSERT ON distractions_app_category_rules
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.enabled) = 'integer' AND NEW.enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_distractions_app_category_rules_update
BEFORE UPDATE OF enabled ON distractions_app_category_rules
WHEN ((typeof(NEW.enabled) = 'integer' AND NEW.enabled IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_distractions_app_category_rules
BEFORE UPDATE OF id ON distractions_app_category_rules
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_distractions_app_category_rules_insert
AFTER INSERT ON distractions_app_category_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (281, NEW.id, 3, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_distractions_app_category_rules_update
AFTER UPDATE ON distractions_app_category_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 281, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.enabled IS NOT NEW.enabled
                THEN 1 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_distractions_app_category_rules_delete
AFTER DELETE ON distractions_app_category_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (281, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_distractions_app_list_rules_insert
BEFORE INSERT ON distractions_app_list_rules
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.list_kind) = 'text' AND instr(CAST(NEW.list_kind AS BLOB), x'00') = 0 AND length(NEW.list_kind) <= 16 AND length(CAST(NEW.list_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.scope) = 'text' AND instr(CAST(NEW.scope AS BLOB), x'00') = 0 AND length(NEW.scope) <= 80 AND length(CAST(NEW.scope AS BLOB)) <= 262144)
    AND (typeof(NEW.platform) = 'text' AND instr(CAST(NEW.platform AS BLOB), x'00') = 0 AND length(NEW.platform) <= 16 AND length(CAST(NEW.platform AS BLOB)) <= 262144)
    AND (typeof(NEW.identity) = 'text' AND instr(CAST(NEW.identity AS BLOB), x'00') = 0 AND length(trim(NEW.identity)) BETWEEN 1 AND 255 AND length(CAST(NEW.identity AS BLOB)) <= 262144)
    AND (NEW.category_id IS NULL OR (typeof(NEW.category_id) = 'text' AND instr(CAST(NEW.category_id AS BLOB), x'00') = 0 AND trim(NEW.category_id) <> '' AND length(CAST(NEW.category_id AS BLOB)) <= 128))
    AND (typeof(NEW.display_name) = 'text' AND instr(CAST(NEW.display_name AS BLOB), x'00') = 0 AND length(trim(NEW.display_name)) BETWEEN 1 AND 80 AND length(CAST(NEW.display_name AS BLOB)) <= 262144)
    AND (typeof(NEW.match_names_json) = 'text' AND instr(CAST(NEW.match_names_json AS BLOB), x'00') = 0 AND length(NEW.match_names_json) <= 10434 AND length(CAST(NEW.match_names_json AS BLOB)) <= 262144)
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_distractions_app_list_rules_update
BEFORE UPDATE OF list_kind, scope, platform, identity, category_id, display_name, match_names_json, created_at_ms ON distractions_app_list_rules
WHEN ((typeof(NEW.list_kind) = 'text' AND instr(CAST(NEW.list_kind AS BLOB), x'00') = 0 AND length(NEW.list_kind) <= 16 AND length(CAST(NEW.list_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.scope) = 'text' AND instr(CAST(NEW.scope AS BLOB), x'00') = 0 AND length(NEW.scope) <= 80 AND length(CAST(NEW.scope AS BLOB)) <= 262144)
    AND (typeof(NEW.platform) = 'text' AND instr(CAST(NEW.platform AS BLOB), x'00') = 0 AND length(NEW.platform) <= 16 AND length(CAST(NEW.platform AS BLOB)) <= 262144)
    AND (typeof(NEW.identity) = 'text' AND instr(CAST(NEW.identity AS BLOB), x'00') = 0 AND length(trim(NEW.identity)) BETWEEN 1 AND 255 AND length(CAST(NEW.identity AS BLOB)) <= 262144)
    AND (NEW.category_id IS NULL OR (typeof(NEW.category_id) = 'text' AND instr(CAST(NEW.category_id AS BLOB), x'00') = 0 AND trim(NEW.category_id) <> '' AND length(CAST(NEW.category_id AS BLOB)) <= 128))
    AND (typeof(NEW.display_name) = 'text' AND instr(CAST(NEW.display_name AS BLOB), x'00') = 0 AND length(trim(NEW.display_name)) BETWEEN 1 AND 80 AND length(CAST(NEW.display_name AS BLOB)) <= 262144)
    AND (typeof(NEW.match_names_json) = 'text' AND instr(CAST(NEW.match_names_json AS BLOB), x'00') = 0 AND length(NEW.match_names_json) <= 10434 AND length(CAST(NEW.match_names_json AS BLOB)) <= 262144)
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_distractions_app_list_rules
BEFORE UPDATE OF id, list_kind, scope, platform, identity ON distractions_app_list_rules
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.list_kind IS NOT NEW.list_kind COLLATE BINARY OR OLD.scope IS NOT NEW.scope COLLATE BINARY OR OLD.platform IS NOT NEW.platform COLLATE BINARY OR OLD.identity IS NOT NEW.identity COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_distractions_app_list_rules_insert
AFTER INSERT ON distractions_app_list_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (282, NEW.id, 31, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_distractions_app_list_rules_update
AFTER UPDATE ON distractions_app_list_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 282, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.category_id IS NOT NEW.category_id COLLATE BINARY
                AND NOT (NEW.category_id IS NULL AND NOT EXISTS (SELECT 1 FROM distractions_custom_categories WHERE id = OLD.category_id))
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.display_name IS NOT NEW.display_name COLLATE BINARY OR OLD.match_names_json IS NOT NEW.match_names_json COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.created_at_ms IS NOT NEW.created_at_ms
                THEN 8 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_distractions_app_list_rules_delete
AFTER DELETE ON distractions_app_list_rules
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (282, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_distractions_usage_limit_categories_insert
BEFORE INSERT ON distractions_usage_limit_categories
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (NEW.limit_id IS NULL OR (typeof(NEW.limit_id) = 'text' AND instr(CAST(NEW.limit_id AS BLOB), x'00') = 0 AND trim(NEW.limit_id) <> '' AND length(CAST(NEW.limit_id AS BLOB)) <= 128))
    AND (typeof(NEW.category_id) = 'text' AND instr(CAST(NEW.category_id AS BLOB), x'00') = 0 AND length(trim(NEW.category_id)) BETWEEN 1 AND 80 AND length(CAST(NEW.category_id AS BLOB)) <= 262144)
    AND (NEW.custom_category_id IS NULL OR (typeof(NEW.custom_category_id) = 'text' AND instr(CAST(NEW.custom_category_id AS BLOB), x'00') = 0 AND trim(NEW.custom_category_id) <> '' AND length(CAST(NEW.custom_category_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_distractions_usage_limit_categories_update
BEFORE UPDATE OF limit_id, category_id, custom_category_id, created_at_ms ON distractions_usage_limit_categories
WHEN ((NEW.limit_id IS NULL OR (typeof(NEW.limit_id) = 'text' AND instr(CAST(NEW.limit_id AS BLOB), x'00') = 0 AND trim(NEW.limit_id) <> '' AND length(CAST(NEW.limit_id AS BLOB)) <= 128))
    AND (typeof(NEW.category_id) = 'text' AND instr(CAST(NEW.category_id AS BLOB), x'00') = 0 AND length(trim(NEW.category_id)) BETWEEN 1 AND 80 AND length(CAST(NEW.category_id AS BLOB)) <= 262144)
    AND (NEW.custom_category_id IS NULL OR (typeof(NEW.custom_category_id) = 'text' AND instr(CAST(NEW.custom_category_id AS BLOB), x'00') = 0 AND trim(NEW.custom_category_id) <> '' AND length(CAST(NEW.custom_category_id AS BLOB)) <= 128))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_distractions_usage_limit_categories
BEFORE UPDATE OF id, limit_id, category_id ON distractions_usage_limit_categories
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.limit_id IS NOT NEW.limit_id COLLATE BINARY OR OLD.category_id IS NOT NEW.category_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_distractions_usage_limit_categories_insert
AFTER INSERT ON distractions_usage_limit_categories
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (283, NEW.id, 15, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_distractions_usage_limit_categories_update
AFTER UPDATE ON distractions_usage_limit_categories
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 283, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.custom_category_id IS NOT NEW.custom_category_id COLLATE BINARY
                AND NOT (NEW.custom_category_id IS NULL AND NOT EXISTS (SELECT 1 FROM distractions_custom_categories WHERE id = OLD.custom_category_id))
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.created_at_ms IS NOT NEW.created_at_ms
                THEN 4 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_distractions_usage_limit_categories_delete
AFTER DELETE ON distractions_usage_limit_categories
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (283, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
