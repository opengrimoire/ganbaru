-- The space key a checkpoint brought to the device it was sealed to, as an envelope to that
-- device's encryption key. It opens relay records only until the device holds an envelope of its
-- own in sync_space_keys.
CREATE TABLE sync_checkpoint_keys (
  space_id BLOB PRIMARY KEY NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  epoch INTEGER NOT NULL CHECK (epoch >= 1 AND epoch <= 4294967295),
  envelope BLOB NOT NULL CHECK (typeof(envelope) = 'blob' AND length(envelope) = 96)
) STRICT, WITHOUT ROWID;
