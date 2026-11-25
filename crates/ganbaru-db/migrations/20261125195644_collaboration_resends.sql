-- Device-local schedules of joins in flight, never replicated: only the device that issued an
-- invitation answers its acceptance, and only the device that accepted resends.
--
-- collaboration_regrants counts the checkpoint grants this device sent for one invitation it
-- issued, so a restart never resets the regrant budget. collaboration_acceptances keeps the
-- signed acceptance this device sent for one invitation, with its resend schedule, until a
-- grant answers it or the join ends; each resend wraps it in a fresh mailbox message.

CREATE TABLE collaboration_regrants (
  invitation_id BLOB PRIMARY KEY NOT NULL
    CHECK (typeof(invitation_id) = 'blob' AND length(invitation_id) = 16),
  sent INTEGER NOT NULL CHECK (sent >= 0),
  last_at_ms INTEGER
) STRICT, WITHOUT ROWID;

CREATE TABLE collaboration_acceptances (
  invitation_id BLOB PRIMARY KEY NOT NULL
    CHECK (typeof(invitation_id) = 'blob' AND length(invitation_id) = 16),
  inviter_key BLOB NOT NULL CHECK (typeof(inviter_key) = 'blob' AND length(inviter_key) = 32),
  acceptance BLOB NOT NULL
    CHECK (typeof(acceptance) = 'blob' AND length(acceptance) BETWEEN 1 AND 8192),
  attempts INTEGER NOT NULL CHECK (attempts >= 0),
  next_at_ms INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
