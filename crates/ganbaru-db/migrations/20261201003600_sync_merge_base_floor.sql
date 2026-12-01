-- Sequence of each writer up to which the kept merge bases of a space can miss versions in any of
-- its rows, because the space's history was lost together with the rows that recorded it. It goes
-- with its space.
CREATE TABLE sync_merge_base_floor (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (length(space_id) = 16),
  writer_id BLOB NOT NULL CHECK (length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  PRIMARY KEY (space_id, writer_id)
) STRICT, WITHOUT ROWID;

-- Nothing kept the versions the operations stored so far superseded.
INSERT INTO sync_merge_base_floor (space_id, writer_id, seq)
SELECT space_id, writer_id, stored_seq FROM sync_writers WHERE stored_seq >= 1;
