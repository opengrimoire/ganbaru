-- Soundscapes gain generated sounds beyond rain and water: a fire, animals, a coffee shop, a library,
-- and a train. SQLite cannot change a CHECK, so allowing the new kinds means building the layer table
-- again, together with the table that references it. The triggers return only after the rows are back,
-- so copying them is not captured as a change.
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
          'waves',
          'fire',
          'crickets',
          'birds',
          'owl',
          'voices',
          'cups',
          'espresso',
          'pages',
          'pencil',
          'ventilation',
          'train'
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
  pause_seconds INTEGER NOT NULL DEFAULT 30 CHECK (pause_seconds BETWEEN 15 AND 1800),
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
  preset_id, soundscape_id, sync_key, level_milli, variation_milli, order_key, pause_seconds
)
SELECT
  preset_id, soundscape_id, sync_key, level_milli, variation_milli, order_key, pause_seconds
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
  'available', 1798697700000, 1798697700000, 1
FROM (VALUES
  ('fire', 'Burning wood', 'lucide:flame-kindling'),
  ('crickets', 'Crickets', 'lucide:bug'),
  ('birds', 'Birdsong', 'lucide:bird'),
  ('owl', 'Owl', 'lucide:feather'),
  ('voices', 'Murmuring voices', 'lucide:users'),
  ('cups', 'Cups and saucers', 'lucide:hand-platter'),
  ('espresso', 'Espresso machine', 'lucide:bean'),
  ('pages', 'Turning pages', 'lucide:book-open'),
  ('pencil', 'Pencil on paper', 'lucide:pencil'),
  ('ventilation', 'Room ventilation', 'lucide:fan'),
  ('train', 'Train wheels', 'lucide:train-track')
);

INSERT INTO music_soundscape_presets (
  id, name, icon, created_at_ms, updated_at_ms, version, level_milli
) VALUES
  ('preset-generated-forest-morning', 'Forest morning', 'lucide:sunrise', 1798697700000, 1798697700000, 1, 1000),
  ('preset-generated-summer-night', 'Summer night', 'lucide:moon-star', 1798697700000, 1798697700000, 1, 1000),
  ('preset-generated-fireplace', 'Fireplace', 'lucide:flame', 1798697700000, 1798697700000, 1, 1000),
  ('preset-generated-campfire', 'Campfire', 'lucide:tent', 1798697700000, 1798697700000, 1, 1000),
  ('preset-generated-coffee-shop', 'Coffee shop', 'lucide:coffee', 1798697700000, 1798697700000, 1, 1200),
  ('preset-generated-library', 'Library', 'lucide:library', 1798697700000, 1798697700000, 1, 1400),
  ('preset-generated-night-train', 'Night train', 'lucide:train-front', 1798697700000, 1798697700000, 1, 1000);

INSERT INTO music_soundscape_preset_sounds (
  preset_id, soundscape_id, order_key, level_milli, variation_milli, pause_seconds, sync_key
) VALUES
  ('preset-generated-forest-morning', 'generated-birds-noise', 'c000', 800, 350, 30, 'music-preset-sound:da701a170b2b1e7658409eb4ad65ccf4'),
  ('preset-generated-forest-morning', 'generated-wind-noise', 'c001', 350, 500, 30, 'music-preset-sound:4925406bc429978bd08d7258fb1b8809'),
  ('preset-generated-forest-morning', 'generated-stream-noise', 'c002', 250, 250, 30, 'music-preset-sound:ea3679a8df2b8bc3ad01256ccf7e2019'),
  ('preset-generated-summer-night', 'generated-crickets-noise', 'c000', 900, 350, 30, 'music-preset-sound:5b33c93db49a93cfa0000d559cea4ef4'),
  ('preset-generated-summer-night', 'generated-wind-noise', 'c001', 350, 500, 30, 'music-preset-sound:8a6494017c7bb0338c735f93790b16ca'),
  ('preset-generated-summer-night', 'generated-owl-noise', 'c002', 400, 400, 120, 'music-preset-sound:1594bf98ce3159376de9880592d5d384'),
  ('preset-generated-fireplace', 'generated-fire-noise', 'c000', 1000, 300, 30, 'music-preset-sound:e161f649cbcc2b43910337a5116e6f99'),
  ('preset-generated-fireplace', 'generated-wind-noise', 'c001', 150, 400, 30, 'music-preset-sound:a3a3379cb4f731112a8c8c0fe13d2ecf'),
  ('preset-generated-campfire', 'generated-fire-noise', 'c000', 1000, 300, 30, 'music-preset-sound:7d25c7f9f83eca65d17c5d5d4b9a7264'),
  ('preset-generated-campfire', 'generated-crickets-noise', 'c001', 300, 300, 30, 'music-preset-sound:2564413f2aa14e732003411ed0173799'),
  ('preset-generated-campfire', 'generated-wind-noise', 'c002', 250, 500, 30, 'music-preset-sound:00b9ab44f443c10bf1cfa1a48fffc041'),
  ('preset-generated-coffee-shop', 'generated-voices-noise', 'c000', 1000, 350, 30, 'music-preset-sound:cd5fa8f8460ccd6c63ae72a39726c92f'),
  ('preset-generated-coffee-shop', 'generated-cups-noise', 'c001', 500, 400, 30, 'music-preset-sound:8af1e69ebc034d7d4a8dd2679dd38851'),
  ('preset-generated-coffee-shop', 'generated-espresso-noise', 'c002', 350, 300, 60, 'music-preset-sound:0fadacdbd06e7af4eb90a148bbf9c0df'),
  ('preset-generated-coffee-shop', 'generated-ventilation-noise', 'c003', 250, 100, 30, 'music-preset-sound:7aff687d67993a85f1cfed78b1a40ed4'),
  ('preset-generated-library', 'generated-ventilation-noise', 'c000', 700, 150, 30, 'music-preset-sound:8af2c486bc13bbfb397fc91863109aaa'),
  ('preset-generated-library', 'generated-pages-noise', 'c001', 700, 400, 45, 'music-preset-sound:75a48d813c18ec531e1a69a91340398c'),
  ('preset-generated-library', 'generated-pencil-noise', 'c002', 450, 400, 30, 'music-preset-sound:c896f169cb2ee830ccee128b60cda542'),
  ('preset-generated-night-train', 'generated-train-noise', 'c000', 1000, 250, 30, 'music-preset-sound:afa9f6f6473eb417e01ab128d30f4945'),
  ('preset-generated-night-train', 'generated-rain-distant-noise', 'c001', 350, 300, 30, 'music-preset-sound:67de3ff4edbb4b2a59cce6520f5534e8');

-- A vault that publishes these tables publishes the changes. Any other vault publishes every row of
-- them at its next open, so its captures here say nothing more.
DELETE FROM sync_capture
WHERE table_id IN (59, 60, 61)
  AND table_id NOT IN (SELECT table_id FROM sync_seeded_tables);
