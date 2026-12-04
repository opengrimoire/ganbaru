-- The agents of each project. A project offers an agent to its task people, person fields, the
-- People cells of its pages, and its Chat channels only once someone adds the agent to the
-- project in its settings. A row names the project and the agent by participant id: a named,
-- built-in line, or catalog agent of this person in a personal project, or a published agent in
-- a shared one. It records who added the agent, when that person is known, and when.
--
-- Existing personal projects start with the agents they already use: the agents in their Chat
-- channels and the agents named on their tasks, their person fields, and the People cells of
-- their pages, among the agents this vault holds. A shared project starts empty, since only the
-- owner of a published agent adds it there. Seeded rows hold a placeholder key that the Projects
-- conversion pass rewrites at vault open.

CREATE TABLE project_agents (
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  agent_id TEXT NOT NULL CHECK (
    (length(agent_id) = 38 AND substr(agent_id, 1, 6) = 'agent:'
      AND substr(agent_id, 7) NOT GLOB '*[^0-9a-f]*')
    OR (length(agent_id) = 44 AND substr(agent_id, 1, 12) = 'agent-model:'
      AND substr(agent_id, 13) NOT GLOB '*[^0-9a-f]*')
    OR (length(agent_id) = 46 AND substr(agent_id, 1, 14) = 'agent-catalog:'
      AND substr(agent_id, 15) NOT GLOB '*[^0-9a-f]*')
    OR (length(agent_id) = 74 AND substr(agent_id, 1, 9) = 'agent-of:'
      AND substr(agent_id, 42, 1) = ':' AND substr(agent_id, 43) NOT GLOB '*[^0-9a-f]*')
  ),
  added_by_person_id TEXT CHECK (
    added_by_person_id IS NULL
    OR (length(added_by_person_id) = 39 AND substr(added_by_person_id, 1, 7) = 'person:')
  ),
  added_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(added_at) <> ''),
  sync_key TEXT NOT NULL DEFAULT '' CHECK (length(sync_key) <= 128),
  PRIMARY KEY (project_id, agent_id)
);

CREATE INDEX idx_project_agents_agent ON project_agents(agent_id, project_id);
CREATE UNIQUE INDEX idx_project_agents_sync_key ON project_agents(sync_key);

CREATE TEMP TABLE project_agents_seed (
  project_id TEXT NOT NULL,
  agent_id TEXT NOT NULL,
  PRIMARY KEY (project_id, agent_id)
);

INSERT OR IGNORE INTO project_agents_seed (project_id, agent_id)
SELECT channel.project_id, membership.participant_id
FROM chat_channels AS channel
JOIN chat_conversation_memberships AS membership
  ON membership.conversation_id = channel.conversation_id
WHERE channel.project_id IS NOT NULL AND membership.removed_at IS NULL;

INSERT OR IGNORE INTO project_agents_seed (project_id, agent_id)
SELECT task.project_id, person.participant_id
FROM project_task_people AS person
JOIN project_tasks AS task ON task.id = person.task_id;

INSERT OR IGNORE INTO project_agents_seed (project_id, agent_id)
SELECT field.project_id, entry.agent_id
FROM project_custom_field_person_values AS entry
JOIN project_custom_field_values AS value ON value.sync_key = entry.value_key
JOIN project_custom_fields AS field ON field.id = value.field_id
WHERE entry.agent_id IS NOT NULL;

INSERT OR IGNORE INTO project_agents_seed (project_id, agent_id)
SELECT named.project_id, named.agent_id
FROM (
  SELECT
    (CASE WHEN page.parent_type = 'workspace' THEN page.project_id ELSE
     (WITH RECURSIVE project_walk(id, project_id, depth) AS (
         SELECT page.id, page.project_id, 0
         UNION
         SELECT project_container.id, project_container.project_id, project_walk.depth + 1
         FROM project_walk
         JOIN notes_pages AS project_walked ON project_walked.id = project_walk.id
         JOIN notes_pages AS project_container ON project_container.id = COALESCE(
             project_walked.parent_page_id,
             (SELECT project_block.page_id FROM notes_blocks AS project_block
              WHERE project_block.id = project_walked.parent_block_id),
             (SELECT COALESCE(project_database.parent_page_id, project_database_block.page_id)
              FROM notes_data_sources AS project_data_source
              JOIN notes_databases AS project_database
                ON project_database.id = project_data_source.database_id
              LEFT JOIN notes_blocks AS project_database_block
                ON project_database_block.id = project_database.id
              WHERE project_data_source.id = project_walked.parent_data_source_id)
         )
         WHERE project_walk.project_id IS NULL
           AND project_walked.parent_type <> 'workspace'
           AND project_walk.depth < 64
     )
     SELECT project_walk.project_id FROM project_walk
     WHERE project_walk.project_id IS NOT NULL
     ORDER BY project_walk.depth
     LIMIT 1) END) AS project_id,
    json_extract(entry.value, '$.id') AS agent_id
  FROM notes_page_property_values AS stored
  JOIN notes_pages AS page ON page.id = stored.page_id
  JOIN json_each(CASE WHEN json_valid(stored.value) AND json_type(stored.value) = 'array'
                      THEN stored.value ELSE '[]' END) AS entry
  WHERE stored.value_type = 'people' AND json_type(entry.value, '$.id') = 'text'
) AS named
WHERE named.project_id IS NOT NULL;

INSERT INTO project_agents (project_id, agent_id, added_by_person_id, added_at, sync_key)
SELECT seed.project_id, seed.agent_id, NULL, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
       'pending:project-agent:' || seed.rowid
FROM project_agents_seed AS seed
JOIN projects AS project ON project.id = seed.project_id
JOIN chat_agents AS agent ON agent.participant_id = seed.agent_id
WHERE NOT EXISTS (
  SELECT 1 FROM sync_scopes AS scope
  WHERE scope.scope_kind = 'project' AND scope.root_key = seed.project_id
);

DROP TABLE project_agents_seed;

CREATE TRIGGER project_agents_sync_key_insert
BEFORE INSERT ON project_agents
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project agent sync key is required');
END;

CREATE TRIGGER project_agents_sync_key_update
BEFORE UPDATE OF sync_key ON project_agents
WHEN NEW.sync_key = ''
BEGIN
    SELECT RAISE(ABORT, 'Project agent sync key is required');
END;

CREATE TRIGGER sync_values_project_agents_insert
BEFORE INSERT ON project_agents
WHEN ((typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128)
    AND (NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))
    AND (NEW.agent_id IS NULL OR (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND trim(NEW.agent_id) <> '' AND length(CAST(NEW.agent_id AS BLOB)) <= 128))
    AND (NEW.added_by_person_id IS NULL OR (typeof(NEW.added_by_person_id) = 'text' AND instr(CAST(NEW.added_by_person_id AS BLOB), x'00') = 0 AND length(NEW.added_by_person_id) <= 128 AND length(CAST(NEW.added_by_person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.added_at) = 'text' AND instr(CAST(NEW.added_at AS BLOB), x'00') = 0 AND trim(NEW.added_at) <> '' AND length(CAST(NEW.added_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_project_agents_update
BEFORE UPDATE OF project_id, agent_id, added_by_person_id, added_at ON project_agents
WHEN ((NEW.project_id IS NULL OR (typeof(NEW.project_id) = 'text' AND instr(CAST(NEW.project_id AS BLOB), x'00') = 0 AND trim(NEW.project_id) <> '' AND length(CAST(NEW.project_id AS BLOB)) <= 128))
    AND (NEW.agent_id IS NULL OR (typeof(NEW.agent_id) = 'text' AND instr(CAST(NEW.agent_id AS BLOB), x'00') = 0 AND trim(NEW.agent_id) <> '' AND length(CAST(NEW.agent_id AS BLOB)) <= 128))
    AND (NEW.added_by_person_id IS NULL OR (typeof(NEW.added_by_person_id) = 'text' AND instr(CAST(NEW.added_by_person_id AS BLOB), x'00') = 0 AND length(NEW.added_by_person_id) <= 128 AND length(CAST(NEW.added_by_person_id AS BLOB)) <= 262144))
    AND (typeof(NEW.added_at) = 'text' AND instr(CAST(NEW.added_at AS BLOB), x'00') = 0 AND trim(NEW.added_at) <> '' AND length(CAST(NEW.added_at AS BLOB)) <= 64)) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_immutable_project_agents
BEFORE UPDATE OF sync_key, project_id, agent_id ON project_agents
WHEN (OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
        AND (OLD.sync_key NOT GLOB 'pending:*' OR (typeof(NEW.sync_key) = 'text' AND instr(CAST(NEW.sync_key AS BLOB), x'00') = 0 AND trim(NEW.sync_key) <> '' AND length(CAST(NEW.sync_key AS BLOB)) <= 128) IS NOT 1 OR NEW.sync_key GLOB 'pending:*'))
    OR ((OLD.project_id IS NOT NEW.project_id COLLATE BINARY OR OLD.agent_id IS NOT NEW.agent_id COLLATE BINARY) AND (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0)
BEGIN
    SELECT RAISE(ABORT, 'Replicated row keys and creation times cannot change');
END;

CREATE TRIGGER sync_capture_project_agents_insert
AFTER INSERT ON project_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (117, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_agents_update
AFTER UPDATE ON project_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 117, NEW.sync_key, changed.mask, 0, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    FROM (
        SELECT
            (CASE WHEN OLD.added_by_person_id IS NOT NEW.added_by_person_id COLLATE BINARY OR OLD.added_at IS NOT NEW.added_at COLLATE BINARY
                THEN 2 ELSE 0 END)
            AS mask
    ) AS changed
    WHERE changed.mask <> 0
    ON CONFLICT (table_id, row_key) DO UPDATE SET mask = mask | excluded.mask;
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    SELECT 117, NEW.sync_key, 7, 1, 0, CAST(unixepoch('subsec') * 1000 AS INTEGER)
    WHERE OLD.sync_key IS NOT NEW.sync_key COLLATE BINARY
    ON CONFLICT (table_id, row_key) DO UPDATE SET
        mask = mask | excluded.mask, created = 1, deleted = 0;
END;

CREATE TRIGGER sync_capture_project_agents_delete
AFTER DELETE ON project_agents
WHEN (SELECT applying FROM sync_apply_state WHERE singleton = 1) = 0
BEGIN
    INSERT INTO sync_capture (table_id, row_key, mask, created, deleted, captured_at_ms)
    VALUES (117, OLD.sync_key, 0, 0, 1, CAST(unixepoch('subsec') * 1000 AS INTEGER))
    ON CONFLICT (table_id, row_key) DO UPDATE SET deleted = 1;
END;
