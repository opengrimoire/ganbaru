-- Authentic person mailbox messages this build cannot read yet, kept sealed by the polling
-- device until an update reads them, never replicated. A message whose mailbox format, kind, or
-- body version is newer than this build is acknowledged on the relay only after its row is
-- written, and each start reopens the rows: a readable one is routed and removed, one that no
-- longer opens or expired is removed, and the rest stay.
--
-- mailbox_id is the mailbox the message was sealed into, sealed the message as the relay served
-- it (at most 8192 bytes), received_at_ms when the relay stored it, and expires_at_ms the
-- signed expiry, at most eight days after the message was created.

CREATE TABLE collaboration_mailbox_deferred (
  message_id BLOB PRIMARY KEY NOT NULL CHECK (typeof(message_id) = 'blob' AND length(message_id) = 16),
  mailbox_id BLOB NOT NULL CHECK (typeof(mailbox_id) = 'blob' AND length(mailbox_id) = 16),
  sealed BLOB NOT NULL CHECK (typeof(sealed) = 'blob' AND length(sealed) BETWEEN 1 AND 8192),
  received_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX collaboration_mailbox_deferred_by_expiry
  ON collaboration_mailbox_deferred (expires_at_ms);
