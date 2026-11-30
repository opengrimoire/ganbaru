-- Shared spaces a guest imported from a checkpoint and has not yet confirmed with the anchor the
-- imported log names: the head of the log the import committed. While a row stands the space has
-- no local writer and is served to other devices for record exchange alone; the confirmation
-- deletes it in the transaction that records the join as joined.
CREATE TABLE sync_space_joins (
  space_id BLOB PRIMARY KEY NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  entry_hash BLOB NOT NULL CHECK (typeof(entry_hash) = 'blob' AND length(entry_hash) = 32)
) STRICT, WITHOUT ROWID;
