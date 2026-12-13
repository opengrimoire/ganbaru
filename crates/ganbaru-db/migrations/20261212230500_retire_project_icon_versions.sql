-- Project groups (sync table 96) and projects (97) show initials on a color or an uploaded image
-- instead of an icon, so their icon groups (2 and 3) are retired. The sync engine refuses stored
-- versions and pending captures of a group the manifest does not name, so what it keeps about
-- both goes away. The stored late change of a removed device carries every value it wrote in one
-- sealed blob, so a late change that names an icon is dropped whole.
DELETE FROM sync_register_versions WHERE (table_id, group_id) IN (VALUES (96, 2), (97, 3));
DELETE FROM sync_displaced_versions WHERE (table_id, group_id) IN (VALUES (96, 2), (97, 3));
DELETE FROM sync_restated_groups WHERE (table_id, group_id) IN (VALUES (96, 2), (97, 3));
DELETE FROM sync_merge_bases WHERE (table_id, group_id) IN (VALUES (96, 2), (97, 3));
DELETE FROM sync_merge_base_frontier WHERE (table_id, group_id) IN (VALUES (96, 2), (97, 3));
DELETE FROM sync_late_changes
WHERE (table_id = 96 AND mask & 4) OR (table_id = 97 AND mask & 8);

UPDATE sync_rows SET conflict_mask = conflict_mask & ~4 WHERE table_id = 96 AND conflict_mask & 4;
UPDATE sync_rows SET conflict_mask = conflict_mask & ~8 WHERE table_id = 97 AND conflict_mask & 8;
UPDATE sync_capture SET mask = mask & ~4, forced_mask = forced_mask & ~4 WHERE table_id = 96;
UPDATE sync_capture SET mask = mask & ~8, forced_mask = forced_mask & ~8 WHERE table_id = 97;
DELETE FROM sync_capture
WHERE table_id IN (96, 97) AND mask = 0 AND forced_mask = 0 AND created = 0 AND deleted = 0;
