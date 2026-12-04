-- When an issued code stops being redeemable, as the person last chose it. The code's signed
-- expiry is the longest a code lives and stays the outer bound; this stored expiry may be
-- earlier and changes without changing the code. An existing row lapses an invitation
-- lifetime after its signed expiry, so it takes that signed expiry.

ALTER TABLE collaboration_code_offers ADD COLUMN expires_at_ms INTEGER NOT NULL DEFAULT 0;

UPDATE collaboration_code_offers SET expires_at_ms = lapses_at_ms - 604800000;
