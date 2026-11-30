-- The local person's participant takes the id derived from the person key (`person:` plus the key
-- digest) and is created by Chat when it is missing, so the vault no longer seeds one under a
-- placeholder id. The seeded row and everything that names it are removed; the statements run
-- with sync capture off because the row was never captured and no peer knows it.
UPDATE sync_apply_state SET applying = 1;

DELETE FROM chat_message_references
WHERE id IN (
    SELECT reference_id FROM chat_participant_reference_targets
    WHERE participant_id = 'participant:local-owner'
);

DELETE FROM chat_work_assignments WHERE reviewed_by_participant_id = 'participant:local-owner';

DELETE FROM chat_participants WHERE id = 'participant:local-owner';

DELETE FROM sync_capture WHERE table_id = 352 AND row_key = 'participant:local-owner';

UPDATE sync_apply_state SET applying = 0;

DROP TRIGGER chat_participants_local_user_identity;

CREATE TRIGGER chat_participants_local_user_identity
BEFORE INSERT ON chat_participants
WHEN NEW.participant_kind = 'local_user'
 AND (length(NEW.id) != 39 OR NEW.id NOT GLOB 'person:*')
BEGIN
    SELECT RAISE(ABORT, 'The local user takes the participant id derived from the person key');
END;
