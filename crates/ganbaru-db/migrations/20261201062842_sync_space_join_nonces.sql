-- The nonce a joining device drew for the log head it asks the anchor for through a relay, and
-- when it drew it. Both are empty until it asks, and leave with the row.
ALTER TABLE sync_space_joins ADD COLUMN head_nonce BLOB
  CHECK (head_nonce IS NULL OR (typeof(head_nonce) = 'blob' AND length(head_nonce) = 32));
ALTER TABLE sync_space_joins ADD COLUMN head_nonce_at_ms INTEGER
  CHECK ((head_nonce IS NULL) = (head_nonce_at_ms IS NULL));
