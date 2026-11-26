-- The newest ownership transfer offer this device declined as the candidate, per space, kept
-- until every offer made at or before it has expired. A declined offer row is deleted, so this
-- is what stops the mailbox from bringing it back, or an older offer of the space in its place.
-- Never replicated, like the offers themselves.

CREATE TABLE collaboration_declined_transfer_offers (
  space_id BLOB PRIMARY KEY NOT NULL CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  offered_at_ms INTEGER NOT NULL,
  forget_at_ms INTEGER NOT NULL CHECK (forget_at_ms > offered_at_ms)
) STRICT, WITHOUT ROWID;
