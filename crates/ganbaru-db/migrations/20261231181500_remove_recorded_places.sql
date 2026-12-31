-- The recordings of a café and of a reading room are too busy to work next to, and the app cannot
-- generate people that sound real. Both go away, also from the soundscapes that somebody added them
-- to. Coffee shop goes away with its recording, unless it holds other sounds, and Library keeps the
-- air of the room. Every device changes the same rows to the same values, so they converge when
-- devices sync.
CREATE TEMP TABLE music_recorded_presets AS
SELECT
  preset_id,
  preset_id = 'preset-generated-coffee-shop' AND NOT EXISTS (
    SELECT 1
    FROM main.music_soundscape_preset_sounds AS other
    WHERE other.preset_id = recorded.preset_id
      AND other.soundscape_id NOT IN ('bundled-cafe', 'bundled-reading-room')
  ) AS removed
FROM main.music_soundscape_preset_sounds AS recorded
WHERE soundscape_id IN ('bundled-cafe', 'bundled-reading-room')
GROUP BY preset_id;

DELETE FROM music_soundscape_preset_sounds
WHERE soundscape_id IN ('bundled-cafe', 'bundled-reading-room');

DELETE FROM music_soundscapes
WHERE id IN ('bundled-cafe', 'bundled-reading-room');

UPDATE music_soundscape_state
SET active_preset_id = CASE
      WHEN active_preset_id IN (SELECT preset_id FROM temp.music_recorded_presets WHERE removed)
      THEN NULL ELSE active_preset_id END,
    desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_recorded_presets)
  AND NOT EXISTS (
    SELECT 1
    FROM music_soundscape_preset_sounds
    WHERE preset_id = music_soundscape_state.active_preset_id
  );

DELETE FROM music_soundscape_presets
WHERE id IN (SELECT preset_id FROM temp.music_recorded_presets WHERE removed);

-- The air of the room was quiet under the recording. Alone, it plays about as loud as the other
-- soundscapes. A level that somebody chose stays.
CREATE TEMP TABLE music_quiet_library AS
SELECT preset_id
FROM temp.music_recorded_presets
WHERE preset_id = 'preset-generated-library'
  AND 1 = (
    SELECT COUNT(*)
    FROM main.music_soundscape_preset_sounds AS sound
    WHERE sound.preset_id = music_recorded_presets.preset_id
  )
  AND EXISTS (
    SELECT 1
    FROM main.music_soundscape_preset_sounds AS sound
    WHERE sound.preset_id = music_recorded_presets.preset_id
      AND sound.soundscape_id = 'generated-ventilation-noise'
      AND sound.level_milli = 250
  );

UPDATE music_soundscape_preset_sounds
SET level_milli = 1000
WHERE preset_id IN (SELECT preset_id FROM temp.music_quiet_library);

UPDATE music_soundscape_presets
SET level_milli = 800
WHERE level_milli = 1200
  AND id IN (SELECT preset_id FROM temp.music_quiet_library);

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798740900000)
WHERE id IN (SELECT preset_id FROM temp.music_recorded_presets);

DROP TABLE temp.music_quiet_library;
DROP TABLE temp.music_recorded_presets;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
