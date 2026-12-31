-- Soundscapes gain generated rain, water, wind, and thunder layers, and each layer of a soundscape
-- can vary its level on its own. SQLite cannot change a CHECK, so allowing the new kinds means
-- building the layer table again. The table that references it is built again with it, so dropping
-- the layers cascades into nothing, and the triggers return only after the rows are back, so
-- copying them is not captured as a change.
CREATE TEMP TABLE music_soundscapes_copy AS SELECT * FROM main.music_soundscapes;
CREATE TEMP TABLE music_soundscape_preset_sounds_copy AS
SELECT * FROM main.music_soundscape_preset_sounds;
DROP TABLE main.music_soundscape_preset_sounds;
DROP TABLE main.music_soundscapes;

CREATE TABLE music_soundscapes (
  id TEXT PRIMARY KEY CHECK (trim(id) <> ''),
  source_kind TEXT NOT NULL CHECK (source_kind IN (
          'generated-noise',
          'local-loop',
          'bundled-loop'
      )),
  generated_kind TEXT CHECK (generated_kind IN (
          'white',
          'pink',
          'brown',
          'rain-distant',
          'rain-steady',
          'rain-heavy',
          'rain-leaves',
          'rain-window',
          'rain-roof',
          'rain-puddles',
          'rain-dripping',
          'thunder',
          'wind',
          'stream',
          'waves'
      )),
  bundled_identity TEXT,
  name TEXT NOT NULL CHECK (trim(name) <> ''),
  icon TEXT NOT NULL DEFAULT 'lucide:audio-lines' CHECK (trim(icon) <> ''),
  availability TEXT NOT NULL CHECK (availability IN ('available', 'missing', 'unsupported')),
  version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms > 0),
  updated_at_ms INTEGER NOT NULL CHECK (updated_at_ms > 0),
  CHECK (
      (source_kind = 'generated-noise' AND generated_kind IS NOT NULL AND bundled_identity IS NULL)
      OR (source_kind = 'local-loop' AND generated_kind IS NULL AND bundled_identity IS NULL)
      OR (source_kind = 'bundled-loop' AND generated_kind IS NULL AND trim(bundled_identity) <> '')
  )
);

CREATE TABLE music_soundscape_preset_sounds (
  preset_id TEXT NOT NULL REFERENCES music_soundscape_presets(id) ON DELETE CASCADE,
  soundscape_id TEXT NOT NULL REFERENCES music_soundscapes(id) ON DELETE CASCADE,
  sync_key TEXT NOT NULL UNIQUE,
  level_milli INTEGER NOT NULL DEFAULT 1000 CHECK (level_milli BETWEEN 0 AND 1000),
  variation_milli INTEGER NOT NULL DEFAULT 0 CHECK (variation_milli BETWEEN 0 AND 1000),
  order_key TEXT NOT NULL CHECK (length(order_key) BETWEEN 1 AND 128),
  PRIMARY KEY (preset_id, soundscape_id)
);
CREATE INDEX idx_music_soundscape_preset_sounds_sound
  ON music_soundscape_preset_sounds(soundscape_id);

INSERT INTO music_soundscapes (
  id, source_kind, generated_kind, bundled_identity, name, icon, availability, version,
  created_at_ms, updated_at_ms
)
SELECT
  id, source_kind, generated_kind, bundled_identity, name, icon, availability, version,
  created_at_ms, updated_at_ms
FROM temp.music_soundscapes_copy;
INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, sync_key, level_milli, order_key
)
SELECT preset_id, soundscape_id, sync_key, level_milli, order_key
FROM temp.music_soundscape_preset_sounds_copy;
DROP TABLE temp.music_soundscape_preset_sounds_copy;
DROP TABLE temp.music_soundscapes_copy;

CREATE TRIGGER music_soundscapes_generated_identity_insert
BEFORE INSERT ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND NEW.generated_kind IS NOT NULL
    AND NEW.id IS NOT 'generated-' || NEW.generated_kind || '-noise'
BEGIN
    SELECT RAISE(ABORT, 'Generated noise soundscapes use their fixed key');
END;

CREATE TRIGGER music_soundscapes_generated_identity_update
BEFORE UPDATE OF id, generated_kind ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND NEW.generated_kind IS NOT NULL
    AND NEW.id IS NOT 'generated-' || NEW.generated_kind || '-noise'
BEGIN
    SELECT RAISE(ABORT, 'Generated noise soundscapes use their fixed key');
END;

CREATE TRIGGER sync_values_music_soundscapes_insert
BEFORE INSERT ON music_soundscapes
WHEN ((typeof(NEW.id) = 'text' AND instr(CAST(NEW.id AS BLOB), x'00') = 0 AND trim(NEW.id) <> '' AND length(CAST(NEW.id AS BLOB)) <= 128)
    AND (typeof(NEW.source_kind) = 'text' AND instr(CAST(NEW.source_kind AS BLOB), x'00') = 0 AND length(NEW.source_kind) <= 32 AND length(CAST(NEW.source_kind AS BLOB)) <= 262144)
    AND (NEW.generated_kind IS NULL OR (typeof(NEW.generated_kind) = 'text' AND instr(CAST(NEW.generated_kind AS BLOB), x'00') = 0 AND length(NEW.generated_kind) <= 32 AND length(CAST(NEW.generated_kind AS BLOB)) <= 262144))
    AND (NEW.bundled_identity IS NULL OR (typeof(NEW.bundled_identity) = 'text' AND instr(CAST(NEW.bundled_identity AS BLOB), x'00') = 0 AND length(NEW.bundled_identity) <= 8192 AND length(CAST(NEW.bundled_identity AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 200 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(trim(NEW.icon)) BETWEEN 1 AND 500 AND length(CAST(NEW.icon AS BLOB)) <= 262144)
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_soundscapes_update
BEFORE UPDATE OF source_kind, generated_kind, bundled_identity, created_at_ms, name, icon, updated_at_ms ON music_soundscapes
WHEN ((typeof(NEW.source_kind) = 'text' AND instr(CAST(NEW.source_kind AS BLOB), x'00') = 0 AND length(NEW.source_kind) <= 32 AND length(CAST(NEW.source_kind AS BLOB)) <= 262144)
    AND (NEW.generated_kind IS NULL OR (typeof(NEW.generated_kind) = 'text' AND instr(CAST(NEW.generated_kind AS BLOB), x'00') = 0 AND length(NEW.generated_kind) <= 32 AND length(CAST(NEW.generated_kind AS BLOB)) <= 262144))
    AND (NEW.bundled_identity IS NULL OR (typeof(NEW.bundled_identity) = 'text' AND instr(CAST(NEW.bundled_identity AS BLOB), x'00') = 0 AND length(NEW.bundled_identity) <= 8192 AND length(CAST(NEW.bundled_identity AS BLOB)) <= 262144))
    AND (typeof(NEW.created_at_ms) = 'integer' AND NEW.created_at_ms BETWEEN 1 AND 9223372036854775807)
    AND (typeof(NEW.name) = 'text' AND instr(CAST(NEW.name AS BLOB), x'00') = 0 AND length(trim(NEW.name)) BETWEEN 1 AND 200 AND length(CAST(NEW.name AS BLOB)) <= 262144)
    AND (typeof(NEW.icon) = 'text' AND instr(CAST(NEW.icon AS BLOB), x'00') = 0 AND length(trim(NEW.icon)) BETWEEN 1 AND 500 AND length(CAST(NEW.icon AS BLOB)) <= 262144)
    AND (typeof(NEW.updated_at_ms) = 'integer' AND NEW.updated_at_ms BETWEEN 1 AND 9223372036854775807)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_music_soundscapes
BEFORE UPDATE OF id, source_kind, generated_kind, bundled_identity ON music_soundscapes
WHEN OLD.id IS NOT NEW.id COLLATE BINARY
    OR ((OLD.source_kind IS NOT NEW.source_kind COLLATE BINARY OR OLD.generated_kind IS NOT NEW.generated_kind COLLATE BINARY OR OLD.bundled_identity IS NOT NEW.bundled_identity COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_recreate_music_soundscapes
BEFORE INSERT ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
    AND EXISTS (SELECT 1 FROM sync_rows WHERE table_id = 59 AND row_key = NEW.id)
    AND NOT EXISTS (SELECT 1 FROM music_soundscapes WHERE id = NEW.id)
BEGIN
    SELECT RAISE(ABORT, 'A published row key cannot be created again');
END;

CREATE TRIGGER sync_capture_music_soundscapes_insert
AFTER INSERT ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (59, NEW.id, 31, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_music_soundscapes_update
AFTER UPDATE ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 59, NEW.id, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.created_at_ms IS NOT NEW.created_at_ms
                THEN 2 ELSE 0 END)
            | (CASE WHEN OLD.name IS NOT NEW.name COLLATE BINARY
                THEN 4 ELSE 0 END)
            | (CASE WHEN OLD.icon IS NOT NEW.icon COLLATE BINARY
                THEN 8 ELSE 0 END)
            | (CASE WHEN OLD.updated_at_ms IS NOT NEW.updated_at_ms
                THEN 16 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_soundscapes_delete
AFTER DELETE ON music_soundscapes
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (59, OLD.id, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

CREATE TRIGGER sync_values_music_soundscape_preset_sounds_insert
BEFORE INSERT ON music_soundscape_preset_sounds
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.preset_id IS NULL OR (typeof(NEW.preset_id) = 'text' AND instr(CAST(NEW.preset_id AS BLOB), x'00') = 0 AND trim(NEW.preset_id) <> '' AND length(CAST(NEW.preset_id AS BLOB)) <= 128))
    AND (NEW.soundscape_id IS NULL OR (typeof(NEW.soundscape_id) = 'text' AND instr(CAST(NEW.soundscape_id AS BLOB), x'00') = 0 AND trim(NEW.soundscape_id) <> '' AND length(CAST(NEW.soundscape_id AS BLOB)) <= 128))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.level_milli) = 'integer' AND NEW.level_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.variation_milli) = 'integer' AND NEW.variation_milli BETWEEN 0 AND 1000)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_music_soundscape_preset_sounds_update
BEFORE UPDATE OF preset_id, soundscape_id, order_key, level_milli, variation_milli ON music_soundscape_preset_sounds
WHEN ((NEW.preset_id IS NULL OR (typeof(NEW.preset_id) = 'text' AND instr(CAST(NEW.preset_id AS BLOB), x'00') = 0 AND trim(NEW.preset_id) <> '' AND length(CAST(NEW.preset_id AS BLOB)) <= 128))
    AND (NEW.soundscape_id IS NULL OR (typeof(NEW.soundscape_id) = 'text' AND instr(CAST(NEW.soundscape_id AS BLOB), x'00') = 0 AND trim(NEW.soundscape_id) <> '' AND length(CAST(NEW.soundscape_id AS BLOB)) <= 128))
    AND (typeof(NEW.order_key) = 'text' AND instr(CAST(NEW.order_key AS BLOB), x'00') = 0 AND NEW.order_key NOT GLOB '*[^0-9A-Za-z]*' AND length(NEW.order_key) <= 128 AND (CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) <= length(NEW.order_key) AND ((CASE WHEN unicode(NEW.order_key) BETWEEN 97 AND 122 THEN unicode(NEW.order_key) - 95 WHEN unicode(NEW.order_key) BETWEEN 65 AND 90 THEN 92 - unicode(NEW.order_key) ELSE 129 END) = length(NEW.order_key) OR substr(NEW.order_key, -1) <> '0') AND NEW.order_key <> 'A00000000000000000000000000')
    AND (typeof(NEW.level_milli) = 'integer' AND NEW.level_milli BETWEEN 0 AND 1000)
    AND (typeof(NEW.variation_milli) = 'integer' AND NEW.variation_milli BETWEEN 0 AND 1000)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_music_soundscape_preset_sounds
BEFORE UPDATE OF sync_key, preset_id, soundscape_id ON music_soundscape_preset_sounds
WHEN OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    OR ((OLD.preset_id IS NOT NEW.preset_id COLLATE BINARY OR OLD.soundscape_id IS NOT NEW.soundscape_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_music_soundscape_preset_sounds_insert
AFTER INSERT ON music_soundscape_preset_sounds
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (61, NEW.sync_key, 31, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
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
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
END;

CREATE TRIGGER sync_capture_music_soundscape_preset_sounds_delete
AFTER DELETE ON music_soundscape_preset_sounds
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (61, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;

-- Every device seeds the same rows at the same time, so they converge when devices sync.
INSERT INTO music_soundscapes (
  id, source_kind, generated_kind, bundled_identity, name, icon, availability, created_at_ms,
  updated_at_ms, version
)
SELECT
  'generated-' || column1 || '-noise', 'generated-noise', column1, NULL, column2, column3,
  'available', 1798660800000, 1798660800000, 1
FROM (VALUES
  ('rain-distant', 'Rain (distant)', 'lucide:cloud-drizzle'),
  ('rain-steady', 'Rain (steady)', 'lucide:cloud-rain'),
  ('rain-heavy', 'Rain (downpour)', 'lucide:cloud-rain-wind'),
  ('rain-leaves', 'Rain (leaves)', 'lucide:leaf'),
  ('rain-window', 'Rain (window)', 'lucide:grid-2x2'),
  ('rain-roof', 'Rain (roof)', 'lucide:house'),
  ('rain-puddles', 'Rain (puddles)', 'lucide:droplets'),
  ('rain-dripping', 'Rain (drips)', 'lucide:droplet'),
  ('thunder', 'Thunder', 'lucide:zap'),
  ('wind', 'Wind', 'lucide:wind'),
  ('stream', 'Stream', 'lucide:fish'),
  ('waves', 'Ocean waves', 'lucide:waves')
);

-- The three rain soundscapes that still play only their noise become rain mixes, about as loud as
-- they were at the level that the person chose. A soundscape with any other layers stays as it is.
CREATE TEMP TABLE music_plain_rains AS
SELECT column1 AS preset_id, column2 AS noise_id, column3 AS noise_level, column4 AS mix_level
FROM (VALUES
  ('preset-generated-brown-noise', 'generated-brown-noise', 1250, 650),
  ('preset-generated-pink-noise', 'generated-pink-noise', 750, 800),
  ('preset-generated-white-noise', 'generated-white-noise', 500, 1250)
)
WHERE (SELECT count(*) FROM main.music_soundscape_preset_sounds WHERE preset_id = column1) = 1
  AND EXISTS (
      SELECT 1 FROM main.music_soundscape_preset_sounds
      WHERE preset_id = column1 AND soundscape_id = column2 AND level_milli = 1000
  );

DELETE FROM music_soundscape_preset_sounds
WHERE preset_id IN (SELECT preset_id FROM temp.music_plain_rains);

UPDATE music_soundscape_presets
SET level_milli = (
      SELECT min(2000, (music_soundscape_presets.level_milli * mix_level + noise_level / 2) / noise_level)
      FROM temp.music_plain_rains
      WHERE preset_id = music_soundscape_presets.id
    ),
    version = version + 1,
    updated_at_ms = max(updated_at_ms, CAST(unixepoch('subsec') * 1000 AS INTEGER))
WHERE id IN (SELECT preset_id FROM temp.music_plain_rains);

INSERT INTO music_soundscape_presets (
  id, name, icon, created_at_ms, updated_at_ms, version, level_milli
) VALUES
  ('preset-generated-rain-window', 'Rain (window)', 'lucide:grid-2x2', 1798660800000, 1798660800000, 1, 950),
  ('preset-generated-rain-roof', 'Rain (roof)', 'lucide:house', 1798660800000, 1798660800000, 1, 650),
  ('preset-generated-rain-forest', 'Rain (forest)', 'lucide:trees', 1798660800000, 1798660800000, 1, 900),
  ('preset-generated-thunderstorm', 'Thunderstorm', 'lucide:cloud-lightning', 1798660800000, 1798660800000, 1, 1200),
  ('preset-generated-stream', 'Stream', 'lucide:fish', 1798660800000, 1798660800000, 1, 650),
  ('preset-generated-waves', 'Ocean waves', 'lucide:waves', 1798660800000, 1798660800000, 1, 700);

INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, order_key, level_milli, variation_milli, sync_key
)
SELECT column1, column2, column3, column4, column5, column6
FROM (VALUES
  ('preset-generated-brown-noise', 'generated-rain-distant-noise', 'c000', 1000, 250, 'music-preset-sound:c60b85ea2dd2b07ec7a77187e2c4e2ff'),
  ('preset-generated-brown-noise', 'generated-rain-leaves-noise', 'c001', 500, 400, 'music-preset-sound:5f88a65095d9d1617933e82d9eaa71b8'),
  ('preset-generated-brown-noise', 'generated-rain-dripping-noise', 'c002', 350, 300, 'music-preset-sound:2e795cd9883bb4a55c0d5b862ec05782'),
  ('preset-generated-pink-noise', 'generated-rain-steady-noise', 'c000', 1000, 300, 'music-preset-sound:df375137f4f6958c2a361c89afb9a015'),
  ('preset-generated-pink-noise', 'generated-rain-distant-noise', 'c001', 500, 200, 'music-preset-sound:89df53f4db477068554cd8a388886245'),
  ('preset-generated-pink-noise', 'generated-rain-puddles-noise', 'c002', 350, 350, 'music-preset-sound:85cd29de061929af7c44b73a6605f47e'),
  ('preset-generated-pink-noise', 'generated-rain-dripping-noise', 'c003', 200, 300, 'music-preset-sound:007e0472f08a16f02cafa06444ba2026'),
  ('preset-generated-white-noise', 'generated-rain-heavy-noise', 'c000', 1000, 350, 'music-preset-sound:5473a9eca1e75f1009750836c5a94109'),
  ('preset-generated-white-noise', 'generated-rain-distant-noise', 'c001', 700, 250, 'music-preset-sound:93bf76a9cd9f8ba5c674c62a3e439574'),
  ('preset-generated-white-noise', 'generated-rain-puddles-noise', 'c002', 250, 350, 'music-preset-sound:6fa9ebb1d44a4442f70de6ff6b18997d'),
  ('preset-generated-white-noise', 'generated-wind-noise', 'c003', 300, 500, 'music-preset-sound:45a9ee9c07d94753548d36014b889308'),
  ('preset-generated-rain-window', 'generated-rain-window-noise', 'c000', 1000, 350, 'music-preset-sound:56cf93636c5f590ab32073e23218d0f4'),
  ('preset-generated-rain-window', 'generated-rain-distant-noise', 'c001', 700, 250, 'music-preset-sound:36a2435a38150d62b6c324a0d2575f54'),
  ('preset-generated-rain-window', 'generated-rain-dripping-noise', 'c002', 300, 300, 'music-preset-sound:a811c4e141bff42d06c3ba99bc5365b2'),
  ('preset-generated-rain-window', 'generated-wind-noise', 'c003', 250, 500, 'music-preset-sound:500f6829a4c00df2d305f51908acfdb7'),
  ('preset-generated-rain-roof', 'generated-rain-roof-noise', 'c000', 1000, 350, 'music-preset-sound:b152ce3961a444f85522b5060958e145'),
  ('preset-generated-rain-roof', 'generated-rain-distant-noise', 'c001', 500, 250, 'music-preset-sound:6569f26ce3ac52fe689ce6b6577f7acf'),
  ('preset-generated-rain-roof', 'generated-rain-dripping-noise', 'c002', 250, 300, 'music-preset-sound:8e0b8688877becb7798c555b54e45f17'),
  ('preset-generated-rain-forest', 'generated-rain-leaves-noise', 'c000', 1000, 400, 'music-preset-sound:05e3768f3f394bd9daeba462c20f4e34'),
  ('preset-generated-rain-forest', 'generated-rain-distant-noise', 'c001', 600, 250, 'music-preset-sound:0c7f338e5748b6e2a1ac97470acc2099'),
  ('preset-generated-rain-forest', 'generated-rain-dripping-noise', 'c002', 450, 400, 'music-preset-sound:69329c78c7dcb7f6b75a437af72bd4e7'),
  ('preset-generated-rain-forest', 'generated-wind-noise', 'c003', 400, 500, 'music-preset-sound:8fe928230d2f426bb69518d5e59670ee'),
  ('preset-generated-thunderstorm', 'generated-rain-heavy-noise', 'c000', 700, 400, 'music-preset-sound:7f269965db82d630f6f5d735f3b46cc5'),
  ('preset-generated-thunderstorm', 'generated-thunder-noise', 'c001', 1000, 400, 'music-preset-sound:9050e11301cbfc4d59b3fce495fa3682'),
  ('preset-generated-thunderstorm', 'generated-rain-distant-noise', 'c002', 450, 250, 'music-preset-sound:f6a0a3fbead38ae9fef7fadbd017dada'),
  ('preset-generated-thunderstorm', 'generated-wind-noise', 'c003', 350, 500, 'music-preset-sound:fd28d701bd9edd10f7ccf3ca12801bf7'),
  ('preset-generated-stream', 'generated-stream-noise', 'c000', 1000, 200, 'music-preset-sound:b7942c7c24f81602f6278fe1d53a6281'),
  ('preset-generated-stream', 'generated-wind-noise', 'c001', 250, 500, 'music-preset-sound:3ce98e2353c70f33e2595ceb20748c6e'),
  ('preset-generated-waves', 'generated-waves-noise', 'c000', 1000, 300, 'music-preset-sound:24cc26c61a9be6f50b77e7e163c5bc7f'),
  ('preset-generated-waves', 'generated-wind-noise', 'c001', 350, 500, 'music-preset-sound:3fa6086f4a8a57da906cded87eef2758')
)
WHERE column1 IN (SELECT preset_id FROM temp.music_plain_rains)
   OR column1 NOT IN (
       'preset-generated-brown-noise',
       'preset-generated-pink-noise',
       'preset-generated-white-noise'
   );
DROP TABLE temp.music_plain_rains;

-- Devices refuse an edit of a row whose creation they never received, so a vault that already
-- publishes these tables publishes the new rows as changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
