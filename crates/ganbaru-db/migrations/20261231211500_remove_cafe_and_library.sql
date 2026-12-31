-- Generated people do not sound real, so quiet talk, cups and plates, footsteps, and turning pages go
-- away, also from the soundscapes that somebody added them to. Café and Library go away with them,
-- unless they hold other sounds. Room ventilation stays as a layer for any mix. Every device changes
-- the same rows to the same values, so they converge when devices sync.
CREATE TEMP TABLE music_people_presets AS
SELECT
  id AS preset_id,
  id IN ('preset-generated-cafe', 'preset-generated-library') AND NOT EXISTS (
    SELECT 1
    FROM main.music_soundscape_preset_sounds AS sound
    WHERE sound.preset_id = preset.id
      AND sound.soundscape_id NOT IN (
        'generated-conversation-noise',
        'generated-tableware-noise',
        'generated-footsteps-noise',
        'generated-page-turns-noise',
        'generated-ventilation-noise'
      )
  ) AS removed,
  EXISTS (
    SELECT 1
    FROM main.music_soundscape_preset_sounds AS sound
    WHERE sound.preset_id = preset.id
      AND sound.soundscape_id IN (
        'generated-conversation-noise',
        'generated-tableware-noise',
        'generated-footsteps-noise',
        'generated-page-turns-noise'
      )
  ) AS had_people
FROM main.music_soundscape_presets AS preset;

DELETE FROM music_soundscape_preset_sounds
WHERE soundscape_id IN (
  'generated-conversation-noise',
  'generated-tableware-noise',
  'generated-footsteps-noise',
  'generated-page-turns-noise'
);

DELETE FROM music_soundscapes
WHERE id IN (
  'generated-conversation-noise',
  'generated-tableware-noise',
  'generated-footsteps-noise',
  'generated-page-turns-noise'
);

UPDATE music_soundscape_state
SET active_preset_id = NULL,
    desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_people_presets WHERE removed);

-- A soundscape that held only people is empty now, so it has nothing to play.
UPDATE music_soundscape_state
SET desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_people_presets WHERE had_people)
  AND NOT EXISTS (
    SELECT 1
    FROM music_soundscape_preset_sounds
    WHERE preset_id = music_soundscape_state.active_preset_id
  );

DELETE FROM music_soundscape_presets
WHERE id IN (SELECT preset_id FROM temp.music_people_presets WHERE removed);

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798751700000)
WHERE id IN (SELECT preset_id FROM temp.music_people_presets WHERE had_people);

DROP TABLE temp.music_people_presets;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
