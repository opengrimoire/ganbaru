-- Spotify playlists have a cover of their own, apart from the covers of their songs.
ALTER TABLE music_source_collections ADD COLUMN spotify_image_id TEXT
  CHECK (spotify_image_id IS NULL
      OR (length(spotify_image_id) = 40 AND spotify_image_id NOT GLOB '*[^0-9a-f]*'));

DROP TRIGGER sync_values_music_source_collections_insert;
DROP TRIGGER sync_values_music_source_collections_update;
DROP TRIGGER sync_capture_music_source_collections_insert;
DROP TRIGGER sync_capture_music_source_collections_update;

CREATE TRIGGER sync_values_music_source_collections_insert
BEFORE INSERT ON music_source_collections
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 32 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.identity_key) = 'text' AND instr(CAST(NEW.identity_key AS BLOB), x'00') = 0 AND length(trim(NEW.identity_key)) BETWEEN 1 AND 8192 AND length(CAST(NEW.identity_key AS BLOB)) <= 262144)
    AND (NEW.local_root_id IS NULL OR (typeof(NEW.local_root_id) = 'text' AND instr(CAST(NEW.local_root_id AS BLOB), x'00') = 0 AND trim(NEW.local_root_id) <> '' AND length(CAST(NEW.local_root_id AS BLOB)) <= 128))
    AND (NEW.youtube_playlist_id IS NULL OR (typeof(NEW.youtube_playlist_id) = 'text' AND instr(CAST(NEW.youtube_playlist_id AS BLOB), x'00') = 0 AND length(NEW.youtube_playlist_id) <= 128 AND length(CAST(NEW.youtube_playlist_id AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 500 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.discovery_enabled) = 'integer' AND NEW.discovery_enabled IN (0, 1))
    AND (NEW.removed_at_ms IS NULL OR (typeof(NEW.removed_at_ms) = 'integer' AND NEW.removed_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_source_collections_update
BEFORE UPDATE OF kind, identity_key, local_root_id, youtube_playlist_id, created_at_ms, name, discovery_enabled, removed_at_ms, updated_at_ms, spotify_image_id ON music_source_collections
WHEN ((typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 32 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.identity_key) = 'text' AND instr(CAST(NEW.identity_key AS BLOB), x'00') = 0 AND length(trim(NEW.identity_key)) BETWEEN 1 AND 8192 AND length(CAST(NEW.identity_key AS BLOB)) <= 262144)
    AND (NEW.local_root_id IS NULL OR (typeof(NEW.local_root_id) = 'text' AND instr(CAST(NEW.local_root_id AS BLOB), x'00') = 0 AND trim(NEW.local_root_id) <> '' AND length(CAST(NEW.local_root_id AS BLOB)) <= 128))
    AND (NEW.youtube_playlist_id IS NULL OR (typeof(NEW.youtube_playlist_id) = 'text' AND instr(CAST(NEW.youtube_playlist_id AS BLOB), x'00') = 0 AND length(NEW.youtube_playlist_id) <= 128 AND length(CAST(NEW.youtube_playlist_id AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 500 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.discovery_enabled) = 'integer' AND NEW.discovery_enabled IN (0, 1))
    AND (NEW.removed_at_ms IS NULL OR (typeof(NEW.removed_at_ms) = 'integer' AND NEW.removed_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_source_collections_insert
AFTER INSERT ON music_source_collections
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (53, NEW.id, 127, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_source_collections_update
AFTER UPDATE ON music_source_collections
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 53, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.created_at_ms IS NOT NEW.created_at_ms
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.discovery_enabled IS NOT NEW.discovery_enabled
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.removed_at_ms IS NOT NEW.removed_at_ms
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.spotify_image_id IS NOT NEW.spotify_image_id COLLATE BINARY
                THEN 64 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
