-- Revisions count separately in each space, so a late change belongs to the space of its removal.
-- An entry of a row without a home is derived again from the stored operations of its space.
ALTER TABLE sync_late_changes RENAME TO sync_late_changes_without_space;

CREATE TABLE sync_late_changes (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  removal_revision INTEGER NOT NULL CHECK (removal_revision >= 1),
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 1 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  change TEXT NOT NULL CHECK (change IN ('values', 'tombstone', 'created')),
  mask INTEGER NOT NULL DEFAULT 0,
  groups BLOB,
  resolved_revision INTEGER CHECK (resolved_revision IS NULL OR resolved_revision > removal_revision),
  resolution TEXT
    CHECK (resolution IS NULL OR resolution IN ('restore', 'discard')),
  PRIMARY KEY (space_id, removal_revision, table_id, row_key),
  CHECK ((resolution IS NULL) = (resolved_revision IS NULL))
) STRICT, WITHOUT ROWID;

INSERT INTO sync_late_changes
  (space_id, removal_revision, table_id, row_key, change, mask, groups, resolved_revision,
   resolution)
SELECT r.space_id, l.removal_revision, l.table_id, l.row_key, l.change, l.mask, l.groups,
  l.resolved_revision, l.resolution
FROM sync_late_changes_without_space l
JOIN sync_rows r ON r.table_id = l.table_id AND r.row_key = l.row_key;

DROP TABLE sync_late_changes_without_space;

CREATE INDEX idx_sync_late_changes_row ON sync_late_changes(table_id, row_key);
