-- no-transaction
-- Spotify songs and playlists join the Music library. Allowing a new source kind means building the
-- item, source collection, and refresh job tables again, because SQLite cannot change a CHECK.
-- Foreign keys are off meanwhile, so dropping a table does not cascade into the rows that reference
-- it, and the legacy rename leaves those references and the triggers of other tables as written.
PRAGMA foreign_keys = OFF;
PRAGMA legacy_alter_table = ON;
BEGIN IMMEDIATE;

CREATE TABLE music_library_items_with_spotify (
  id TEXT PRIMARY KEY,
  identity_key TEXT NOT NULL UNIQUE CHECK (trim(identity_key) <> ''),
  source_kind TEXT NOT NULL CHECK (source_kind IN ('local-file', 'youtube-video', 'spotify-track')),
  media_kind TEXT NOT NULL DEFAULT 'unknown' CHECK (media_kind IN ('audio', 'video', 'unknown')),
  youtube_video_id TEXT UNIQUE,
  original_title TEXT NOT NULL DEFAULT '',
  original_artist TEXT NOT NULL DEFAULT '',
  original_album TEXT NOT NULL DEFAULT '',
  title_override TEXT,
  artist_override TEXT,
  album_override TEXT,
  artwork_override TEXT,
  duration_ms INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
  availability TEXT NOT NULL DEFAULT 'unknown'
      CHECK (availability IN ('available', 'missing', 'unavailable', 'ambiguous', 'unknown')),
  review_state TEXT NOT NULL DEFAULT 'unreviewed'
      CHECK (review_state IN ('unreviewed', 'reviewed', 'deferred', 'ignored')),
  review_changed_at_ms INTEGER,
  discovered_at_ms INTEGER NOT NULL CHECK (discovered_at_ms > 0),
  version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
  original_track_number INTEGER
      CHECK (original_track_number IS NULL OR original_track_number > 0),
  original_artwork_identity TEXT,
  youtube_resolution_state TEXT
      CHECK (
      youtube_resolution_state IS NULL
      OR youtube_resolution_state IN (
          'resolving', 'ready', 'unavailable', 'embedding-blocked', 'timed-out'
      )
  ),
  review_deferred_until_ms INTEGER
      CHECK (review_deferred_until_ms IS NULL OR review_deferred_until_ms > 0),
  artwork_override_byte_size INTEGER
    CHECK (
        (artwork_override IS NULL AND artwork_override_byte_size IS NULL)
        OR (
            artwork_override IS NOT NULL
            AND substr(artwork_override, 1, 14) = 'music/artwork/'
            AND artwork_override_byte_size IS NOT NULL
            AND artwork_override_byte_size BETWEEN 1 AND 10485760
        )
    ),
  metadata_resolved INTEGER NOT NULL DEFAULT 1 CHECK (metadata_resolved IN (0, 1)),
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0),
  spotify_image_id TEXT
      CHECK (
      spotify_image_id IS NULL
      OR (length(spotify_image_id) = 40 AND spotify_image_id NOT GLOB '*[^0-9a-f]*')
  ),
  CHECK (
      (source_kind = 'local-file' AND youtube_video_id IS NULL)
      OR (source_kind = 'youtube-video' AND youtube_video_id IS NOT NULL AND trim(youtube_video_id) <> '')
      OR (
          source_kind = 'spotify-track'
          AND youtube_video_id IS NULL
          AND length(identity_key) = 36
          AND substr(identity_key, 1, 14) = 'spotify-track:'
          AND substr(identity_key, 15) NOT GLOB '*[^0-9A-Za-z]*'
      )
  )
);

CREATE TABLE music_source_collections_with_spotify (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('local-root', 'youtube-playlist', 'spotify-playlist')),
  identity_key TEXT NOT NULL UNIQUE CHECK (trim(identity_key) <> ''),
  name TEXT NOT NULL CHECK (trim(name) <> ''),
  local_root_id TEXT REFERENCES music_local_roots(id) ON DELETE CASCADE,
  youtube_playlist_id TEXT UNIQUE,
  refresh_state TEXT NOT NULL DEFAULT 'idle'
      CHECK (refresh_state IN ('idle', 'queued', 'running', 'partial', 'failed')),
  last_successful_refresh_at_ms INTEGER,
  last_refresh_error_code TEXT,
  snapshot_generation INTEGER NOT NULL DEFAULT 0 CHECK (snapshot_generation >= 0),
  version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
  discovery_enabled INTEGER NOT NULL DEFAULT 1
      CHECK (discovery_enabled IN (0, 1)),
  removed_at_ms INTEGER,
  previous_successful_refresh_at_ms INTEGER,
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms > 0),
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0),
  CHECK (
      (
          kind = 'local-root'
          AND local_root_id IS NOT NULL
          AND youtube_playlist_id IS NULL
          AND identity_key = 'local-root:' || local_root_id
      )
      OR (
          kind = 'youtube-playlist'
          AND local_root_id IS NULL
          AND youtube_playlist_id IS NOT NULL
          AND trim(youtube_playlist_id) <> ''
          AND identity_key = 'youtube-playlist:' || youtube_playlist_id
      )
      OR (
          kind = 'spotify-playlist'
          AND local_root_id IS NULL
          AND youtube_playlist_id IS NULL
          AND length(identity_key) = 39
          AND substr(identity_key, 1, 17) = 'spotify-playlist:'
          AND substr(identity_key, 18) NOT GLOB '*[^0-9A-Za-z]*'
      )
  )
);

CREATE TABLE music_refresh_jobs_with_spotify (
  id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
  source_collection_id TEXT NOT NULL REFERENCES music_source_collections(id) ON DELETE CASCADE,
  local_root_id TEXT REFERENCES music_local_roots(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('local-root', 'youtube-playlist', 'spotify-playlist')),
  state TEXT NOT NULL CHECK (
      state IN ('queued', 'running', 'completed', 'partial', 'failed', 'cancelled')
  ),
  generation INTEGER NOT NULL CHECK (generation > 0),
  discovered_count INTEGER NOT NULL DEFAULT 0 CHECK (discovered_count >= 0),
  processed_count INTEGER NOT NULL DEFAULT 0 CHECK (processed_count >= 0),
  skipped_count INTEGER NOT NULL DEFAULT 0 CHECK (skipped_count >= 0),
  issue_count INTEGER NOT NULL DEFAULT 0 CHECK (issue_count >= 0),
  truncated_count INTEGER NOT NULL DEFAULT 0 CHECK (truncated_count >= 0),
  absence_determined INTEGER NOT NULL DEFAULT 0 CHECK (absence_determined IN (0, 1)),
  status_message TEXT NOT NULL DEFAULT '',
  requested_at_ms INTEGER NOT NULL CHECK (requested_at_ms > 0),
  started_at_ms INTEGER,
  finished_at_ms INTEGER,
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0),
  CHECK (
      (kind = 'local-root' AND local_root_id IS NOT NULL)
      OR (kind IN ('youtube-playlist', 'spotify-playlist') AND local_root_id IS NULL)
  )
);

INSERT INTO music_library_items_with_spotify (
  id, identity_key, source_kind, media_kind, youtube_video_id, original_title,
  original_artist, original_album, title_override, artist_override, album_override,
  artwork_override, duration_ms, availability, review_state, review_changed_at_ms,
  discovered_at_ms, version, original_track_number, original_artwork_identity,
  youtube_resolution_state, review_deferred_until_ms, artwork_override_byte_size,
  metadata_resolved, updated_at_ms
)
SELECT
  id, identity_key, source_kind, media_kind, youtube_video_id, original_title,
  original_artist, original_album, title_override, artist_override, album_override,
  artwork_override, duration_ms, availability, review_state, review_changed_at_ms,
  discovered_at_ms, version, original_track_number, original_artwork_identity,
  youtube_resolution_state, review_deferred_until_ms, artwork_override_byte_size,
  metadata_resolved, updated_at_ms
FROM music_library_items;

INSERT INTO music_source_collections_with_spotify (
  id, kind, identity_key, name, local_root_id, youtube_playlist_id, refresh_state,
  last_successful_refresh_at_ms, last_refresh_error_code, snapshot_generation, version,
  discovery_enabled, removed_at_ms, previous_successful_refresh_at_ms, created_at_ms,
  updated_at_ms
)
SELECT
  id, kind, identity_key, name, local_root_id, youtube_playlist_id, refresh_state,
  last_successful_refresh_at_ms, last_refresh_error_code, snapshot_generation, version,
  discovery_enabled, removed_at_ms, previous_successful_refresh_at_ms, created_at_ms,
  updated_at_ms
FROM music_source_collections;

INSERT INTO music_refresh_jobs_with_spotify (
  id, source_collection_id, local_root_id, kind, state, generation, discovered_count,
  processed_count, skipped_count, issue_count, truncated_count, absence_determined,
  status_message, requested_at_ms, started_at_ms, finished_at_ms, updated_at_ms
)
SELECT
  id, source_collection_id, local_root_id, kind, state, generation, discovered_count,
  processed_count, skipped_count, issue_count, truncated_count, absence_determined,
  status_message, requested_at_ms, started_at_ms, finished_at_ms, updated_at_ms
FROM music_refresh_jobs;

DROP TABLE music_refresh_jobs;
DROP TABLE music_source_collections;
DROP TABLE music_library_items;
ALTER TABLE music_library_items_with_spotify RENAME TO music_library_items;
ALTER TABLE music_source_collections_with_spotify RENAME TO music_source_collections;
ALTER TABLE music_refresh_jobs_with_spotify RENAME TO music_refresh_jobs;

CREATE INDEX idx_music_library_items_availability
  ON music_library_items(availability, source_kind, id);
CREATE INDEX idx_music_library_items_review
  ON music_library_items(review_state, discovered_at_ms, id);
CREATE INDEX idx_music_library_items_review_deferred_until
  ON music_library_items(review_state, review_deferred_until_ms, discovered_at_ms, id);

CREATE INDEX idx_music_source_collections_kind_state
  ON music_source_collections(kind, refresh_state, updated_at_ms);

CREATE INDEX idx_music_refresh_jobs_source_state
  ON music_refresh_jobs(source_collection_id, state, generation DESC);

CREATE TRIGGER music_library_items_description_limits_insert
BEFORE INSERT ON music_library_items
WHEN length(NEW.original_title) > 500
    OR length(NEW.original_artist) > 500
    OR length(NEW.original_album) > 500
BEGIN
    SELECT RAISE(ABORT, 'Music item description exceeds 500 characters');
END;

CREATE TRIGGER music_library_items_description_limits_update
BEFORE UPDATE OF original_title, original_artist, original_album ON music_library_items
WHEN length(NEW.original_title) > 500
    OR length(NEW.original_artist) > 500
    OR length(NEW.original_album) > 500
BEGIN
    SELECT RAISE(ABORT, 'Music item description exceeds 500 characters');
END;

CREATE TRIGGER sync_immutable_music_library_items
BEFORE UPDATE OF id, source_kind, identity_key, youtube_video_id ON music_library_items
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.source_kind IS NOT NEW.source_kind COLLATE BINARY OR OLD.identity_key IS NOT NEW.identity_key COLLATE BINARY OR OLD.youtube_video_id IS NOT NEW.youtube_video_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_music_library_items
BEFORE INSERT ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 49 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM music_library_items WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_music_library_items_delete
AFTER DELETE ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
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
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_library_items_update
BEFORE UPDATE OF source_kind, identity_key, youtube_video_id, discovered_at_ms, media_kind, original_title, original_artist, original_album, original_track_number, duration_ms, metadata_resolved, title_override, artist_override, album_override, artwork_override, artwork_override_byte_size, review_state, review_changed_at_ms, review_deferred_until_ms, updated_at_ms, youtube_resolution_state, spotify_image_id ON music_library_items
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
    AND (NEW.spotify_image_id IS NULL OR (typeof(NEW.spotify_image_id) = 'text' AND instr(CAST(NEW.spotify_image_id AS BLOB), x'00') = 0 AND length(NEW.spotify_image_id) <= 128 AND length(CAST(NEW.spotify_image_id AS BLOB)) <= 262144))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_library_items_insert
AFTER INSERT ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, NEW.id, 2047, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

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
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_source_collections_update
BEFORE UPDATE OF kind, identity_key, local_root_id, youtube_playlist_id, created_at_ms, name, discovery_enabled, removed_at_ms, updated_at_ms ON music_source_collections
WHEN ((typeof(NEW.kind) = 'text' AND instr(CAST(NEW.kind AS BLOB), x'00') = 0 AND length(NEW.kind) <= 32 AND length(CAST(NEW.kind AS BLOB)) <= 262144)
    AND (typeof(NEW.identity_key) = 'text' AND instr(CAST(NEW.identity_key AS BLOB), x'00') = 0 AND length(trim(NEW.identity_key)) BETWEEN 1 AND 8192 AND length(CAST(NEW.identity_key AS BLOB)) <= 262144)
    AND (NEW.local_root_id IS NULL OR (typeof(NEW.local_root_id) = 'text' AND instr(CAST(NEW.local_root_id AS BLOB), x'00') = 0 AND trim(NEW.local_root_id) <> '' AND length(CAST(NEW.local_root_id AS BLOB)) <= 128))
    AND (NEW.youtube_playlist_id IS NULL OR (typeof(NEW.youtube_playlist_id) = 'text' AND instr(CAST(NEW.youtube_playlist_id AS BLOB), x'00') = 0 AND length(NEW.youtube_playlist_id) <= 128 AND length(CAST(NEW.youtube_playlist_id AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 500 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.discovery_enabled) = 'integer' AND NEW.discovery_enabled IN (0, 1))
    AND (NEW.removed_at_ms IS NULL OR (typeof(NEW.removed_at_ms) = 'integer' AND NEW.removed_at_ms BETWEEN -9223372036854775808 AND 9223372036854775807))
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_music_source_collections
BEFORE UPDATE OF id, kind, identity_key, local_root_id, youtube_playlist_id ON music_source_collections
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.kind IS NOT NEW.kind COLLATE BINARY OR OLD.identity_key IS NOT NEW.identity_key COLLATE BINARY OR OLD.local_root_id IS NOT NEW.local_root_id COLLATE BINARY OR OLD.youtube_playlist_id IS NOT NEW.youtube_playlist_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_music_source_collections
BEFORE INSERT ON music_source_collections
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 53 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM music_source_collections WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_music_source_collections_insert
AFTER INSERT ON music_source_collections
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (53, NEW.id, 63, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_source_collections_delete
AFTER DELETE ON music_source_collections
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (53, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

-- A queued Music refresh has neither started nor finished, a running one has started but not
-- finished, a completed, partial, or failed one has both times, and a cancelled one has
-- finished, whether or not it had started. Refresh jobs are device-local and never replicate,
-- so the rule applies to every write.
CREATE TRIGGER music_refresh_jobs_times_agree_insert
BEFORE INSERT ON music_refresh_jobs
WHEN NOT (
    (NEW.state = 'queued' AND NEW.started_at_ms IS NULL AND NEW.finished_at_ms IS NULL)
    OR (NEW.state = 'running' AND NEW.started_at_ms IS NOT NULL AND NEW.finished_at_ms IS NULL)
    OR (NEW.state IN ('completed', 'partial', 'failed')
        AND NEW.started_at_ms IS NOT NULL AND NEW.finished_at_ms IS NOT NULL)
    OR (NEW.state = 'cancelled' AND NEW.finished_at_ms IS NOT NULL)
)
BEGIN
    SELECT RAISE(ABORT, 'A Music refresh job start and finish times must agree with its state');
END;

CREATE TRIGGER music_refresh_jobs_times_agree_update
BEFORE UPDATE OF state, started_at_ms, finished_at_ms ON music_refresh_jobs
WHEN NOT (
    (NEW.state = 'queued' AND NEW.started_at_ms IS NULL AND NEW.finished_at_ms IS NULL)
    OR (NEW.state = 'running' AND NEW.started_at_ms IS NOT NULL AND NEW.finished_at_ms IS NULL)
    OR (NEW.state IN ('completed', 'partial', 'failed')
        AND NEW.started_at_ms IS NOT NULL AND NEW.finished_at_ms IS NOT NULL)
    OR (NEW.state = 'cancelled' AND NEW.finished_at_ms IS NOT NULL)
)
BEGIN
    SELECT RAISE(ABORT, 'A Music refresh job start and finish times must agree with its state');
END;

COMMIT;
PRAGMA legacy_alter_table = OFF;
PRAGMA foreign_keys = ON;
