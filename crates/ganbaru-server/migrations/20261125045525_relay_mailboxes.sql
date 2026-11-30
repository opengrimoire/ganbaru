-- Person mailboxes. Messages are sealed to the owner; the relay keeps only their bytes, a
-- digest, a source tag, and times.

CREATE TABLE relay_mailboxes (
    mailbox_id BLOB PRIMARY KEY NOT NULL CHECK (length(mailbox_id) = 16),
    owner_key BLOB NOT NULL CHECK (length(owner_key) = 32),
    created_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE relay_mailbox_messages (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    mailbox_id BLOB NOT NULL REFERENCES relay_mailboxes (mailbox_id) ON DELETE CASCADE,
    -- SHA-256 of the message, so a replayed deposit is not stored twice.
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    message BLOB NOT NULL CHECK (length(message) > 0),
    -- Keyed hash of the depositing source under a salt the relay keeps only in memory, so a
    -- source's share of a mailbox is bounded without storing its address.
    source_tag BLOB NOT NULL CHECK (length(source_tag) = 16),
    stored_at_ms INTEGER NOT NULL,
    UNIQUE (mailbox_id, digest)
) STRICT;

CREATE INDEX relay_mailbox_messages_source ON relay_mailbox_messages (mailbox_id, source_tag);
CREATE INDEX relay_mailbox_messages_stored ON relay_mailbox_messages (stored_at_ms);

-- Digests of acknowledged messages, kept until the message would have expired, so a replayed
-- deposit is not delivered again.
CREATE TABLE relay_mailbox_acknowledged (
    mailbox_id BLOB NOT NULL REFERENCES relay_mailboxes (mailbox_id) ON DELETE CASCADE,
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    stored_at_ms INTEGER NOT NULL,
    PRIMARY KEY (mailbox_id, digest)
) STRICT;

CREATE INDEX relay_mailbox_acknowledged_stored ON relay_mailbox_acknowledged (stored_at_ms);
