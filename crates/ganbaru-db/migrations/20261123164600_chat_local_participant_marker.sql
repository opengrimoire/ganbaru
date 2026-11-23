-- The local person is the participant marked `is_local`, not a fixed id. The seeded row keeps
-- its id until Chat moves it to the id derived from the person key (`person:` plus the key
-- digest) on first use; foreign keys to `chat_participants(id)` cascade on update and carry
-- every reference. The marker is device state and never replicates.
ALTER TABLE chat_participants
    ADD COLUMN is_local INTEGER NOT NULL DEFAULT 0 CHECK (is_local IN (0, 1));

UPDATE chat_participants SET is_local = 1 WHERE participant_kind = 'local_user';

CREATE TRIGGER chat_participants_local_marker_insert
BEFORE INSERT ON chat_participants
WHEN NEW.is_local = 1 AND NEW.participant_kind != 'local_user'
BEGIN
    SELECT RAISE(ABORT, 'Only the local user can be marked as the local person');
END;

CREATE TRIGGER chat_participants_local_marker_update
BEFORE UPDATE OF is_local, participant_kind ON chat_participants
WHEN NEW.is_local = 1 AND NEW.participant_kind != 'local_user'
BEGIN
    SELECT RAISE(ABORT, 'Only the local user can be marked as the local person');
END;

-- A person's participant carries the id derived from the person key. The seeded row is exempt
-- because it exists before the trigger does; any other row of the kind needs the derived shape.
DROP TRIGGER chat_participants_local_user_identity;

CREATE TRIGGER chat_participants_local_user_identity
BEFORE INSERT ON chat_participants
WHEN NEW.participant_kind = 'local_user'
 AND (length(NEW.id) != 39 OR NEW.id NOT GLOB 'person:*')
BEGIN
    SELECT RAISE(ABORT, 'The local user takes the participant id derived from the person key');
END;
