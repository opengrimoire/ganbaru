-- Skip ranges belong to the track, so every playlist and the library skip the same parts.
CREATE TABLE music_item_skip_ranges (
  item_id TEXT NOT NULL REFERENCES music_library_items(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL CHECK (ordinal BETWEEN 0 AND 63),
  start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
  end_ms INTEGER NOT NULL CHECK (end_ms >= 0),
  PRIMARY KEY (item_id, ordinal)
);

CREATE TRIGGER sync_values_music_item_skip_ranges_insert
BEFORE INSERT ON music_item_skip_ranges
WHEN ((typeof(NEW.start_ms) = 'integer' AND NEW.start_ms BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_ms) = 'integer' AND NEW.end_ms BETWEEN 0 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_item_skip_ranges_update
BEFORE UPDATE OF start_ms, end_ms ON music_item_skip_ranges
WHEN ((typeof(NEW.start_ms) = 'integer' AND NEW.start_ms BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_ms) = 'integer' AND NEW.end_ms BETWEEN 0 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_item_skip_ranges_insert
AFTER INSERT ON music_item_skip_ranges
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, NEW.item_id, 4096, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_item_skip_ranges_update
AFTER UPDATE ON music_item_skip_ranges
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 49, parent.key, 4096, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (SELECT NEW.item_id AS key UNION SELECT OLD.item_id) AS parent
    WHERE true
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_item_skip_ranges_delete
AFTER DELETE ON music_item_skip_ranges
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, OLD.item_id, 4096, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

-- A track with ranges in several playlists keeps those of the lowest membership id, which is
-- derived from the playlist and the track, so every device in sync keeps the same ones. The
-- capture triggers publish the copy.
INSERT INTO music_item_skip_ranges (item_id, ordinal, start_ms, end_ms)
SELECT membership.item_id,
       ROW_NUMBER() OVER (PARTITION BY membership.item_id ORDER BY skip.ordinal) - 1,
       skip.start_ms,
       skip.end_ms
FROM music_membership_skip_ranges AS skip
JOIN music_playlist_memberships AS membership ON membership.id = skip.membership_id
WHERE skip.end_ms > skip.start_ms
  AND membership.id = (
      SELECT MIN(candidate.id)
      FROM music_playlist_memberships AS candidate
      JOIN music_membership_skip_ranges AS kept ON kept.membership_id = candidate.id
      WHERE candidate.item_id = membership.item_id AND kept.end_ms > kept.start_ms
  );

DROP TABLE music_membership_skip_ranges;

-- The sync engine refuses stored versions and pending captures of a group that the manifest does
-- not name, so what it keeps about the membership ranges (table 57, group 8) goes. A late change
-- carries every value it wrote in one sealed blob, so one that names the group goes whole.
DELETE FROM sync_register_versions WHERE table_id = 57 AND group_id = 8;
DELETE FROM sync_displaced_versions WHERE table_id = 57 AND group_id = 8;
DELETE FROM sync_restated_groups WHERE table_id = 57 AND group_id = 8;
DELETE FROM sync_merge_bases WHERE table_id = 57 AND group_id = 8;
DELETE FROM sync_merge_base_frontier WHERE table_id = 57 AND group_id = 8;
DELETE FROM sync_late_changes WHERE table_id = 57 AND mask & 256;
UPDATE sync_rows SET conflict_mask = conflict_mask & ~256
WHERE table_id = 57 AND conflict_mask & 256;
UPDATE sync_capture SET mask = mask & ~256, forced_mask = forced_mask & ~256
WHERE table_id = 57;
DELETE FROM sync_capture
WHERE table_id = 57 AND mask = 0 AND forced_mask = 0 AND created = 0 AND deleted = 0;

DROP TRIGGER sync_capture_music_library_items_insert;
CREATE TRIGGER sync_capture_music_library_items_insert
AFTER INSERT ON music_library_items
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (49, NEW.id, 8191, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

DROP TRIGGER sync_capture_music_playlist_memberships_insert;
CREATE TRIGGER sync_capture_music_playlist_memberships_insert
AFTER INSERT ON music_playlist_memberships
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (57, NEW.id, 1791, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;
