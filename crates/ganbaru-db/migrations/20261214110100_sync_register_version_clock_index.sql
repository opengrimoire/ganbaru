-- The clock check asks which writers merged versions with clocks far ahead of the local time.
-- Such versions are rare, so the range this index opens is normally empty.
CREATE INDEX idx_sync_register_versions_clock ON sync_register_versions(clock, writer_id);
