-- The device a child anchor entry last pointed a member child space at, after a handover in the
-- child's own log. Null while the founding device anchors the child, which every existing bind
-- does.
ALTER TABLE sync_binds ADD COLUMN anchor_device_id TEXT
  CHECK (anchor_device_id IS NULL OR length(CAST(anchor_device_id AS BLOB)) BETWEEN 1 AND 128);
