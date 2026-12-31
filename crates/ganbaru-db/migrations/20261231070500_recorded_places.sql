-- People and paper do not sound real when the app generates them. The five sounds that tried go away,
-- also from the soundscapes that somebody added them to, and Coffee shop and Library play recordings
-- of real places instead. Every device changes the same rows to the same values, so they converge when
-- devices sync.
CREATE TEMP TABLE music_unreal_sounds AS
SELECT 'generated-' || column1 || '-noise' AS id
FROM (VALUES ('voices'), ('cups'), ('espresso'), ('pages'), ('pencil'));

CREATE TEMP TABLE music_unreal_presets AS
SELECT DISTINCT preset_id
FROM main.music_soundscape_preset_sounds
WHERE soundscape_id IN (SELECT id FROM temp.music_unreal_sounds);

DELETE FROM music_soundscape_preset_sounds
WHERE soundscape_id IN (SELECT id FROM temp.music_unreal_sounds);

DELETE FROM music_soundscapes
WHERE id IN (SELECT id FROM temp.music_unreal_sounds);

INSERT INTO music_soundscapes (
  id, source_kind, generated_kind, bundled_identity, name, icon, availability, created_at_ms,
  updated_at_ms, version
) VALUES
  ('bundled-cafe', 'bundled-loop', NULL, 'cafe', 'People in a café', 'lucide:users', 'available', 1798700700000, 1798700700000, 1),
  ('bundled-reading-room', 'bundled-loop', NULL, 'reading-room', 'Reading room', 'lucide:book-open', 'available', 1798700700000, 1798700700000, 1);

-- The recording of the café has its own room, and the one of the reading room needs only a little air.
-- A level that somebody chose stays.
DELETE FROM music_soundscape_preset_sounds
WHERE preset_id = 'preset-generated-coffee-shop'
  AND soundscape_id = 'generated-ventilation-noise'
  AND level_milli = 250
  AND variation_milli = 100
  AND preset_id IN (SELECT preset_id FROM temp.music_unreal_presets);

UPDATE music_soundscape_preset_sounds
SET order_key = 'c001',
    level_milli = CASE WHEN level_milli = 700 THEN 250 ELSE level_milli END
WHERE preset_id = 'preset-generated-library'
  AND soundscape_id = 'generated-ventilation-noise'
  AND order_key = 'c000'
  AND preset_id IN (SELECT preset_id FROM temp.music_unreal_presets);

INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds, sync_key
)
SELECT column1, column2, 'c000', 1000, 250, 30, column3
FROM (VALUES
  ('preset-generated-coffee-shop', 'bundled-cafe', 'music-preset-sound:eb5c7c3f6943bda47044d7922dca4e3d'),
  ('preset-generated-library', 'bundled-reading-room', 'music-preset-sound:d702748de400318d1986fa70ab042ecf')
)
WHERE column1 IN (SELECT preset_id FROM temp.music_unreal_presets);

UPDATE music_soundscape_presets
SET level_milli = CASE id WHEN 'preset-generated-coffee-shop' THEN 1000 ELSE 1200 END
WHERE (id, level_milli) IN (
    VALUES ('preset-generated-coffee-shop', 1200), ('preset-generated-library', 1400)
  )
  AND id IN (SELECT preset_id FROM temp.music_unreal_presets);

UPDATE music_soundscape_state
SET desired_playing = 0,
    updated_at_ms = updated_at_ms + 1,
    version = version + 1
WHERE active_preset_id IN (SELECT preset_id FROM temp.music_unreal_presets)
  AND NOT EXISTS (
    SELECT 1
    FROM music_soundscape_preset_sounds
    WHERE preset_id = music_soundscape_state.active_preset_id
  );

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798700700000)
WHERE id IN (SELECT preset_id FROM temp.music_unreal_presets);

DROP TABLE temp.music_unreal_presets;
DROP TABLE temp.music_unreal_sounds;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
