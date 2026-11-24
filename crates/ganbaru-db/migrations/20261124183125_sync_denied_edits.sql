-- Local edits the write rules denied at seal: the capabilities the local person held at the
-- writer's revision did not allow the change, so it never sealed and the domain row keeps the
-- edit only here. One entry per row, replaced by a later denial of the same row.
CREATE TABLE sync_denied_edits (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 0 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  reason TEXT NOT NULL CHECK (length(reason) BETWEEN 1 AND 64),
  PRIMARY KEY (space_id, table_id, row_key)
) STRICT, WITHOUT ROWID;
