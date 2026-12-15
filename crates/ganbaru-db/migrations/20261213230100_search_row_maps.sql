-- The owner of a full-text search row is an unindexed column, so finding the row of one owner
-- reads the whole index. Each map names the search row of its owner and hands out the row ids:
-- a new entry takes the next id and the search row is written under it. The maps are derived from
-- the search tables and never replicate.
CREATE TABLE quick_notes_search_rows (
  search_rowid INTEGER PRIMARY KEY,
  note_id TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE music_search_rows (
  search_rowid INTEGER PRIMARY KEY,
  item_id TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE chat_communication_search_rows (
  search_rowid INTEGER PRIMARY KEY,
  message_item_id TEXT NOT NULL UNIQUE
) STRICT;

INSERT OR IGNORE INTO quick_notes_search_rows (search_rowid, note_id)
SELECT rowid, note_id FROM quick_notes_search_fts WHERE note_id IS NOT NULL ORDER BY rowid DESC;
DELETE FROM quick_notes_search_fts
WHERE rowid NOT IN (SELECT search_rowid FROM quick_notes_search_rows);
INSERT OR IGNORE INTO music_search_rows (search_rowid, item_id)
SELECT rowid, item_id FROM music_search_fts WHERE item_id IS NOT NULL ORDER BY rowid DESC;
DELETE FROM music_search_fts
WHERE rowid NOT IN (SELECT search_rowid FROM music_search_rows);
INSERT OR IGNORE INTO chat_communication_search_rows (search_rowid, message_item_id)
SELECT rowid, message_item_id FROM chat_communication_search_fts
WHERE message_item_id IS NOT NULL ORDER BY rowid DESC;
DELETE FROM chat_communication_search_fts
WHERE rowid NOT IN (SELECT search_rowid FROM chat_communication_search_rows);

DROP TRIGGER quick_notes_search_insert;
DROP TRIGGER quick_notes_search_update;
DROP TRIGGER quick_notes_search_delete;
DROP TRIGGER quick_note_checklist_items_search_insert;
DROP TRIGGER quick_note_checklist_items_search_update;
DROP TRIGGER quick_note_checklist_items_search_delete;

CREATE TRIGGER quick_notes_search_insert AFTER INSERT ON quick_notes
BEGIN
    INSERT INTO quick_notes_search_rows (note_id) VALUES (NEW.id);
    INSERT INTO quick_notes_search_fts(rowid, note_id, title, body)
    VALUES (
        (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = NEW.id),
        NEW.id,
        NEW.title,
        NEW.body_plain_text || coalesce((
            SELECT char(10) || group_concat(text, char(10)) FROM (
                SELECT text FROM quick_note_checklist_items
                WHERE note_id = NEW.id ORDER BY order_key, id
            )
        ), '')
    );
END;

CREATE TRIGGER quick_notes_search_update AFTER UPDATE OF title, body_plain_text ON quick_notes
BEGIN
    DELETE FROM quick_notes_search_fts
    WHERE rowid = (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = OLD.id);
    DELETE FROM quick_notes_search_rows WHERE note_id = OLD.id;
    INSERT INTO quick_notes_search_rows (note_id) VALUES (NEW.id);
    INSERT INTO quick_notes_search_fts(rowid, note_id, title, body)
    VALUES (
        (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = NEW.id),
        NEW.id,
        NEW.title,
        NEW.body_plain_text || coalesce((
            SELECT char(10) || group_concat(text, char(10)) FROM (
                SELECT text FROM quick_note_checklist_items
                WHERE note_id = NEW.id ORDER BY order_key, id
            )
        ), '')
    );
END;

CREATE TRIGGER quick_notes_search_delete
AFTER DELETE ON quick_notes
BEGIN
    DELETE FROM quick_notes_search_fts
    WHERE rowid = (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = OLD.id);
    DELETE FROM quick_notes_search_rows WHERE note_id = OLD.id;
END;

CREATE TRIGGER quick_note_checklist_items_search_insert AFTER INSERT ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts
    WHERE rowid = (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = NEW.note_id);
    DELETE FROM quick_notes_search_rows WHERE note_id = NEW.note_id;
    INSERT INTO quick_notes_search_rows (note_id)
    SELECT id FROM quick_notes WHERE id = NEW.note_id;
    INSERT INTO quick_notes_search_fts(rowid, note_id, title, body)
    SELECT entry.search_rowid, note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note
    JOIN quick_notes_search_rows AS entry ON entry.note_id = note.id
    WHERE note.id = NEW.note_id;
END;

CREATE TRIGGER quick_note_checklist_items_search_update
AFTER UPDATE OF text, order_key ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts
    WHERE rowid = (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = NEW.note_id);
    DELETE FROM quick_notes_search_rows WHERE note_id = NEW.note_id;
    INSERT INTO quick_notes_search_rows (note_id)
    SELECT id FROM quick_notes WHERE id = NEW.note_id;
    INSERT INTO quick_notes_search_fts(rowid, note_id, title, body)
    SELECT entry.search_rowid, note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note
    JOIN quick_notes_search_rows AS entry ON entry.note_id = note.id
    WHERE note.id = NEW.note_id;
END;

CREATE TRIGGER quick_note_checklist_items_search_delete AFTER DELETE ON quick_note_checklist_items
BEGIN
    DELETE FROM quick_notes_search_fts
    WHERE rowid = (SELECT search_rowid FROM quick_notes_search_rows WHERE note_id = OLD.note_id);
    DELETE FROM quick_notes_search_rows WHERE note_id = OLD.note_id;
    INSERT INTO quick_notes_search_rows (note_id)
    SELECT id FROM quick_notes WHERE id = OLD.note_id;
    INSERT INTO quick_notes_search_fts(rowid, note_id, title, body)
    SELECT entry.search_rowid, note.id, note.title, note.body_plain_text || coalesce((
        SELECT char(10) || group_concat(text, char(10)) FROM (
            SELECT text FROM quick_note_checklist_items
            WHERE note_id = note.id ORDER BY order_key, id
        )
    ), '')
    FROM quick_notes AS note
    JOIN quick_notes_search_rows AS entry ON entry.note_id = note.id
    WHERE note.id = OLD.note_id;
END;

DROP TRIGGER chat_communication_search_delete;
DROP TRIGGER chat_communication_search_insert;

CREATE TRIGGER chat_communication_search_delete
AFTER DELETE ON chat_communication_messages
BEGIN
    DELETE FROM chat_communication_search_fts
    WHERE rowid = (
        SELECT search_rowid FROM chat_communication_search_rows
        WHERE message_item_id = OLD.item_id
    );
    DELETE FROM chat_communication_search_rows WHERE message_item_id = OLD.item_id;
END;

CREATE TRIGGER chat_communication_search_insert
AFTER UPDATE OF current_revision_id ON chat_communication_messages
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
 AND NEW.current_revision_id IS NOT NULL
BEGIN
    DELETE FROM chat_communication_search_fts
    WHERE rowid = (
        SELECT search_rowid FROM chat_communication_search_rows
        WHERE message_item_id = NEW.item_id
    );
    DELETE FROM chat_communication_search_rows WHERE message_item_id = NEW.item_id;
    INSERT INTO chat_communication_search_rows (message_item_id) VALUES (NEW.item_id);
    INSERT INTO chat_communication_search_fts (
        rowid, message_item_id, conversation_id, reply_thread_id,
        author_display_name, normalized_markdown
    )
    SELECT
        (SELECT search_rowid FROM chat_communication_search_rows
         WHERE message_item_id = NEW.item_id),
        NEW.item_id,
        item.conversation_id,
        item.reply_thread_id,
        coalesce(participant.display_name, NEW.author_label_snapshot),
        revision.normalized_markdown
    FROM chat_conversation_items item
    LEFT JOIN chat_participants participant ON participant.id = NEW.author_participant_id
    JOIN chat_communication_message_revisions revision
      ON revision.id = NEW.current_revision_id
    WHERE item.id = NEW.item_id;
END;
