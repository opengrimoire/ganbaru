-- Each generated layer is one thing the listener can point at, and no layer shares its name with a
-- soundscape. Layers of what rain hits hold only the drops on it, so the seeded mixes need fewer
-- layers to put that surface in front of the rain. Every device changes the same rows to the same
-- values, so they converge when devices sync.
UPDATE music_soundscapes
SET name = renamed.new_name,
    version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798674900000)
FROM (
  SELECT column1 AS kind, column2 AS old_name, column3 AS new_name
  FROM (VALUES
    ('rain-distant', 'Rain (distant)', 'Distant rain'),
    ('rain-steady', 'Rain (steady)', 'Nearby rain'),
    ('rain-heavy', 'Rain (downpour)', 'Downpour'),
    ('rain-leaves', 'Rain (leaves)', 'Drops on leaves'),
    ('rain-window', 'Rain (window)', 'Drops on glass'),
    ('rain-roof', 'Rain (roof)', 'Drops on a tin roof'),
    ('rain-puddles', 'Rain (puddles)', 'Drops in puddles'),
    ('rain-dripping', 'Rain (drips)', 'Drips on pavement'),
    ('stream', 'Stream', 'Running water'),
    ('waves', 'Ocean waves', 'Breaking waves')
  )
) AS renamed
WHERE music_soundscapes.generated_kind = renamed.kind
  AND music_soundscapes.name = renamed.old_name;

-- The seeded mixes. A layer without new values leaves its mix.
CREATE TEMP TABLE music_seeded_layers AS
SELECT
  'preset-generated-' || column1 AS preset_id,
  'generated-' || column2 || '-noise' AS soundscape_id,
  column3 AS old_level, column4 AS old_variation,
  column5 AS new_level, column6 AS new_variation
FROM (VALUES
  ('brown-noise', 'rain-distant', 1000, 250, 700, 250),
  ('brown-noise', 'rain-leaves', 500, 400, NULL, NULL),
  ('brown-noise', 'rain-dripping', 350, 300, 1000, 300),
  ('pink-noise', 'rain-steady', 1000, 300, 1000, 300),
  ('pink-noise', 'rain-distant', 500, 200, 500, 200),
  ('pink-noise', 'rain-puddles', 350, 350, NULL, NULL),
  ('pink-noise', 'rain-dripping', 200, 300, 600, 300),
  ('white-noise', 'rain-heavy', 1000, 350, 1000, 350),
  ('white-noise', 'rain-distant', 700, 250, NULL, NULL),
  ('white-noise', 'rain-puddles', 250, 350, NULL, NULL),
  ('white-noise', 'wind', 300, 500, 350, 500),
  ('rain-window', 'rain-window', 1000, 350, 1000, 350),
  ('rain-window', 'rain-distant', 700, 250, 350, 250),
  ('rain-window', 'rain-dripping', 300, 300, NULL, NULL),
  ('rain-window', 'wind', 250, 500, 200, 500),
  ('rain-roof', 'rain-roof', 1000, 350, 1000, 350),
  ('rain-roof', 'rain-distant', 500, 250, 250, 250),
  ('rain-roof', 'rain-dripping', 250, 300, NULL, NULL),
  ('rain-forest', 'rain-leaves', 1000, 400, 1000, 400),
  ('rain-forest', 'rain-distant', 600, 250, 300, 250),
  ('rain-forest', 'rain-dripping', 450, 400, NULL, NULL),
  ('rain-forest', 'wind', 400, 500, 200, 500),
  ('thunderstorm', 'rain-heavy', 700, 400, 700, 400),
  ('thunderstorm', 'thunder', 1000, 400, 1000, 400),
  ('thunderstorm', 'rain-distant', 450, 250, NULL, NULL),
  ('thunderstorm', 'wind', 350, 500, 350, 500)
);

-- Only a mix that nobody changed moves on. Its level keeps the distance from the seeded one that the
-- person chose.
CREATE TEMP TABLE music_untouched_mixes AS
SELECT 'preset-generated-' || column1 AS preset_id, column2 AS old_level, column3 AS new_level
FROM (VALUES
  ('brown-noise', 650, 1000),
  ('pink-noise', 800, 1000),
  ('white-noise', 1250, 1000),
  ('rain-window', 950, 1250),
  ('rain-roof', 650, 800),
  ('rain-forest', 900, 1250),
  ('thunderstorm', 1200, 1200)
)
WHERE NOT EXISTS (
    SELECT soundscape_id, old_level, old_variation
    FROM temp.music_seeded_layers
    WHERE preset_id = 'preset-generated-' || column1
    EXCEPT
    SELECT soundscape_id, level_milli, variation_milli
    FROM main.music_soundscape_preset_sounds
    WHERE preset_id = 'preset-generated-' || column1
  )
  AND NOT EXISTS (
    SELECT soundscape_id
    FROM main.music_soundscape_preset_sounds
    WHERE preset_id = 'preset-generated-' || column1
    EXCEPT
    SELECT soundscape_id
    FROM temp.music_seeded_layers
    WHERE preset_id = 'preset-generated-' || column1
  );

DELETE FROM music_soundscape_preset_sounds
WHERE preset_id IN (SELECT preset_id FROM temp.music_untouched_mixes)
  AND (preset_id, soundscape_id) IN (
    SELECT preset_id, soundscape_id FROM temp.music_seeded_layers WHERE new_level IS NULL
  );

UPDATE music_soundscape_preset_sounds
SET level_milli = seeded.new_level,
    variation_milli = seeded.new_variation
FROM temp.music_seeded_layers AS seeded
WHERE seeded.preset_id = music_soundscape_preset_sounds.preset_id
  AND seeded.soundscape_id = music_soundscape_preset_sounds.soundscape_id
  AND seeded.preset_id IN (SELECT preset_id FROM temp.music_untouched_mixes);

UPDATE music_soundscape_presets
SET level_milli = min(2000, (level_milli * mix.new_level + mix.old_level / 2) / mix.old_level),
    version = version + 1,
    updated_at_ms = max(updated_at_ms, 1798674900000)
FROM temp.music_untouched_mixes AS mix
WHERE mix.preset_id = music_soundscape_presets.id;

DROP TABLE temp.music_untouched_mixes;
DROP TABLE temp.music_seeded_layers;

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
