-- The managed assets each retained version references, one row per distinct reference, so
-- the hub can tell which spaces reach an asset: a space reaches it while a live row of the space,
-- or a deleted row it offers for recovery, retains a version that names it. Rows cascade with
-- their version. The rules row records a fingerprint of the asset groups the index was built
-- for; sync rebuilds the index from the retained versions whenever it differs or is missing.
CREATE TABLE sync_version_assets (
  table_id INTEGER NOT NULL,
  row_key TEXT NOT NULL,
  group_id INTEGER NOT NULL,
  writer_id BLOB NOT NULL,
  class TEXT NOT NULL CHECK (length(CAST(class AS BLOB)) BETWEEN 1 AND 64),
  sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
  content_type TEXT NOT NULL CHECK (length(CAST(content_type AS BLOB)) BETWEEN 1 AND 64),
  byte_size INTEGER NOT NULL CHECK (byte_size >= 1),
  PRIMARY KEY (table_id, row_key, group_id, writer_id, class, sha256, content_type, byte_size),
  FOREIGN KEY (table_id, row_key, group_id, writer_id)
      REFERENCES sync_register_versions(table_id, row_key, group_id, writer_id)
      ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_version_assets_digest ON sync_version_assets(class, sha256);

CREATE TABLE sync_version_asset_rules (
  singleton INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
  fingerprint BLOB NOT NULL CHECK (length(fingerprint) = 32)
) STRICT;

-- Creations an operation of a space carried for a row key that lives in another space, or for
-- a row that resolves through such a key. They are skipped instead of applied, and later
-- changes of the same space whose context covers one are skipped too.
CREATE TABLE sync_key_collisions (
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 1 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  PRIMARY KEY (table_id, row_key, space_id, writer_id, seq)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_key_collisions_writer ON sync_key_collisions(writer_id, seq);

-- Applied binds a later chain selection no longer orders. The rows they moved stay in the bound
-- space, and the replica neither seals nor serves that space until an admin resolves it.
CREATE TABLE sync_superseded_binds (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  child_space_id BLOB NOT NULL
    CHECK (typeof(child_space_id) = 'blob' AND length(child_space_id) = 16
        AND child_space_id <> space_id),
  scope_kind TEXT NOT NULL
    CHECK (scope_kind IN
        ('project', 'notes_folder', 'notes_page', 'chat_channel', 'chat_conversation')),
  root_key TEXT NOT NULL CHECK (length(CAST(root_key AS BLOB)) BETWEEN 1 AND 128),
  PRIMARY KEY (space_id, revision, child_space_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_superseded_binds_child ON sync_superseded_binds(child_space_id);
