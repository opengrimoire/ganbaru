-- What an invitation code this device issued offers once its redemption is approved: the scope,
-- the title the invitee sees, the capabilities, and the access end. Never replicated: only the
-- issuing device answers a redemption, and the code itself names no scope, so the offer stays
-- with the device that will issue the invitation. A row is deleted once that invitation is
-- issued, the redemption is declined, or the offer lapses: the code's expiry plus the time an
-- approval may wait.

CREATE TABLE collaboration_code_offers (
  code_id BLOB PRIMARY KEY NOT NULL CHECK (typeof(code_id) = 'blob' AND length(code_id) = 16),
  scope_kind TEXT NOT NULL CHECK (length(scope_kind) BETWEEN 1 AND 32),
  root_key TEXT NOT NULL CHECK (length(root_key) BETWEEN 1 AND 128),
  title TEXT NOT NULL CHECK (length(CAST(title AS BLOB)) BETWEEN 1 AND 160),
  capabilities INTEGER NOT NULL CHECK (capabilities BETWEEN 0 AND 4294967295),
  access_end_ms INTEGER,
  lapses_at_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
