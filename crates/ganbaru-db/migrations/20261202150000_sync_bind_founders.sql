-- The member who founded a member child space and the device that anchors it, from the device
-- that signed the bind. Null for a child space the log's anchor founded and for a scope bind,
-- which every existing bind is.
ALTER TABLE sync_binds ADD COLUMN founder_person_key BLOB
  CHECK (founder_person_key IS NULL
      OR (typeof(founder_person_key) = 'blob' AND length(founder_person_key) = 32));
ALTER TABLE sync_binds ADD COLUMN founder_device_id TEXT
  CHECK (founder_device_id IS NULL OR length(CAST(founder_device_id AS BLOB)) BETWEEN 1 AND 128);
