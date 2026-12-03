-- The space whose admin authorized the mailbox, or NULL for a mailbox created with a setup code.
-- It names no row: a mailbox stays when its claimant is removed, and it counts toward the
-- claimant's claim limit while it exists.
ALTER TABLE relay_mailboxes ADD COLUMN claimant_id BLOB
    CHECK (claimant_id IS NULL OR length(claimant_id) = 16);

CREATE INDEX relay_mailboxes_claimant ON relay_mailboxes (claimant_id) WHERE claimant_id IS NOT NULL;
