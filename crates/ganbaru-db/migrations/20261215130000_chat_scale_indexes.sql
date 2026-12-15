-- Indexes for Chat reads that otherwise walk every conversation item, message revision, or work
-- assignment in the vault. They serve reads only; the tables and their rows stay as they are.

-- The replies of one thread in display order: reply pages, thread summaries, and whether a person
-- took part in a thread.
CREATE INDEX idx_chat_conversation_items_reply_thread
ON chat_conversation_items(reply_thread_id, order_key, id)
WHERE reply_thread_id IS NOT NULL;

-- Recent messages across conversations, newest first, for the personal notices window.
CREATE INDEX idx_chat_conversation_items_message_created
ON chat_conversation_items(created_at, id)
WHERE item_kind = 'message';

-- The revisions of one message in creation order, which number the revision a message shows.
CREATE INDEX idx_chat_communication_message_revisions_message
ON chat_communication_message_revisions(message_item_id, created_at, id);

-- The work that is still open, which marks the channels that ask for attention. Settled work leaves
-- it, so it stays small.
CREATE INDEX idx_chat_work_assignments_open
ON chat_work_assignments(state, reply_thread_id)
WHERE state IN ('queued', 'working', 'waiting_for_answer', 'waiting_for_approval', 'ready_for_review');
