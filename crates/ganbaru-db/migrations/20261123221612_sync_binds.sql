-- The scope binds a space's selected authorization chain orders: each child space or scope bind
-- entry names the space a root moves into, and its cutoffs say which operations of the log's
-- space the moved rows keep. Sync rewrites both tables from the selected chain, so a bind of a
-- superseded chain disappears with it, and keeps the outcome of a bind the rewrite leaves alone.
-- A pending bind applies once the replica applied the log's operations through its cutoffs, and
-- is void when its root did not live in the log's space at its cutoffs, its child space charter
-- does not match, or another bind already bound its root or space. Logs of several spaces may
-- name one root or one bound space; the pending bind with the lowest space id and revision
-- holds the pending scope.
CREATE TABLE sync_binds (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  child_space_id BLOB NOT NULL
    CHECK (typeof(child_space_id) = 'blob' AND length(child_space_id) = 16
        AND child_space_id <> space_id),
  scope_kind TEXT NOT NULL
    CHECK (scope_kind IN
        ('project', 'notes_folder', 'notes_page', 'chat_channel', 'chat_conversation')),
  root_key TEXT NOT NULL CHECK (length(CAST(root_key AS BLOB)) BETWEEN 1 AND 128),
  -- Charter hash a child space entry names; null for a scope bind.
  charter_digest BLOB CHECK (charter_digest IS NULL
      OR (typeof(charter_digest) = 'blob' AND length(charter_digest) = 32)),
  outcome TEXT NOT NULL DEFAULT 'pending' CHECK (outcome IN ('pending', 'applied', 'void')),
  PRIMARY KEY (space_id, revision)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_sync_binds_child ON sync_binds(child_space_id);

CREATE TABLE sync_bind_cutoffs (
  space_id BLOB NOT NULL,
  revision INTEGER NOT NULL,
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  PRIMARY KEY (space_id, revision, writer_id),
  FOREIGN KEY (space_id, revision) REFERENCES sync_binds(space_id, revision) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
