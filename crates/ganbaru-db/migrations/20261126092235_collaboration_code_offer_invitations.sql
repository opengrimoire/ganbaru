-- The invitation an approved code offer issued, by id, until that invitation reaches the
-- redeemer's mailbox. An approval keeps its offer row after the invitation exists so a failed
-- delivery is retried with the same invitation instead of issuing a second one; the row is
-- deleted once delivery succeeds, the invitation stops waiting, or the person dismisses it.

ALTER TABLE collaboration_code_offers ADD COLUMN invitation_id BLOB
  CHECK (invitation_id IS NULL OR (typeof(invitation_id) = 'blob' AND length(invitation_id) = 16));
