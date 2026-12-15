-- The Notes search index follows edits through a queue of changed sources instead of comparing
-- every source with a fingerprint. Triggers queue the source of a write in its own transaction,
-- whichever path writes it, sync included, and the next search derives only the queued sources.
--
-- Queue kinds:
--   page         one page's own entry, its aliases, property values, and relations
--   page_links   `page`, its `child_page` block, and the pages related to it
--   block, comment, file   entries of one block, one comment, or one asset
--   data_source  `page_links` of every page of the data source

CREATE TABLE notes_search_dirty (
  kind TEXT NOT NULL CHECK (
      kind IN ('page', 'page_links', 'block', 'comment', 'file', 'data_source')
  ),
  id TEXT NOT NULL,
  PRIMARY KEY (kind, id)
) WITHOUT ROWID;

-- The index is derived, so it is emptied and built again by the next search. `search_rowid` is
-- the `notes_search_fts` rowid of an entry, the only indexed way to reach one full text row.
DROP TABLE notes_search_fts;
DELETE FROM notes_search_index_state;
DROP TABLE notes_search_index;

CREATE TABLE notes_search_index (
  search_rowid INTEGER PRIMARY KEY,
  id TEXT NOT NULL UNIQUE CHECK (trim(id) <> ''),
  source_type TEXT NOT NULL CHECK (
      source_type IN ('page', 'block', 'comment', 'property', 'file', 'alias', 'metadata')
  ),
  page_id TEXT NOT NULL REFERENCES notes_pages(id) ON DELETE CASCADE,
  block_id TEXT REFERENCES notes_blocks(id) ON DELETE CASCADE,
  comment_id TEXT REFERENCES notes_comments(id) ON DELETE CASCADE,
  property_id TEXT,
  -- The related page of a relation entry, whose edit time is part of the entry's time.
  target_page_id TEXT,
  block_type TEXT,
  title TEXT NOT NULL DEFAULT '',
  body TEXT NOT NULL DEFAULT '',
  metadata TEXT NOT NULL DEFAULT '',
  source_last_edited_time TEXT NOT NULL CHECK (trim(source_last_edited_time) <> ''),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(updated_at) <> '')
);

CREATE VIRTUAL TABLE notes_search_fts USING fts5(
    index_id UNINDEXED,
    title,
    body,
    metadata,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE INDEX idx_notes_search_index_block
    ON notes_search_index(block_id, source_last_edited_time DESC, id);
CREATE INDEX idx_notes_search_index_comment
    ON notes_search_index(comment_id, source_last_edited_time DESC, id);
CREATE INDEX idx_notes_search_index_page
    ON notes_search_index(page_id, source_type, source_last_edited_time DESC, id);

CREATE TRIGGER notes_search_index_delete AFTER DELETE ON notes_search_index
BEGIN
    DELETE FROM notes_search_fts WHERE rowid = OLD.search_rowid;
END;

-- `ON CONFLICT DO NOTHING` rather than `INSERT OR IGNORE`: an upsert that fires a trigger
-- replaces the trigger's `OR` clause with its own.

CREATE TRIGGER notes_search_dirty_page_insert AFTER INSERT ON notes_pages
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page_links', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_page_update AFTER UPDATE ON notes_pages
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_page_links_update AFTER UPDATE ON notes_pages
WHEN OLD.title IS NOT NEW.title
  OR OLD.in_trash IS NOT NEW.in_trash
  OR OLD.archived IS NOT NEW.archived
  OR OLD.parent_type IS NOT NEW.parent_type
  OR OLD.parent_data_source_id IS NOT NEW.parent_data_source_id
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page_links', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_page_delete AFTER DELETE ON notes_pages
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page_links', OLD.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_alias_insert AFTER INSERT ON notes_page_aliases
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', NEW.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_alias_update AFTER UPDATE ON notes_page_aliases
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.page_id), ('page', NEW.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_alias_delete AFTER DELETE ON notes_page_aliases
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_value_insert AFTER INSERT ON notes_page_property_values
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', NEW.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_value_update AFTER UPDATE ON notes_page_property_values
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.page_id), ('page', NEW.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_value_delete AFTER DELETE ON notes_page_property_values
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_rollup_insert AFTER INSERT ON notes_data_source_rollup_cache
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', NEW.source_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_rollup_update AFTER UPDATE ON notes_data_source_rollup_cache
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.source_page_id), ('page', NEW.source_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_rollup_delete AFTER DELETE ON notes_data_source_rollup_cache
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('page', OLD.source_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_edge_insert AFTER INSERT ON notes_relation_edges
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        VALUES ('page', NEW.source_page_id), ('page', NEW.target_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_edge_update AFTER UPDATE ON notes_relation_edges
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        VALUES ('page', OLD.source_page_id), ('page', OLD.target_page_id),
               ('page', NEW.source_page_id), ('page', NEW.target_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_edge_delete AFTER DELETE ON notes_relation_edges
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        VALUES ('page', OLD.source_page_id), ('page', OLD.target_page_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_block_insert AFTER INSERT ON notes_blocks
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_block_update AFTER UPDATE ON notes_blocks
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_block_type_update AFTER UPDATE ON notes_blocks
WHEN OLD.type IS NOT NEW.type
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        SELECT 'file', asset_id FROM notes_asset_references WHERE block_id = NEW.id
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_block_delete AFTER DELETE ON notes_blocks
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', OLD.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_view_state_insert AFTER INSERT ON notes_block_view_state
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', NEW.block_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_view_state_update AFTER UPDATE ON notes_block_view_state
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', OLD.block_id), ('block', NEW.block_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_view_state_delete AFTER DELETE ON notes_block_view_state
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('block', OLD.block_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_comment_insert AFTER INSERT ON notes_comments
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('comment', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_comment_update AFTER UPDATE ON notes_comments
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('comment', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_comment_delete AFTER DELETE ON notes_comments
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('comment', OLD.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_thread_update AFTER UPDATE ON notes_comment_threads
WHEN OLD.page_id IS NOT NEW.page_id OR OLD.parent_block_id IS NOT NEW.parent_block_id
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        SELECT 'comment', id FROM notes_comments WHERE thread_id = NEW.id
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_asset_update AFTER UPDATE ON notes_assets
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('file', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_reference_insert AFTER INSERT ON notes_asset_references
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('file', NEW.asset_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_reference_update AFTER UPDATE ON notes_asset_references
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('file', OLD.asset_id), ('file', NEW.asset_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_reference_delete AFTER DELETE ON notes_asset_references
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('file', OLD.asset_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_property_insert AFTER INSERT ON notes_data_source_properties
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', NEW.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_property_update AFTER UPDATE ON notes_data_source_properties
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', OLD.data_source_id), ('data_source', NEW.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_property_delete AFTER DELETE ON notes_data_source_properties
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', OLD.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_option_insert AFTER INSERT ON notes_data_source_property_options
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', NEW.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_option_update AFTER UPDATE ON notes_data_source_property_options
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', OLD.data_source_id), ('data_source', NEW.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_option_delete AFTER DELETE ON notes_data_source_property_options
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', OLD.data_source_id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_data_source_insert AFTER INSERT ON notes_data_sources
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_data_source_update AFTER UPDATE ON notes_data_sources
WHEN OLD.in_trash IS NOT NEW.in_trash OR OLD.database_id IS NOT NEW.database_id
BEGIN
    INSERT INTO notes_search_dirty (kind, id) VALUES ('data_source', NEW.id)
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_database_insert AFTER INSERT ON notes_databases
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        SELECT 'data_source', id FROM notes_data_sources WHERE database_id = NEW.id
        ON CONFLICT (kind, id) DO NOTHING;
END;

CREATE TRIGGER notes_search_dirty_database_update AFTER UPDATE ON notes_databases
WHEN OLD.in_trash IS NOT NEW.in_trash
BEGIN
    INSERT INTO notes_search_dirty (kind, id)
        SELECT 'data_source', id FROM notes_data_sources WHERE database_id = NEW.id
        ON CONFLICT (kind, id) DO NOTHING;
END;

-- The direct side of a relation link is the edge itself and the other side is found from the
-- edge's target, so one page's links are read by index. Reading `notes_relation_pairs` here
-- computes every pair of the vault first. The pair rules are the same.
DROP VIEW notes_relation_links;

CREATE VIEW notes_relation_links AS
SELECT
    edge.source_page_id AS source_page_id,
    property.data_source_id AS source_data_source_id,
    edge.source_property_id AS source_property_id,
    property.name AS source_property_name,
    edge.target_page_id AS target_page_id,
    target_page.parent_data_source_id AS target_data_source_id,
    edge.created_time AS created_time
FROM notes_relation_edges AS edge
JOIN notes_pages AS source_page ON source_page.id = edge.source_page_id
JOIN notes_pages AS target_page ON target_page.id = edge.target_page_id
JOIN notes_data_source_properties AS property
  ON property.data_source_id = source_page.parent_data_source_id
 AND property.property_id = edge.source_property_id
 AND property.type = 'relation'
WHERE target_page.parent_data_source_id = json_extract(property.config, '$.relation.data_source_id')
UNION ALL
SELECT
    edge.target_page_id,
    peer.data_source_id,
    peer.property_id,
    peer.name,
    edge.source_page_id,
    property.data_source_id,
    edge.created_time
FROM notes_relation_edges AS edge
JOIN notes_pages AS source_page ON source_page.id = edge.source_page_id
JOIN notes_pages AS target_page ON target_page.id = edge.target_page_id
JOIN notes_data_source_properties AS property
  ON property.data_source_id = source_page.parent_data_source_id
 AND property.property_id = edge.source_property_id
 AND property.type = 'relation'
JOIN notes_data_source_properties AS peer
  ON peer.data_source_id = target_page.parent_data_source_id
 AND peer.type = 'relation'
WHERE NOT (peer.data_source_id = property.data_source_id
       AND peer.property_id = property.property_id
       AND edge.source_page_id = edge.target_page_id)
  AND json_extract(property.config, '$.relation.data_source_id') = peer.data_source_id
  AND json_extract(peer.config, '$.relation.data_source_id') = property.data_source_id
  AND CASE
      WHEN json_extract(property.config, '$.relation.dual_property.synced_property_id') = peer.property_id
       AND json_extract(peer.config, '$.relation.dual_property.synced_property_id') = property.property_id
      THEN 1
      WHEN json_extract(property.config, '$.relation.dual_property.synced_property_id') = peer.property_id
      THEN NOT EXISTS (
              SELECT 1 FROM notes_data_source_properties AS named
              WHERE named.data_source_id = property.data_source_id
                AND named.property_id = json_extract(peer.config, '$.relation.dual_property.synced_property_id')
                AND named.type = 'relation'
                AND json_extract(named.config, '$.relation.data_source_id') = peer.data_source_id)
          AND NOT EXISTS (
              SELECT 1 FROM notes_data_source_properties AS other
              WHERE other.data_source_id = property.data_source_id
                AND other.property_id < property.property_id
                AND other.type = 'relation'
                AND json_extract(other.config, '$.relation.data_source_id') = peer.data_source_id
                AND json_extract(other.config, '$.relation.dual_property.synced_property_id') = peer.property_id)
      WHEN json_extract(peer.config, '$.relation.dual_property.synced_property_id') = property.property_id
      THEN NOT EXISTS (
              SELECT 1 FROM notes_data_source_properties AS named
              WHERE named.data_source_id = peer.data_source_id
                AND named.property_id = json_extract(property.config, '$.relation.dual_property.synced_property_id')
                AND named.type = 'relation'
                AND json_extract(named.config, '$.relation.data_source_id') = property.data_source_id)
          AND NOT EXISTS (
              SELECT 1 FROM notes_data_source_properties AS other
              WHERE other.data_source_id = peer.data_source_id
                AND other.property_id < peer.property_id
                AND other.type = 'relation'
                AND json_extract(other.config, '$.relation.data_source_id') = property.data_source_id
                AND json_extract(other.config, '$.relation.dual_property.synced_property_id') = property.property_id)
      ELSE 0
  END;
