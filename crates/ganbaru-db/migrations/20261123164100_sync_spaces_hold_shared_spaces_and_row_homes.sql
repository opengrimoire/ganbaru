-- no-transaction
-- One vault database holds every space its person belongs to: the personal space and the shared
-- spaces of projects, Notes folders and pages, Chat channels, and conversations. A space records
-- its kind, the space it was carved out of, whether its members follow that parent's, and
-- whether it is still open. Each replicated row has exactly one home space, and sync_scopes is
-- the only record of which row roots a shared space.
--
-- sync_spaces loses its unique vault id, since every space of the database belongs to the same
-- vault, and keeps one personal space per database instead. A parent space is not a foreign
-- key: a guest holds a child space without its parent. Existing rows move into the personal
-- space, the only space a database held so far.
--
-- Both tables are referenced with ON DELETE CASCADE, so dropping one would empty its children:
-- foreign keys are off for this connection and the rebuild commits as one transaction. The old
-- tables are copied aside instead of renamed, because domain sync triggers name sync_rows and a
-- rename would reparse them while the table is missing.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE sync_spaces_previous AS SELECT * FROM sync_spaces;
DROP TABLE sync_spaces;

CREATE TABLE sync_spaces (
  space_id BLOB PRIMARY KEY NOT NULL CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  vault_id TEXT NOT NULL CHECK (length(vault_id) BETWEEN 1 AND 160),
  kind TEXT NOT NULL DEFAULT 'personal' CHECK (kind IN ('personal', 'shared')),
  parent_space_id BLOB
    CHECK (parent_space_id IS NULL
        OR (typeof(parent_space_id) = 'blob' AND length(parent_space_id) = 16
            AND parent_space_id <> space_id)),
  membership TEXT NOT NULL DEFAULT 'explicit' CHECK (membership IN ('explicit', 'inherit')),
  state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'closed')),
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms >= 0),
  charter BLOB CHECK (charter IS NULL OR length(charter) >= 1),
  reachable_revision INTEGER NOT NULL DEFAULT 0
    CHECK (reachable_revision >= 0),
  anchor_device_id TEXT
    CHECK (anchor_device_id IS NULL OR length(CAST(anchor_device_id AS BLOB)) BETWEEN 1 AND 160),
  local_device_id TEXT
    CHECK (local_device_id IS NULL OR length(CAST(local_device_id AS BLOB)) BETWEEN 1 AND 160),
  CHECK ((kind = 'personal') = (parent_space_id IS NULL)),
  CHECK (kind = 'shared' OR (membership = 'explicit' AND state = 'active'))
) STRICT;

CREATE UNIQUE INDEX idx_sync_spaces_personal ON sync_spaces(kind) WHERE kind = 'personal';

INSERT INTO sync_spaces
    (space_id, vault_id, kind, parent_space_id, membership, state, created_at_ms, charter,
     reachable_revision, anchor_device_id, local_device_id)
SELECT space_id, vault_id, 'personal', NULL, 'explicit', 'active', created_at_ms, charter,
    reachable_revision, anchor_device_id, local_device_id
FROM sync_spaces_previous;

DROP TABLE sync_spaces_previous;

CREATE TABLE sync_rows_previous AS SELECT * FROM sync_rows;
DROP TABLE sync_rows;

CREATE TABLE sync_rows (
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 1 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  state TEXT NOT NULL CHECK (state IN ('live', 'tombstoned')),
  recovery INTEGER NOT NULL DEFAULT 0 CHECK (recovery IN (0, 1) AND (recovery = 0 OR state = 'tombstoned')),
  conflict_mask INTEGER NOT NULL DEFAULT 0 CHECK (conflict_mask = 0 OR state = 'live'),
  creation_pending INTEGER NOT NULL DEFAULT 0
    CHECK (creation_pending IN (0, 1)),
  PRIMARY KEY (table_id, row_key)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_rows_conflicts ON sync_rows(table_id, row_key) WHERE conflict_mask <> 0;
CREATE INDEX idx_sync_rows_recovery ON sync_rows(table_id, row_key) WHERE recovery = 1;
CREATE INDEX idx_sync_rows_space ON sync_rows(space_id);

-- Merge state exists only once a space does, so a database without a space has no rows to keep.
INSERT INTO sync_rows
    (table_id, row_key, space_id, state, recovery, conflict_mask, creation_pending)
SELECT p.table_id, p.row_key, s.space_id, p.state, p.recovery, p.conflict_mask,
    p.creation_pending
FROM sync_rows_previous p
JOIN sync_spaces s ON s.kind = 'personal';

DROP TABLE sync_rows_previous;

DELETE FROM sync_version_refs
WHERE NOT EXISTS (
  SELECT 1 FROM sync_rows r
  WHERE r.table_id = sync_version_refs.table_id AND r.row_key = sync_version_refs.row_key
);
DELETE FROM sync_register_versions
WHERE NOT EXISTS (
  SELECT 1 FROM sync_rows r
  WHERE r.table_id = sync_register_versions.table_id AND r.row_key = sync_register_versions.row_key
);
DELETE FROM sync_row_creations
WHERE NOT EXISTS (
  SELECT 1 FROM sync_rows r
  WHERE r.table_id = sync_row_creations.table_id AND r.row_key = sync_row_creations.row_key
);
DELETE FROM sync_tombstones
WHERE NOT EXISTS (
  SELECT 1 FROM sync_rows r
  WHERE r.table_id = sync_tombstones.table_id AND r.row_key = sync_tombstones.row_key
);

CREATE TABLE sync_scopes (
  scope_kind TEXT NOT NULL
    CHECK (scope_kind IN
        ('project', 'notes_folder', 'notes_page', 'chat_channel', 'chat_conversation')),
  root_key TEXT NOT NULL CHECK (length(CAST(root_key AS BLOB)) BETWEEN 1 AND 128),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  state TEXT NOT NULL CHECK (state IN ('pending', 'active')),
  bound_revision INTEGER CHECK (bound_revision IS NULL OR bound_revision >= 1),
  PRIMARY KEY (scope_kind, root_key),
  CHECK ((state = 'active') = (bound_revision IS NOT NULL))
) STRICT, WITHOUT ROWID;

CREATE UNIQUE INDEX idx_sync_scopes_space ON sync_scopes(space_id);

COMMIT;

PRAGMA foreign_keys = ON;
