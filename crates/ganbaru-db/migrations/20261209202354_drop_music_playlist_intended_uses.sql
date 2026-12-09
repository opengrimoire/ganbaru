-- Music playlists drop intended uses. The table (sync id 56, now retired) and its replication
-- triggers go away, with the sync bookkeeping of the retired table, since the engine treats rows
-- of a table it does not know as corrupt.
DROP TRIGGER sync_capture_music_playlist_intended_uses_delete;
DROP TRIGGER sync_capture_music_playlist_intended_uses_insert;
DROP TRIGGER sync_capture_music_playlist_intended_uses_update;
DROP TRIGGER sync_immutable_music_playlist_intended_uses;
DROP TRIGGER sync_values_music_playlist_intended_uses_insert;
DROP TRIGGER sync_values_music_playlist_intended_uses_update;

DROP TABLE music_playlist_intended_uses;

DELETE FROM sync_baseline_verdicts WHERE table_id = 56;
DELETE FROM sync_capture WHERE table_id = 56;
DELETE FROM sync_contested_classes WHERE table_id = 56;
DELETE FROM sync_denied_edits WHERE table_id = 56;
DELETE FROM sync_displaced_versions WHERE table_id = 56;
DELETE FROM sync_key_collisions WHERE table_id = 56;
DELETE FROM sync_late_changes WHERE table_id = 56;
DELETE FROM sync_merge_base_frontier WHERE table_id = 56;
DELETE FROM sync_merge_bases WHERE table_id = 56;
DELETE FROM sync_refused_rows WHERE table_id = 56;
DELETE FROM sync_register_versions WHERE table_id = 56;
DELETE FROM sync_restated_groups WHERE table_id = 56;
DELETE FROM sync_row_creations WHERE table_id = 56;
DELETE FROM sync_stale_rows WHERE table_id = 56;
DELETE FROM sync_tombstones WHERE table_id = 56;
DELETE FROM sync_unique_classes WHERE table_id = 56;
DELETE FROM sync_version_assets WHERE table_id = 56;
DELETE FROM sync_version_refs WHERE table_id = 56;
DELETE FROM sync_seeded_tables WHERE table_id = 56;
DELETE FROM sync_rows WHERE table_id = 56;
