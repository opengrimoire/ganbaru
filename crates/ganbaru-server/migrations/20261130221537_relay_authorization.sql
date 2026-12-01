-- The authorization record lane of each space: sealed records under blind ids, in arrival order.
-- The arrival position is a transport cursor and is never reused.

CREATE TABLE relay_authorization (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    space_id BLOB NOT NULL REFERENCES relay_spaces (space_id) ON DELETE CASCADE,
    record_id BLOB NOT NULL CHECK (length(record_id) = 32),
    epoch INTEGER NOT NULL CHECK (epoch > 0),
    record BLOB NOT NULL CHECK (length(record) > 0),
    UNIQUE (space_id, record_id)
) STRICT;

CREATE INDEX relay_authorization_arrival ON relay_authorization (space_id, position);
