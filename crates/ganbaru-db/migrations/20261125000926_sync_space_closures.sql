-- The revision at which a space's selected authorization chain closed the space. Sync rewrites
-- it from the selected chain, so a closure a later selection drops reopens the space. A closed
-- space seals and applies no operation and exchanges authorization records only; its rows stay.
CREATE TABLE sync_space_closures (
  space_id BLOB PRIMARY KEY REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  revision INTEGER NOT NULL CHECK (revision > 0)
) STRICT, WITHOUT ROWID;
