-- The default Chat channel keeps its name and its default flag, and archives like any other channel.
DROP TRIGGER chat_channels_default_protected_update;

CREATE TRIGGER chat_channels_default_protected_update
BEFORE UPDATE OF name, is_default ON chat_channels
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND OLD.is_default = 1 AND (NEW.name != OLD.name OR NEW.is_default != 1)
BEGIN
    SELECT RAISE(ABORT, 'The default Chat channel is protected');
END;
