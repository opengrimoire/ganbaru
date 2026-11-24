-- The people of a space's selected authorization chain. Sync rewrites these tables from the
-- selected chain, like sync_devices, so a reselection reverts what a superseded chain set.
-- The owner is the charter's founder and holds every capability; every other person holds the
-- union of a direct grant and a grant mirrored from the parent space. A person whose last grant
-- ends is removed with every device of theirs and keeps the row with its removal revision.
CREATE TABLE sync_people (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  person_key BLOB NOT NULL CHECK (typeof(person_key) = 'blob' AND length(person_key) = 32),
  is_owner INTEGER NOT NULL CHECK (is_owner IN (0, 1)),
  -- Capability masks are unsigned 32-bit values; unknown bits are kept.
  direct_capabilities INTEGER
    CHECK (direct_capabilities IS NULL OR direct_capabilities BETWEEN 0 AND 4294967295),
  direct_expires_at_ms INTEGER
    CHECK (direct_expires_at_ms IS NULL OR direct_capabilities IS NOT NULL),
  inherited_capabilities INTEGER
    CHECK (inherited_capabilities IS NULL OR inherited_capabilities BETWEEN 0 AND 4294967295),
  inherited_expires_at_ms INTEGER
    CHECK (inherited_expires_at_ms IS NULL OR inherited_capabilities IS NOT NULL),
  -- Revision of the latest entry that admitted the person; 0 for the owner.
  admitted_revision INTEGER NOT NULL CHECK (admitted_revision >= 0),
  removed_revision INTEGER CHECK (removed_revision IS NULL OR removed_revision >= 1),
  CHECK (is_owner = 0 OR (removed_revision IS NULL AND direct_capabilities IS NULL
      AND inherited_capabilities IS NULL)),
  PRIMARY KEY (space_id, person_key)
) STRICT, WITHOUT ROWID;

-- The effective capabilities of each person from each revision that changed them, so admission
-- of an operation can read what its author held at the revision it was sealed under.
CREATE TABLE sync_person_access (
  space_id BLOB NOT NULL,
  person_key BLOB NOT NULL,
  revision INTEGER NOT NULL CHECK (revision >= 1),
  capabilities INTEGER NOT NULL CHECK (capabilities BETWEEN 0 AND 4294967295),
  PRIMARY KEY (space_id, person_key, revision),
  FOREIGN KEY (space_id, person_key) REFERENCES sync_people(space_id, person_key)
    ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

-- The person each device belongs to: the owner for the charter anchor and enrolled devices, and
-- the certified person for a person device.
ALTER TABLE sync_devices ADD COLUMN person_key BLOB
  CHECK (person_key IS NULL OR (typeof(person_key) = 'blob' AND length(person_key) = 32));
