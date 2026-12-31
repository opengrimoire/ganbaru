-- Revision of the space membership entry in the space's own log that set `membership`, null while
-- the bind in the parent's log sets it.
ALTER TABLE sync_spaces ADD COLUMN membership_revision INTEGER
    CHECK (membership_revision IS NULL OR membership_revision >= 1);
