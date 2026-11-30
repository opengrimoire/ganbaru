-- Whether an operation deletes a row naming a cause other than that row, read from its body
-- when it is stored. The writer cut moves before such a deletion when its cascade continues
-- across the cut, and compaction later empties the body, so the flag keeps that decision the
-- same on every replica. Operations stored before this column existed read as not following.
ALTER TABLE sync_ops ADD COLUMN follows_deletion INTEGER NOT NULL DEFAULT 0
  CHECK (follows_deletion IN (0, 1));
