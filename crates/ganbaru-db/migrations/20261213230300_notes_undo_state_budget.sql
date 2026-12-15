-- Saving undo state evicts the least recently edited pages beyond a byte budget. The index
-- holds each row's byte length in edit order, so the running total reads only the index.
DROP INDEX IF EXISTS idx_notes_undo_state_updated_at;
CREATE INDEX IF NOT EXISTS idx_notes_undo_state_budget
    ON notes_undo_state(updated_at, page_id, octet_length(state_payload));
