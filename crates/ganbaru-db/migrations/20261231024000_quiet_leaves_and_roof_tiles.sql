-- The roof sounds like fired clay, so its layer is named for roof tiles. In the seeded forest the
-- rain leads, because leaves are hardly heard under it. Every device changes the same rows to the
-- same values, so they converge when devices sync.
UPDATE music_soundscapes
SET name = 'Drops on roof tiles',
    version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798684800000)
WHERE generated_kind = 'rain-roof'
  AND name = 'Drops on a tin roof';

-- The seeded forest, only while nobody changed its layers.
CREATE TEMP TABLE music_untouched_forest AS
SELECT id AS preset_id
FROM main.music_soundscape_presets
WHERE id = 'preset-generated-rain-forest'
  AND 3 = (
    SELECT COUNT(*) FROM main.music_soundscape_preset_sounds WHERE preset_id = id
  )
  AND 3 = (
    SELECT COUNT(*)
    FROM main.music_soundscape_preset_sounds
    WHERE preset_id = id
      AND (soundscape_id, order_key, level_milli, variation_milli) IN (VALUES
        ('generated-rain-leaves-noise', 'c000', 1000, 400),
        ('generated-rain-distant-noise', 'c001', 300, 250),
        ('generated-wind-noise', 'c003', 200, 500)
      )
  );

UPDATE music_soundscape_preset_sounds
SET order_key = seeded.order_key,
    level_milli = seeded.level_milli
FROM (
  SELECT column1 AS soundscape_id, column2 AS order_key, column3 AS level_milli
  FROM (VALUES
    ('generated-rain-leaves-noise', 'c002', 1000),
    ('generated-rain-distant-noise', 'c001', 500),
    ('generated-wind-noise', 'c003', 300)
  )
) AS seeded
WHERE seeded.soundscape_id = music_soundscape_preset_sounds.soundscape_id
  AND music_soundscape_preset_sounds.preset_id IN (
    SELECT preset_id FROM temp.music_untouched_forest
  );

INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key
)
SELECT
  preset_id, 'generated-rain-steady-noise', 'c000', 500, 300,
  'music-preset-sound:258a06120ffebee674a71b3d1a9da12a'
FROM temp.music_untouched_forest;

UPDATE music_soundscape_presets
SET version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798684800000)
WHERE id IN (SELECT preset_id FROM temp.music_untouched_forest);

DROP TABLE temp.music_untouched_forest;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
