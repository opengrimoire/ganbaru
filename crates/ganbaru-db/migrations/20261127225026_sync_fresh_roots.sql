-- A fresh root is a channel or conversation created to be shared with chosen people: it binds
-- into its child space before any of its rows sealed into the parent space. Its device holds the
-- root in sync_held_roots from its creation, so no seal of another space carries it, until a bind
-- applies it or the person releases it to the parent. It never replicates; snapshot copies carry
-- it with the rows it holds back, and Reset sync state keeps it, so no copy or reset seals them.
CREATE TABLE sync_held_roots (
  scope_kind TEXT NOT NULL
    CHECK (scope_kind IN
        ('project', 'notes_folder', 'notes_page', 'chat_channel', 'chat_conversation')),
  root_key TEXT NOT NULL CHECK (length(CAST(root_key AS BLOB)) BETWEEN 1 AND 128),
  held_at_ms INTEGER NOT NULL CHECK (held_at_ms >= 0),
  PRIMARY KEY (scope_kind, root_key)
) STRICT, WITHOUT ROWID;

-- Whether an applied bind bound a fresh root, which every replica judges alike from the log:
-- only the person the root key commits to creates the root in the bound space, and no writer of
-- the log's space that saw the bind creates it there. Existing binds bound roots that lived in
-- their log's space.
ALTER TABLE sync_binds ADD COLUMN fresh INTEGER NOT NULL DEFAULT 0 CHECK (fresh IN (0, 1));
