-- The uniqueness of a page's alternative names is a rule of the sync unique class, evaluated per
-- space, not a vault-wide SQL constraint: another member's names in a space the local person cannot
-- see must neither be refused nor revealed. The unique index becomes a plain index and the local
-- command that adds a name checks for a duplicate itself.
DROP INDEX idx_notes_page_aliases_normalized;
CREATE INDEX idx_notes_page_aliases_normalized
    ON notes_page_aliases(normalized_alias);
