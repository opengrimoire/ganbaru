-- The scope binds a space's selected authorization chain orders: each child space or scope bind
-- entry names the space a root moves into, and its cutoffs say which operations of the log's
-- space the moved rows keep. Sync rewrites both tables from the selected chain, so a bind of a
-- superseded chain disappears with it. A bind is applied once the root's sync_scopes row is
-- active at the bind's revision.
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
  PRIMARY KEY (space_id, revision)
) STRICT, WITHOUT ROWID;

CREATE UNIQUE INDEX idx_sync_binds_child ON sync_binds(child_space_id);

CREATE TABLE sync_bind_cutoffs (
  space_id BLOB NOT NULL,
  revision INTEGER NOT NULL,
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  seq INTEGER NOT NULL CHECK (seq >= 1),
  PRIMARY KEY (space_id, revision, writer_id),
  FOREIGN KEY (space_id, revision) REFERENCES sync_binds(space_id, revision) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
