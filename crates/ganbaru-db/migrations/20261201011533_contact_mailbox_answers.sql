-- Received contact requests that arrived through this device's mailbox and whose answer is still
-- owed through the requester's mailbox, with the schedule of its attempts. It names the request
-- without a foreign key, because linked devices replace and prune those rows.
CREATE TABLE contact_mailbox_answers (
  request_id TEXT PRIMARY KEY NOT NULL
      CHECK (length(CAST(request_id AS BLOB)) BETWEEN 1 AND 128),
  attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  next_at_ms INTEGER NOT NULL DEFAULT 0
) STRICT, WITHOUT ROWID;
