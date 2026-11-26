-- Ownership transfer offers this device sent as a space's owner or received as the candidate,
-- and the candidate's answer once it arrives. Never replicated: an offer is a mailbox exchange
-- between two people, and ownership moves only when the space log sequences the admin grant
-- and the take. A row is deleted when it is declined, when it lapses, or once the space log
-- names its new owner.

CREATE TABLE collaboration_transfer_offers (
  offer_id BLOB PRIMARY KEY NOT NULL CHECK (typeof(offer_id) = 'blob' AND length(offer_id) = 16),
  direction TEXT NOT NULL CHECK (direction IN ('sent', 'received')),
  space_id BLOB NOT NULL CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  owner_key BLOB NOT NULL CHECK (typeof(owner_key) = 'blob' AND length(owner_key) = 32),
  candidate_key BLOB NOT NULL CHECK (typeof(candidate_key) = 'blob' AND length(candidate_key) = 32),
  offered_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL CHECK (expires_at_ms > offered_at_ms),
  state TEXT NOT NULL CHECK (state IN ('open', 'accepted')),
  taking_device_id TEXT CHECK (taking_device_id IS NULL OR length(CAST(taking_device_id AS BLOB)) BETWEEN 1 AND 160),
  taking_admin_key BLOB CHECK (taking_admin_key IS NULL OR (typeof(taking_admin_key) = 'blob' AND length(taking_admin_key) = 32)),
  CHECK ((state = 'accepted') = (taking_device_id IS NOT NULL AND taking_admin_key IS NOT NULL))
) STRICT, WITHOUT ROWID;

CREATE INDEX collaboration_transfer_offers_space ON collaboration_transfer_offers (space_id);
