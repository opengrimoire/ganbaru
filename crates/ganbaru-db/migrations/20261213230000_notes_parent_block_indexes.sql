-- Version history resolves a project by following the blocks of its pages to the pages and
-- databases nested in them. The parent indexes lead with the parent type and page, so a lookup by
-- block alone needs its own index.
CREATE INDEX idx_notes_pages_parent_block
    ON notes_pages(parent_block_id) WHERE parent_block_id IS NOT NULL;
CREATE INDEX idx_notes_databases_parent_block
    ON notes_databases(parent_block_id) WHERE parent_block_id IS NOT NULL;
