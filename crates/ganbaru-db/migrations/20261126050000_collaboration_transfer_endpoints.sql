-- The endpoints the candidate's accepted answer names for the taking desktop, as a JSON array
-- of `host:port` texts, where the owner's device dials that desktop while it holds the offer
-- and once it anchors the space.

ALTER TABLE collaboration_transfer_offers
  ADD COLUMN taking_endpoints TEXT CHECK (taking_endpoints IS NULL OR (json_valid(taking_endpoints) AND json_type(taking_endpoints) = 'array'));
