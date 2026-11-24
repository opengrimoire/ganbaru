-- The owner of a space from each revision of its selected authorization chain: the charter's
-- founder from revision 0, then the person each ownership transfer names from its revision.
-- Sync rewrites it from the selected chain with sync_people, so admission judges an operation
-- by the owner at the revision it was sealed under.
CREATE TABLE sync_space_owners (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  revision INTEGER NOT NULL CHECK (revision >= 0),
  person_key BLOB NOT NULL CHECK (typeof(person_key) = 'blob' AND length(person_key) = 32),
  PRIMARY KEY (space_id, revision)
) STRICT, WITHOUT ROWID;

INSERT INTO sync_space_owners (space_id, revision, person_key)
SELECT space_id, 0, person_key FROM sync_people WHERE is_owner = 1;
