-- One-time checkpoint fetch grants. The relay keeps a sealed checkpoint under a random locator
-- with a digest of its fetch secret, never the secret, and deletes it once its last chunk is
-- read or its grant expires.

CREATE TABLE relay_checkpoints (
    locator BLOB PRIMARY KEY NOT NULL CHECK (length(locator) = 32),
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    secret_digest BLOB NOT NULL CHECK (length(secret_digest) = 32),
    -- SHA-256 of the checkpoint bytes, checked once every byte is stored.
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    size INTEGER NOT NULL CHECK (size > 0),
    received INTEGER NOT NULL DEFAULT 0 CHECK (received >= 0 AND received <= size),
    -- Set when a fetch secret opens the checkpoint, so no second connection reads it.
    opened INTEGER NOT NULL DEFAULT 0 CHECK (opened IN (0, 1)),
    expires_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX relay_checkpoints_space ON relay_checkpoints (space_id);
CREATE INDEX relay_checkpoints_expires ON relay_checkpoints (expires_at_ms);

CREATE TABLE relay_checkpoint_chunks (
    locator BLOB NOT NULL REFERENCES relay_checkpoints (locator) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    data BLOB NOT NULL CHECK (length(data) > 0),
    PRIMARY KEY (locator, chunk_index)
) STRICT;
