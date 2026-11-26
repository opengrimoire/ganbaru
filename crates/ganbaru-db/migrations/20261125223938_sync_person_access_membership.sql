-- Whether each person was a member of the space from each revision of their access history, so
-- admission of an operation reads membership at the revision it was sealed under even after a
-- later removal and readmission. Capabilities alone cannot tell a removal from a grant that holds
-- no capability. Sync rewrites the history from the selected chain; until then a revision at which
-- a person's row records their removal is the only one known to end membership.
ALTER TABLE sync_person_access ADD COLUMN member INTEGER NOT NULL DEFAULT 1
  CHECK (member IN (0, 1));

UPDATE sync_person_access SET member = 0
WHERE EXISTS (
  SELECT 1 FROM sync_people p
  WHERE p.space_id = sync_person_access.space_id
    AND p.person_key = sync_person_access.person_key
    AND p.removed_revision = sync_person_access.revision
);
