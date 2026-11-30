-- Verdicts on the rows a bind moved into a shared space that no writer of that space created:
-- whether its baseline may restate each, judged once from the base the bind froze. A row with a
-- reason is excluded from the space on this device: no seal publishes it and no checkpoint
-- carries it. Derived from merge state, so a snapshot copy empties it and judges again.
CREATE TABLE sync_baseline_verdicts (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 0 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  reason TEXT CHECK (reason IS NULL OR length(reason) BETWEEN 1 AND 64),
  PRIMARY KEY (space_id, table_id, row_key)
) STRICT, WITHOUT ROWID;
