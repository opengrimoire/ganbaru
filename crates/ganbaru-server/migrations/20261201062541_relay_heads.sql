-- Sealed log heads of each space, one per request under its blind id, in arrival order.

CREATE TABLE relay_heads (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    head_id BLOB NOT NULL CHECK (length(head_id) = 32),
    record BLOB NOT NULL CHECK (length(record) > 0),
    UNIQUE (space_id, head_id)
) STRICT;
