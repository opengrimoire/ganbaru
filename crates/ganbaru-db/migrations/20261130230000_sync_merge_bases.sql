-- Superseded versions of the groups a manifest declares merge bases for, kept on this device so a
-- text merge can read the value concurrent versions started from, and the latest sequence of each
-- writer dropped from them to stay within the caps. Both go with their row and its space.
CREATE TABLE sync_merge_bases (
  retained_order INTEGER PRIMARY KEY,
  table_id INTEGER NOT NULL,
  row_key TEXT NOT NULL,
  group_id INTEGER NOT NULL CHECK (group_id BETWEEN 0 AND 63),
  writer_id BLOB NOT NULL CHECK (length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (length(space_id) = 16),
  clock INTEGER NOT NULL CHECK (clock >= 0),
  value_hash BLOB NOT NULL CHECK (length(value_hash) = 32),
  value_bytes INTEGER NOT NULL CHECK (value_bytes = length(value)),
  value BLOB NOT NULL,
  UNIQUE (table_id, row_key, group_id, writer_id, seq),
  FOREIGN KEY (table_id, row_key) REFERENCES sync_rows(table_id, row_key) ON DELETE CASCADE
) STRICT;
CREATE INDEX idx_sync_merge_bases_space
    ON sync_merge_bases(space_id, retained_order, value_bytes);
CREATE INDEX idx_sync_merge_bases_writer ON sync_merge_bases(writer_id, seq);

CREATE TABLE sync_merge_base_frontier (
  table_id INTEGER NOT NULL,
  row_key TEXT NOT NULL,
  group_id INTEGER NOT NULL CHECK (group_id BETWEEN 0 AND 63),
  writer_id BLOB NOT NULL CHECK (length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  PRIMARY KEY (table_id, row_key, group_id, writer_id),
  FOREIGN KEY (table_id, row_key) REFERENCES sync_rows(table_id, row_key) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
