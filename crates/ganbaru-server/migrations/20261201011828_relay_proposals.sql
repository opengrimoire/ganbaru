-- The proposal lane of each space: sealed proposals under blind ids, in arrival order, with the
-- share each counts against. A depositor is an admin key of the space, or the salted tag of a
-- source address when a deposit carries no admin signature. Positions are never reused.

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
