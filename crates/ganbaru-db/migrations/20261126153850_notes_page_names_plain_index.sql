-- A page's alternative names are unique within each space, not across the vault: the sync rule
-- keeps one per space, and another person's names in a space the local person cannot see must
-- neither be refused nor revealed. The unique index becomes a plain index for lookups, and the
-- command that adds a name checks for a duplicate in the page's own space.
DROP INDEX IF EXISTS idx_notes_page_aliases_normalized;
CREATE INDEX idx_notes_page_aliases_normalized
    ON notes_page_aliases(normalized_alias);
