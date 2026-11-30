-- The space whose admin authorized the claim, or NULL for a space claimed with a setup code. It
-- names no row: the spaces a removed claimant claimed stay until their own removal, and keep
-- sharing one quota and one count.
ALTER TABLE relay_spaces ADD COLUMN claimant_id BLOB
    CHECK (claimant_id IS NULL OR (length(claimant_id) = 16 AND claimant_id <> space_id));

CREATE INDEX relay_spaces_claimant ON relay_spaces (claimant_id) WHERE claimant_id IS NOT NULL;
