-- A scheduled message can mention any person who reads its conversation. People of a shared
-- space have no participant row on each other's devices, so a scheduled person mention keeps the
-- person id in `person_id`, which has no foreign key, and leaves `participant_id` for agents.
-- Posting the message checks again that the person still reads the conversation.
--
-- Scheduled messages carry their mentions in their own sync value, so their bookkeeping is
-- dropped and the next vault open republishes them in the new shape.
ALTER TABLE chat_scheduled_message_references
ADD COLUMN person_id TEXT CHECK (person_id IS NULL OR length(person_id) BETWEEN 1 AND 1024);

DELETE FROM sync_baseline_verdicts WHERE table_id = 390;
DELETE FROM sync_capture WHERE table_id = 390;
DELETE FROM sync_contested_classes WHERE table_id = 390;
DELETE FROM sync_denied_edits WHERE table_id = 390;
DELETE FROM sync_displaced_versions WHERE table_id = 390;
DELETE FROM sync_key_collisions WHERE table_id = 390;
DELETE FROM sync_late_changes WHERE table_id = 390;
DELETE FROM sync_merge_base_frontier WHERE table_id = 390;
DELETE FROM sync_merge_bases WHERE table_id = 390;
DELETE FROM sync_refused_rows WHERE table_id = 390;
DELETE FROM sync_register_versions WHERE table_id = 390;
DELETE FROM sync_restated_groups WHERE table_id = 390;
DELETE FROM sync_row_creations WHERE table_id = 390;
DELETE FROM sync_stale_rows WHERE table_id = 390;
DELETE FROM sync_tombstones WHERE table_id = 390;
DELETE FROM sync_unique_classes WHERE table_id = 390;
DELETE FROM sync_version_assets WHERE table_id = 390;
DELETE FROM sync_version_refs WHERE table_id = 390;
DELETE FROM sync_seeded_tables WHERE table_id = 390;
DELETE FROM sync_rows WHERE table_id = 390;

DROP TRIGGER sync_values_chat_scheduled_message_references_insert;
DROP TRIGGER sync_values_chat_scheduled_message_references_update;

CREATE TRIGGER sync_values_chat_scheduled_message_references_insert
BEFORE INSERT ON chat_scheduled_message_references
WHEN ((typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (NEW.participant_kind IS NULL OR (typeof(NEW.participant_kind) = 'text' AND instr(CAST(NEW.participant_kind AS BLOB), x'00') = 0 AND length(NEW.participant_kind) <= 32 AND length(CAST(NEW.participant_kind AS BLOB)) <= 262144))
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.working_folder_id IS NULL OR (typeof(NEW.working_folder_id) = 'text' AND instr(CAST(NEW.working_folder_id AS BLOB), x'00') = 0 AND trim(NEW.working_folder_id) <> '' AND length(CAST(NEW.working_folder_id AS BLOB)) <= 128))
    AND (NEW.path_kind IS NULL OR (typeof(NEW.path_kind) = 'text' AND instr(CAST(NEW.path_kind AS BLOB), x'00') = 0 AND length(NEW.path_kind) <= 32 AND length(CAST(NEW.path_kind AS BLOB)) <= 262144))
    AND (NEW.relative_path IS NULL OR (typeof(NEW.relative_path) = 'text' AND instr(CAST(NEW.relative_path AS BLOB), x'00') = 0 AND length(NEW.relative_path) <= 4096 AND length(CAST(NEW.relative_path AS BLOB)) <= 262144))
    AND (NEW.execution_environment_id IS NULL OR (typeof(NEW.execution_environment_id) = 'text' AND instr(CAST(NEW.execution_environment_id AS BLOB), x'00') = 0 AND length(NEW.execution_environment_id) <= 2048 AND length(CAST(NEW.execution_environment_id AS BLOB)) <= 262144))
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;

CREATE TRIGGER sync_values_chat_scheduled_message_references_update
BEFORE UPDATE OF reference_kind, label_snapshot, plain_text_projection, start_offset, end_offset, participant_id, participant_kind, channel_id, working_folder_id, path_kind, relative_path, execution_environment_id, task_id, page_id, person_id ON chat_scheduled_message_references
WHEN ((typeof(NEW.reference_kind) = 'text' AND instr(CAST(NEW.reference_kind AS BLOB), x'00') = 0 AND length(NEW.reference_kind) <= 32 AND length(CAST(NEW.reference_kind AS BLOB)) <= 262144)
    AND (typeof(NEW.label_snapshot) = 'text' AND instr(CAST(NEW.label_snapshot AS BLOB), x'00') = 0 AND length(NEW.label_snapshot) <= 4096 AND length(CAST(NEW.label_snapshot AS BLOB)) <= 262144)
    AND (typeof(NEW.plain_text_projection) = 'text' AND instr(CAST(NEW.plain_text_projection AS BLOB), x'00') = 0 AND length(NEW.plain_text_projection) <= 4096 AND length(CAST(NEW.plain_text_projection AS BLOB)) <= 262144)
    AND (typeof(NEW.start_offset) = 'integer' AND NEW.start_offset BETWEEN 0 AND 9223372036854775807)
    AND (typeof(NEW.end_offset) = 'integer' AND NEW.end_offset BETWEEN 1 AND 9223372036854775807)
    AND (NEW.participant_id IS NULL OR (typeof(NEW.participant_id) = 'text' AND instr(CAST(NEW.participant_id AS BLOB), x'00') = 0 AND trim(NEW.participant_id) <> '' AND length(CAST(NEW.participant_id AS BLOB)) <= 128))
    AND (NEW.participant_kind IS NULL OR (typeof(NEW.participant_kind) = 'text' AND instr(CAST(NEW.participant_kind AS BLOB), x'00') = 0 AND length(NEW.participant_kind) <= 32 AND length(CAST(NEW.participant_kind AS BLOB)) <= 262144))
    AND (NEW.channel_id IS NULL OR (typeof(NEW.channel_id) = 'text' AND instr(CAST(NEW.channel_id AS BLOB), x'00') = 0 AND trim(NEW.channel_id) <> '' AND length(CAST(NEW.channel_id AS BLOB)) <= 128))
    AND (NEW.working_folder_id IS NULL OR (typeof(NEW.working_folder_id) = 'text' AND instr(CAST(NEW.working_folder_id AS BLOB), x'00') = 0 AND trim(NEW.working_folder_id) <> '' AND length(CAST(NEW.working_folder_id AS BLOB)) <= 128))
    AND (NEW.path_kind IS NULL OR (typeof(NEW.path_kind) = 'text' AND instr(CAST(NEW.path_kind AS BLOB), x'00') = 0 AND length(NEW.path_kind) <= 32 AND length(CAST(NEW.path_kind AS BLOB)) <= 262144))
    AND (NEW.relative_path IS NULL OR (typeof(NEW.relative_path) = 'text' AND instr(CAST(NEW.relative_path AS BLOB), x'00') = 0 AND length(NEW.relative_path) <= 4096 AND length(CAST(NEW.relative_path AS BLOB)) <= 262144))
    AND (NEW.execution_environment_id IS NULL OR (typeof(NEW.execution_environment_id) = 'text' AND instr(CAST(NEW.execution_environment_id AS BLOB), x'00') = 0 AND length(NEW.execution_environment_id) <= 2048 AND length(CAST(NEW.execution_environment_id AS BLOB)) <= 262144))
    AND (NEW.task_id IS NULL OR (typeof(NEW.task_id) = 'text' AND instr(CAST(NEW.task_id AS BLOB), x'00') = 0 AND trim(NEW.task_id) <> '' AND length(CAST(NEW.task_id AS BLOB)) <= 128))
    AND (NEW.page_id IS NULL OR (typeof(NEW.page_id) = 'text' AND instr(CAST(NEW.page_id AS BLOB), x'00') = 0 AND trim(NEW.page_id) <> '' AND length(CAST(NEW.page_id AS BLOB)) <= 128))
    AND (NEW.person_id IS NULL OR (typeof(NEW.person_id) = 'text' AND instr(CAST(NEW.person_id AS BLOB), x'00') = 0 AND trim(NEW.person_id) <> '' AND length(CAST(NEW.person_id AS BLOB)) <= 128))) IS NOT 1
BEGIN
    SELECT RAISE(ABORT, 'Replicated row values are invalid');
END;
