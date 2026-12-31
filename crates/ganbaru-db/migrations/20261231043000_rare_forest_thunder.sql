-- A layer that sounds now and then, such as thunder, rests for a chosen time on average. The forest
-- gets thunder that comes about every ten minutes, and the roof tiles go away with their soundscape.
-- Every device changes the same rows to the same values, so they converge when devices sync.
ALTER TABLE music_soundscape_preset_sounds
ADD COLUMN pause_seconds INTEGER NOT NULL DEFAULT 30 CHECK (pause_seconds BETWEEN 15 AND 1800);

DROP TRIGGER sync_values_music_soundscape_preset_sounds_insert;
DROP TRIGGER sync_values_music_soundscape_preset_sounds_update;
DROP TRIGGER sync_capture_music_soundscape_preset_sounds_insert;
DROP TRIGGER sync_capture_music_soundscape_preset_sounds_update;

CREATE TRIGGER sync_values_music_soundscape_preset_sounds_insert
BEFORE INSERT ON music_soundscape_preset_sounds
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.preset_id IS NULL OR (typeof(NEW.preset_id) = 'text' AND instr(CAST(NEW.preset_id AS BLOB), x'00') = 0 AND trim(NEW.preset_id) <> '' AND length(CAST(NEW.preset_id AS BLOB)) <= 128))
    AND (NEW.soundscape_id IS NULL OR (typeof(NEW.soundscape_id) = 'text' AND instr(CAST(NEW.soundscape_id AS BLOB), x'00') = 0 AND trim(NEW.soundscape_id) <> '' AND length(CAST(NEW.soundscape_id AS BLOB)) <= 128))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.level_milli) = 'integer' AND NEW.level_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.variation_milli) = 'integer' AND NEW.variation_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.pause_seconds) = 'integer' AND NEW.pause_seconds BETWEEN 15 AND 1800)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_soundscape_preset_sounds_update
BEFORE UPDATE OF preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds ON music_soundscape_preset_sounds
WHEN ((NEW.preset_id IS NULL OR (typeof(NEW.preset_id) = 'text' AND instr(CAST(NEW.preset_id AS BLOB), x'00') = 0 AND trim(NEW.preset_id) <> '' AND length(CAST(NEW.preset_id AS BLOB)) <= 128))
    AND (NEW.soundscape_id IS NULL OR (typeof(NEW.soundscape_id) = 'text' AND instr(CAST(NEW.soundscape_id AS BLOB), x'00') = 0 AND trim(NEW.soundscape_id) <> '' AND length(CAST(NEW.soundscape_id AS BLOB)) <= 128))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.level_milli) = 'integer' AND NEW.level_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.variation_milli) = 'integer' AND NEW.variation_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.pause_seconds) = 'integer' AND NEW.pause_seconds BETWEEN 15 AND 1800)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_capture_music_soundscape_preset_sounds_insert
AFTER INSERT ON music_soundscape_preset_sounds
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (61, NEW.sync_key, 63, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_soundscape_preset_sounds_update
AFTER UPDATE ON music_soundscape_preset_sounds
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 61, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.order_key IS NOT NEW.order_key COLLATE BINARY
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.level_milli IS NOT NEW.level_milli
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.variation_milli IS NOT NEW.variation_milli
                THEN 16 ELSE 0 END)
            | (CASE WHEN OLD.pause_seconds IS NOT NEW.pause_seconds
                THEN 32 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

-- Every soundscape with the roof tiles loses them. The seeded one goes away with them, unless it
-- was rebuilt around other sounds.
CREATE TEMP TABLE music_tiled_presets AS
SELECT
  preset_id,
  preset_id = 'preset-generated-rain-roof' AND NOT EXISTS (
    SELECT 1
    FROM main.music_soundscape_preset_sounds AS other
    WHERE other.preset_id = tiled.preset_id
      AND other.soundscape_id NOT IN (
        'generated-rain-roof-noise', 'generated-rain-distant-noise'
      )
  ) AS removed
FROM main.music_soundscape_preset_sounds AS tiled
WHERE soundscape_id = 'generated-rain-roof-noise';

DELETE FROM music_soundscape_preset_sounds
WHERE soundscape_id = 'generated-rain-roof-noise'
   OR preset_id IN (SELECT preset_id FROM temp.music_tiled_presets WHERE removed);

DELETE FROM music_soundscapes
WHERE id = 'generated-rain-roof-noise';

UPDATE music_soundscape_state
SET active_preset_id = CASE
      WHEN active_preset_id IN (SELECT preset_id FROM temp.music_tiled_presets WHERE removed)
      THEN NULL ELSE active_preset_id END,
    desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_tiled_presets)
  AND NOT EXISTS (
    SELECT 1
    FROM music_soundscape_preset_sounds
    WHERE preset_id = music_soundscape_state.active_preset_id
  );

DELETE FROM music_soundscape_presets
WHERE id IN (SELECT preset_id FROM temp.music_tiled_presets WHERE removed);

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798691400000)
WHERE id IN (SELECT preset_id FROM temp.music_tiled_presets);

DROP TABLE temp.music_tiled_presets;

-- The seeded forest, only while nobody changed its layers.
CREATE TEMP TABLE music_untouched_forest AS
SELECT id AS preset_id
FROM main.music_soundscape_presets
WHERE id = 'preset-generated-rain-forest'
  AND 4 = (
    SELECT COUNT(*) FROM main.music_soundscape_preset_sounds WHERE preset_id = id
  )
  AND 4 = (
    SELECT COUNT(*)
    FROM main.music_soundscape_preset_sounds
    WHERE preset_id = id
      AND (soundscape_id, order_key, level_milli, variation_milli) IN (VALUES
        ('generated-rain-steady-noise', 'c000', 500, 300),
        ('generated-rain-distant-noise', 'c001', 500, 250),
        ('generated-rain-leaves-noise', 'c002', 1000, 400),
        ('generated-wind-noise', 'c003', 300, 500)
      )
  );

INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds, sync_key
)
SELECT
  preset_id, 'generated-thunder-noise', 'c004', 600, 400, 600,
  'music-preset-sound:6c1a2152d99caff03042ad802cd994f8'
FROM temp.music_untouched_forest;

-- The layers share the level of their soundscape, 2.3 levels before the thunder and 2.9 with it, so
-- the higher level keeps the rain as loud as it was.
UPDATE music_soundscape_presets
SET level_milli = min(2000, level_milli * 29 / 23),
    version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798691400000)
WHERE id IN (SELECT preset_id FROM temp.music_untouched_forest);

DROP TABLE temp.music_untouched_forest;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
