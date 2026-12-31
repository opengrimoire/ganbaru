-- No seeded soundscape uses the drops in puddles, so the sound goes away, also from the soundscapes
-- that somebody added it to. Every device changes the same rows to the same values, so they converge
-- when devices sync.
CREATE TEMP TABLE music_puddle_presets AS
SELECT preset_id
FROM main.music_soundscape_preset_sounds
WHERE soundscape_id = 'generated-rain-puddles-noise';

DELETE FROM music_soundscape_preset_sounds
WHERE soundscape_id = 'generated-rain-puddles-noise';

DELETE FROM music_soundscapes
WHERE id = 'generated-rain-puddles-noise';

UPDATE music_soundscape_state
SET desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_puddle_presets)
  AND NOT EXISTS (
    SELECT 1
    FROM music_soundscape_preset_sounds
    WHERE preset_id = music_soundscape_state.active_preset_id
  );

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798695000000)
WHERE id IN (SELECT preset_id FROM temp.music_puddle_presets);

DROP TABLE temp.music_puddle_presets;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
