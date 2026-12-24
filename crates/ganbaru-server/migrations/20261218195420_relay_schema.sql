-- Relay server storage. Everything a relay keeps is sealed: it stores only bytes, blind ids, clear
-- slot headers, sizes, digests, and times.
--
-- Spaces come first with their lanes, then one-time checkpoints, then person mailboxes, then
-- setup tokens, then the vault a companion serves.

-- 1. Spaces.

CREATE TABLE relay_spaces (
    space_id BLOB PRIMARY KEY NOT NULL CHECK (length(space_id) = 16),
    -- The space whose admin authorized the claim, or NULL for a space claimed with a setup code. It
    -- names no row: the spaces a removed claimant claimed stay until their own removal, and keep
    -- sharing one quota and one count.
    claimant_id BLOB
        CHECK (claimant_id IS NULL OR (length(claimant_id) = 16 AND claimant_id <> space_id)),
    -- Concatenated 32-byte admin public keys.
    admin_keys BLOB NOT NULL CHECK (length(admin_keys) > 0 AND length(admin_keys) % 32 = 0),
    admin_counter INTEGER NOT NULL CHECK (admin_counter >= 0),
    current_epoch INTEGER NOT NULL CHECK (current_epoch >= 1),
    -- Newest epoch whose credentials the relay refuses although they once were current. Every
    -- epoch up to it is closed. revoked_through is the part of it an admin closed, which a later
    -- repair keeps.
    closed_through INTEGER NOT NULL DEFAULT 0 CHECK (closed_through >= 0),
    revoked_through INTEGER NOT NULL DEFAULT 0 CHECK (revoked_through >= 0),
    -- The admin whose epoch repairs the relay takes, and the authorization epoch it named.
    epoch_holder_key BLOB,
    epoch_holder_term INTEGER NOT NULL DEFAULT 0 CHECK (epoch_holder_term >= 0),
    stored_bytes INTEGER NOT NULL DEFAULT 0 CHECK (stored_bytes >= 0),
    created_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX relay_spaces_claimant ON relay_spaces (claimant_id) WHERE claimant_id IS NOT NULL;

CREATE TABLE relay_epochs (
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    epoch INTEGER NOT NULL CHECK (epoch >= 1),
    access_key BLOB NOT NULL CHECK (length(access_key) = 32),
    -- Key epoch authorization entry; absent for the epoch a space was claimed with.
    entry BLOB,
    registered_at_ms INTEGER NOT NULL,
    PRIMARY KEY (space_id, epoch)
) STRICT;

-- The operation lane: sealed records in arrival order.
CREATE TABLE relay_records (
    arrival INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    writer_id BLOB NOT NULL CHECK (length(writer_id) = 16),
    seq INTEGER NOT NULL CHECK (seq >= 1),
    epoch INTEGER NOT NULL CHECK (epoch >= 1),
    record BLOB NOT NULL,
    stored_at_ms INTEGER NOT NULL,
    UNIQUE (space_id, writer_id, seq)
) STRICT;

CREATE INDEX relay_records_space_arrival ON relay_records (space_id, arrival);

-- Each writer's stored records are exactly the sequences floor up to next_seq - 1.
CREATE TABLE relay_floors (
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    writer_id BLOB NOT NULL CHECK (length(writer_id) = 16),
    floor INTEGER NOT NULL CHECK (floor >= 1),
    next_seq INTEGER NOT NULL CHECK (next_seq >= floor),
    PRIMARY KEY (space_id, writer_id)
) STRICT;

CREATE TABLE relay_assets (
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    asset_id BLOB NOT NULL CHECK (length(asset_id) = 32),
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    chunk_count INTEGER NOT NULL CHECK (chunk_count > chunk_index),
    epoch INTEGER NOT NULL CHECK (epoch >= 1),
    chunk BLOB NOT NULL,
    stored_at_ms INTEGER NOT NULL,
    last_read_at_ms INTEGER NOT NULL,
    PRIMARY KEY (space_id, asset_id, chunk_index)
) STRICT;

CREATE INDEX relay_assets_space_read ON relay_assets (space_id, last_read_at_ms);

-- The authorization record lane: sealed records under blind ids, in arrival order. The arrival
-- position is a transport cursor and is never reused.
CREATE TABLE relay_authorization (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    record_id BLOB NOT NULL CHECK (length(record_id) = 32),
    epoch INTEGER NOT NULL CHECK (epoch > 0),
    record BLOB NOT NULL CHECK (length(record) > 0),
    UNIQUE (space_id, record_id)
) STRICT;

CREATE INDEX relay_authorization_arrival ON relay_authorization (space_id, position);

-- The proposal lane: sealed proposals under blind ids, in arrival order, with the share each
-- counts against. A depositor is an admin key of the space, or the salted tag of a source address
-- when a deposit carries no admin signature. Positions are never reused.
CREATE TABLE relay_proposals (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    attributed INTEGER NOT NULL CHECK (attributed IN (0, 1)),
    depositor BLOB NOT NULL CHECK (length(depositor) = CASE attributed WHEN 1 THEN 32 ELSE 16 END),
    proposal_id BLOB NOT NULL CHECK (length(proposal_id) = 32),
    epoch INTEGER NOT NULL CHECK (epoch > 0),
    record BLOB NOT NULL CHECK (length(record) > 0),
    UNIQUE (space_id, attributed, depositor, proposal_id)
) STRICT;

CREATE INDEX relay_proposals_arrival ON relay_proposals (space_id, position);

-- Sealed log heads, one per request under its blind id, in arrival order.
CREATE TABLE relay_heads (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    head_id BLOB NOT NULL CHECK (length(head_id) = 32),
    record BLOB NOT NULL CHECK (length(record) > 0),
    UNIQUE (space_id, head_id)
) STRICT;

-- 2. Checkpoints.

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

-- 3. Mailboxes.

-- Person mailboxes. Messages are sealed to the owner; the relay keeps only their bytes, a digest,
-- a source tag, and times.
CREATE TABLE relay_mailboxes (
    mailbox_id BLOB PRIMARY KEY NOT NULL CHECK (length(mailbox_id) = 16),
    -- The space whose admin authorized the mailbox, or NULL for a mailbox created with a setup
    -- code. It names no row: a mailbox stays when its claimant is removed, and it counts toward
    -- the claimant's claim limit while it exists.
    claimant_id BLOB CHECK (claimant_id IS NULL OR length(claimant_id) = 16),
    owner_key BLOB NOT NULL CHECK (length(owner_key) = 32),
    created_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX relay_mailboxes_claimant ON relay_mailboxes (claimant_id) WHERE claimant_id IS NOT NULL;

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

-- 4. Setup tokens.

-- One-time setup tokens, kept only as SHA-256 digests.
CREATE TABLE relay_setup_tokens (
    token_hash BLOB PRIMARY KEY NOT NULL CHECK (length(token_hash) = 32),
    expires_at_ms INTEGER NOT NULL
) STRICT;

-- 5. The vault a companion serves.

-- Set only by the server with a full copy that runs this relay beside itself: the space of its
-- vault, whose admins may claim spaces and create mailboxes. The space itself is not stored here
-- and can never be claimed. No key at all means that nobody may claim.
CREATE TABLE relay_vault_claimant (
    singleton INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
    space_id BLOB NOT NULL CHECK (length(space_id) = 16),
    -- Concatenated 32-byte admin public keys.
    admin_keys BLOB NOT NULL CHECK (length(admin_keys) % 32 = 0)
) STRICT;
