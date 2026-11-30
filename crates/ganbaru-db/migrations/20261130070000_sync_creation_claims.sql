-- Creations an operation carried for a row key that apply skipped, because the key lives in
-- another space or because a bind moves the row. With sync_row_creations, which holds the applied
-- ones, they are every creation competing for the key, so every replica that stores the same
-- operations ranks the same ones. A creation a bind skipped names the space the bind moves its
-- row into.
CREATE TABLE sync_row_claims (
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 1 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  moved_to BLOB CHECK (moved_to IS NULL
    OR (typeof(moved_to) = 'blob' AND length(moved_to) = 16 AND moved_to <> space_id)),
  PRIMARY KEY (table_id, row_key, space_id, writer_id, seq)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_row_claims_writer ON sync_row_claims(writer_id, seq);

-- Rows a settled bind moved out of space_id, by the creations it moved. A removal that later
-- excludes the creation keeps its row here, so the bind moves the key the same way on a replica
-- that met the removal first.
CREATE TABLE sync_row_moves (
  table_id INTEGER NOT NULL CHECK (table_id BETWEEN 1 AND 65535),
  row_key TEXT NOT NULL CHECK (length(CAST(row_key AS BLOB)) BETWEEN 1 AND 128),
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  moved_to BLOB NOT NULL
    CHECK (typeof(moved_to) = 'blob' AND length(moved_to) = 16 AND moved_to <> space_id),
  PRIMARY KEY (table_id, row_key, space_id, writer_id, seq)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_row_moves_writer ON sync_row_moves(writer_id, seq);

-- Creations recorded as key collisions before this table existed compete too.
INSERT INTO sync_row_claims (table_id, row_key, space_id, writer_id, seq)
SELECT table_id, row_key, space_id, writer_id, seq FROM sync_key_collisions;

-- A row whose home differs from the space of the writer that created it was moved there by a
-- bind of that writer's space.
INSERT INTO sync_row_moves (table_id, row_key, space_id, writer_id, seq, moved_to)
SELECT r.table_id, r.row_key, b.space_id, c.writer_id, c.seq, b.child_space_id
FROM sync_rows r
JOIN sync_row_creations c ON c.table_id = r.table_id AND c.row_key = r.row_key
JOIN sync_writers w ON w.writer_id = c.writer_id
JOIN sync_binds b ON b.space_id = w.space_id AND b.child_space_id = r.space_id
    AND b.outcome = 'applied'
WHERE w.space_id <> r.space_id
ON CONFLICT DO NOTHING;
