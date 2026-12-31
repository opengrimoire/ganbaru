-- Local files of chosen playlists travel to the user's other devices. A playlist carries the
-- choice, and each item names the one copy of its file, so a track in several playlists is stored once.
ALTER TABLE music_playlists ADD COLUMN sync_files INTEGER NOT NULL DEFAULT 0
  CHECK (sync_files IN (0, 1));

ALTER TABLE music_library_items ADD COLUMN file_sha256 TEXT
  CHECK (file_sha256 IS NULL
      OR (length(file_sha256) = 64 AND file_sha256 NOT GLOB '*[^0-9a-f]*'));
ALTER TABLE music_library_items ADD COLUMN file_content_type TEXT;
ALTER TABLE music_library_items ADD COLUMN file_byte_size INTEGER
  CHECK ((file_sha256 IS NULL AND file_content_type IS NULL AND file_byte_size IS NULL)
      OR (file_sha256 IS NOT NULL AND file_content_type IS NOT NULL
          AND file_byte_size IS NOT NULL AND file_byte_size BETWEEN 1 AND 67108864));
-- Device-local: whether this device holds the synced copy of the file.
ALTER TABLE music_library_items ADD COLUMN file_received INTEGER NOT NULL DEFAULT 0
  CHECK (file_received IN (0, 1));

DROP TRIGGER sync_values_music_playlists_insert;
DROP TRIGGER sync_values_music_playlists_update;
DROP TRIGGER sync_capture_music_playlists_insert;
DROP TRIGGER sync_capture_music_playlists_update;
DROP TRIGGER sync_values_music_library_items_insert;
DROP TRIGGER sync_values_music_library_items_update;
DROP TRIGGER sync_capture_music_library_items_insert;
DROP TRIGGER sync_capture_music_library_items_update;

CREATE TRIGGER sync_values_music_playlists_insert
BEFORE INSERT ON music_playlists
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 200 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(NEW.icon) <= 500 AND length(CAST(NEW.icon AS BLOB)) <= 262144)
    AND (typeof(NEW.shuffle_enabled) = 'integer' AND NEW.shuffle_enabled IN (0, 1))
    AND (typeof(NEW.repeat_mode) = 'text' AND instr(CAST(NEW.repeat_mode AS BLOB), x'00') = 0 AND length(NEW.repeat_mode) <= 32 AND length(CAST(NEW.repeat_mode AS BLOB)) <= 262144)
    AND (typeof(NEW.mix_enabled) = 'integer' AND NEW.mix_enabled IN (0, 1))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807)
    AND (typeof(NEW.sync_files) = 'integer' AND NEW.sync_files IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_playlists_update
BEFORE UPDATE OF created_at_ms, name, icon, shuffle_enabled, repeat_mode, mix_enabled, order_key, updated_at_ms, sync_files ON music_playlists
WHEN ((typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 200 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(NEW.icon) <= 500 AND length(CAST(NEW.icon AS BLOB)) <= 262144)
    AND (typeof(NEW.shuffle_enabled) = 'integer' AND NEW.shuffle_enabled IN (0, 1))
    AND (typeof(NEW.repeat_mode) = 'text' AND instr(CAST(NEW.repeat_mode AS BLOB), x'00') = 0 AND length(NEW.repeat_mode) <= 32 AND length(CAST(NEW.repeat_mode AS BLOB)) <= 262144)
    AND (typeof(NEW.mix_enabled) = 'integer' AND NEW.mix_enabled IN (0, 1))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807)
    AND (typeof(NEW.sync_files) = 'integer' AND NEW.sync_files IN (0, 1))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_playlists_insert
AFTER INSERT ON music_playlists
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (55, NEW.id, 127, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_playlists_update
AFTER UPDATE ON music_playlists
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 55, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.icon IS NOT NEW.icon COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.shuffle_enabled IS NOT NEW.shuffle_enabled OR OLD.repeat_mode IS NOT NEW.repeat_mode COLLATE BINARY OR OLD.mix_enabled IS NOT NEW.mix_enabled
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.order_key IS NOT NEW.order_key COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.sync_files IS NOT NEW.sync_files
                THEN 64 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_values_music_library_items_insert
BEFORE INSERT ON music_library_items
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.source_kind) = 'text' AND instr(CAST(NEW.source_kind AS BLOB), x'00') = 0 AND length(NEW.source_kind) <= 32 AND length(CAST(NEW.source_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.identity_key) = 'text' AND instr(CAST(NEW.identity_key AS BLOB), x'00') = 0 AND length(trim(NEW.identity_key)) BETWEEN 1 AND 8192 AND length(CAST(NEW.identity_key AS BLOB)) <= 262144)
    AND (NEW.youtube_video_id IS NULL OR (typeof(NEW.youtube_video_id) = 'text' AND instr(CAST(NEW.youtube_video_id AS BLOB), x'00') = 0 AND length(NEW.youtube_video_id) <= 128 AND length(CAST(NEW.youtube_video_id AS BLOB)) <= 262144))
    AND (typeof(NEW.discovered_at_ms) = 'integer' AND NEW.discovered_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.media_kind) = 'text' AND instr(CAST(NEW.media_kind AS BLOB), x'00') = 0 AND length(NEW.media_kind) <= 32 AND length(CAST(NEW.media_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.original_title) = 'text' AND instr(CAST(NEW.original_title AS BLOB), x'00') = 0 AND length(NEW.original_title) <= 500 AND length(CAST(NEW.original_title AS BLOB)) <= 262144)
    AND (typeof(NEW.original_artist) = 'text' AND instr(CAST(NEW.original_artist AS BLOB), x'00') = 0 AND length(NEW.original_artist) <= 500 AND length(CAST(NEW.original_artist AS BLOB)) <= 262144)
    AND (typeof(NEW.original_album) = 'text' AND instr(CAST(NEW.original_album AS BLOB), x'00') = 0 AND length(NEW.original_album) <= 500 AND length(CAST(NEW.original_album AS BLOB)) <= 262144)
    AND (NEW.original_track_number IS NULL OR (typeof(NEW.original_track_number) = 'integer' AND NEW.original_track_number BETWEEN 1 AND 9223372036854775807))
    AND (NEW.duration_ms IS NULL OR (typeof(NEW.duration_ms) = 'integer' AND NEW.duration_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.metadata_resolved) = 'integer' AND NEW.metadata_resolved IN (0, 1))
    AND (NEW.title_override IS NULL OR (typeof(NEW.title_override) = 'text' AND instr(CAST(NEW.title_override AS BLOB), x'00') = 0 AND length(NEW.title_override) <= 500 AND length(CAST(NEW.title_override AS BLOB)) <= 262144))
    AND (NEW.artist_override IS NULL OR (typeof(NEW.artist_override) = 'text' AND instr(CAST(NEW.artist_override AS BLOB), x'00') = 0 AND length(NEW.artist_override) <= 500 AND length(CAST(NEW.artist_override AS BLOB)) <= 262144))
    AND (NEW.album_override IS NULL OR (typeof(NEW.album_override) = 'text' AND instr(CAST(NEW.album_override AS BLOB), x'00') = 0 AND length(NEW.album_override) <= 500 AND length(CAST(NEW.album_override AS BLOB)) <= 262144))
    AND (NEW.artwork_override IS NULL OR (typeof(NEW.artwork_override) = 'text' AND instr(CAST(NEW.artwork_override AS BLOB), x'00') = 0 AND length(NEW.artwork_override) <= 128 AND length(CAST(NEW.artwork_override AS BLOB)) <= 262144))
    AND (NEW.artwork_override_byte_size IS NULL OR (typeof(NEW.artwork_override_byte_size) = 'integer' AND NEW.artwork_override_byte_size BETWEEN 1 AND 10485760))
    AND (typeof(NEW.review_state) = 'text' AND instr(CAST(NEW.review_state AS BLOB), x'00') = 0 AND length(NEW.review_state) <= 32 AND length(CAST(NEW.review_state AS BLOB)) <= 262144)
    AND (NEW.review_changed_at_ms IS NULL OR (typeof(NEW.review_changed_at_ms) = 'integer' AND NEW.review_changed_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.review_deferred_until_ms IS NULL OR (typeof(NEW.review_deferred_until_ms) = 'integer' AND NEW.review_deferred_until_ms BETWEEN 1 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (NEW.youtube_resolution_state IS NULL OR (typeof(NEW.youtube_resolution_state) = 'text' AND instr(CAST(NEW.youtube_resolution_state AS BLOB), x'00') = 0 AND length(NEW.youtube_resolution_state) <= 32 AND length(CAST(NEW.youtube_resolution_state AS BLOB)) <= 262144))
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))
    AND (NEW.file_sha256 IS NULL OR (typeof(NEW.file_sha256) = 'text' AND instr(CAST(NEW.file_sha256 AS BLOB), x'00') = 0 AND length(NEW.file_sha256) <= 64 AND length(CAST(NEW.file_sha256 AS BLOB)) <= 262144))
    AND (NEW.file_content_type IS NULL OR (typeof(NEW.file_content_type) = 'text' AND instr(CAST(NEW.file_content_type AS BLOB), x'00') = 0 AND length(NEW.file_content_type) <= 64 AND length(CAST(NEW.file_content_type AS BLOB)) <= 262144))
    AND (NEW.file_byte_size IS NULL OR (typeof(NEW.file_byte_size) = 'integer' AND NEW.file_byte_size BETWEEN 1 AND 67108864))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_library_items_update
BEFORE UPDATE OF source_kind, identity_key, youtube_video_id, discovered_at_ms, media_kind, original_title, original_artist, original_album, original_track_number, duration_ms, metadata_resolved, title_override, artist_override, album_override, artwork_override, artwork_override_byte_size, review_state, review_changed_at_ms, review_deferred_until_ms, updated_at_ms, youtube_resolution_state, spotify_image_id, file_sha256, file_content_type, file_byte_size ON music_library_items
WHEN ((typeof(NEW.source_kind) = 'text' AND instr(CAST(NEW.source_kind AS BLOB), x'00') = 0 AND length(NEW.source_kind) <= 32 AND length(CAST(NEW.source_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.identity_key) = 'text' AND instr(CAST(NEW.identity_key AS BLOB), x'00') = 0 AND length(trim(NEW.identity_key)) BETWEEN 1 AND 8192 AND length(CAST(NEW.identity_key AS BLOB)) <= 262144)
    AND (NEW.youtube_video_id IS NULL OR (typeof(NEW.youtube_video_id) = 'text' AND instr(CAST(NEW.youtube_video_id AS BLOB), x'00') = 0 AND length(NEW.youtube_video_id) <= 128 AND length(CAST(NEW.youtube_video_id AS BLOB)) <= 262144))
    AND (typeof(NEW.discovered_at_ms) = 'integer' AND NEW.discovered_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.media_kind) = 'text' AND instr(CAST(NEW.media_kind AS BLOB), x'00') = 0 AND length(NEW.media_kind) <= 32 AND length(CAST(NEW.media_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.original_title) = 'text' AND instr(CAST(NEW.original_title AS BLOB), x'00') = 0 AND length(NEW.original_title) <= 500 AND length(CAST(NEW.original_title AS BLOB)) <= 262144)
    AND (typeof(NEW.original_artist) = 'text' AND instr(CAST(NEW.original_artist AS BLOB), x'00') = 0 AND length(NEW.original_artist) <= 500 AND length(CAST(NEW.original_artist AS BLOB)) <= 262144)
    AND (typeof(NEW.original_album) = 'text' AND instr(CAST(NEW.original_album AS BLOB), x'00') = 0 AND length(NEW.original_album) <= 500 AND length(CAST(NEW.original_album AS BLOB)) <= 262144)
    AND (NEW.original_track_number IS NULL OR (typeof(NEW.original_track_number) = 'integer' AND NEW.original_track_number BETWEEN 1 AND 9223372036854775807))
    AND (NEW.duration_ms IS NULL OR (typeof(NEW.duration_ms) = 'integer' AND NEW.duration_ms BETWEEN 0 AND 9223372036854775807))
    AND (typeof(NEW.metadata_resolved) = 'integer' AND NEW.metadata_resolved IN (0, 1))
    AND (NEW.title_override IS NULL OR (typeof(NEW.title_override) = 'text' AND instr(CAST(NEW.title_override AS BLOB), x'00') = 0 AND length(NEW.title_override) <= 500 AND length(CAST(NEW.title_override AS BLOB)) <= 262144))
    AND (NEW.artist_override IS NULL OR (typeof(NEW.artist_override) = 'text' AND instr(CAST(NEW.artist_override AS BLOB), x'00') = 0 AND length(NEW.artist_override) <= 500 AND length(CAST(NEW.artist_override AS BLOB)) <= 262144))
    AND (NEW.album_override IS NULL OR (typeof(NEW.album_override) = 'text' AND instr(CAST(NEW.album_override AS BLOB), x'00') = 0 AND length(NEW.album_override) <= 500 AND length(CAST(NEW.album_override AS BLOB)) <= 262144))
    AND (NEW.artwork_override IS NULL OR (typeof(NEW.artwork_override) = 'text' AND instr(CAST(NEW.artwork_override AS BLOB), x'00') = 0 AND length(NEW.artwork_override) <= 128 AND length(CAST(NEW.artwork_override AS BLOB)) <= 262144))
    AND (NEW.artwork_override_byte_size IS NULL OR (typeof(NEW.artwork_override_byte_size) = 'integer' AND NEW.artwork_override_byte_size BETWEEN 1 AND 10485760))
    AND (typeof(NEW.review_state) = 'text' AND instr(CAST(NEW.review_state AS BLOB), x'00') = 0 AND length(NEW.review_state) <= 32 AND length(CAST(NEW.review_state AS BLOB)) <= 262144)
    AND (NEW.review_changed_at_ms IS NULL OR (typeof(NEW.review_changed_at_ms) = 'integer' AND NEW.review_changed_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (NEW.review_deferred_until_ms IS NULL OR (typeof(NEW.review_deferred_until_ms) = 'integer' AND NEW.review_deferred_until_ms BETWEEN 1 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (NEW.youtube_resolution_state IS NULL OR (typeof(NEW.youtube_resolution_state) = 'text' AND instr(CAST(NEW.youtube_resolution_state AS BLOB), x'00') = 0 AND length(NEW.youtube_resolution_state) <= 32 AND length(CAST(NEW.youtube_resolution_state AS BLOB)) <= 262144))
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))
    AND (NEW.file_sha256 IS NULL OR (typeof(NEW.file_sha256) = 'text' AND instr(CAST(NEW.file_sha256 AS BLOB), x'00') = 0 AND length(NEW.file_sha256) <= 64 AND length(CAST(NEW.file_sha256 AS BLOB)) <= 262144))
    AND (NEW.file_content_type IS NULL OR (typeof(NEW.file_content_type) = 'text' AND instr(CAST(NEW.file_content_type AS BLOB), x'00') = 0 AND length(NEW.file_content_type) <= 64 AND length(CAST(NEW.file_content_type AS BLOB)) <= 262144))
    AND (NEW.file_byte_size IS NULL OR (typeof(NEW.file_byte_size) = 'integer' AND NEW.file_byte_size BETWEEN 1 AND 67108864))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_library_items_insert
AFTER INSERT ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, NEW.id, 4095, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_library_items_update
AFTER UPDATE ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 49, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.discovered_at_ms IS NOT NEW.discovered_at_ms
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.media_kind IS NOT NEW.media_kind COLLATE BINARY OR OLD.original_title IS NOT NEW.original_title COLLATE BINARY OR OLD.original_artist IS NOT NEW.original_artist COLLATE BINARY OR OLD.original_album IS NOT NEW.original_album COLLATE BINARY OR OLD.original_track_number IS NOT NEW.original_track_number OR OLD.duration_ms IS NOT NEW.duration_ms OR OLD.metadata_resolved IS NOT NEW.metadata_resolved
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.title_override IS NOT NEW.title_override COLLATE BINARY
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.artist_override IS NOT NEW.artist_override COLLATE BINARY
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.album_override IS NOT NEW.album_override COLLATE BINARY
                THEN 32 ELSE 0 END)
            | (CASE WHEN OLD.artwork_override IS NOT NEW.artwork_override COLLATE BINARY OR OLD.artwork_override_byte_size IS NOT NEW.artwork_override_byte_size
                THEN 64 ELSE 0 END)
            | (CASE WHEN OLD.review_state IS NOT NEW.review_state COLLATE BINARY OR OLD.review_changed_at_ms IS NOT NEW.review_changed_at_ms OR OLD.review_deferred_until_ms IS NOT NEW.review_deferred_until_ms
                THEN 128 ELSE 0 END)
            | (CASE WHEN OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 256 ELSE 0 END)
            | (CASE WHEN OLD.youtube_resolution_state IS NOT NEW.youtube_resolution_state COLLATE BINARY
                THEN 512 ELSE 0 END)
            | (CASE WHEN OLD.spotify_image_id IS NOT NEW.spotify_image_id COLLATE BINARY
                THEN 1024 ELSE 0 END)
            | (CASE WHEN OLD.file_sha256 IS NOT NEW.file_sha256 COLLATE BINARY OR OLD.file_content_type IS NOT NEW.file_content_type COLLATE BINARY OR OLD.file_byte_size IS NOT NEW.file_byte_size
                THEN 2048 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;
