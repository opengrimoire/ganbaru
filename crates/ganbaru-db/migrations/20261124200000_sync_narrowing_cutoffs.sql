-- Narrowing: a person entry that drops a capability ends the person's current writers the way
-- a removal ends a removed device's, and every writer of the person's devices may claim no
-- revision older than its floor. Sync rewrites these values from the selected chain, like
-- sync_devices.

-- The revision of the entry that fixed removal_cutoff_seq: a removal of the writer's device, a
-- narrowing of its person, or the floor its first operation below it broke. Every cut stored
-- so far came from the removal of the writer's device.
ALTER TABLE sync_writers ADD COLUMN removal_revision INTEGER
  CHECK (removal_revision IS NULL OR removal_revision >= 1);
UPDATE sync_writers SET removal_revision = (
  SELECT d.removed_revision FROM sync_devices d
  WHERE d.space_id = sync_writers.space_id AND d.device_id = sync_writers.device_id
)
WHERE removal_cutoff_seq IS NOT NULL;

-- The floor of the device's writers that no narrowing names: its enrollment, or the latest
-- narrowing of its person; 0 for the owner's devices.
ALTER TABLE sync_devices ADD COLUMN floor_revision INTEGER NOT NULL DEFAULT 0
  CHECK (floor_revision >= 0);

-- What the first narrowing that named a writer fixed for it: operations past cutoff_seq are
-- excluded with the narrowing's revision, and those through it may claim no revision older
-- than floor_revision, the device's floor before the narrowing.
CREATE TABLE sync_narrowing_cutoffs (
  space_id BLOB NOT NULL REFERENCES sync_spaces(space_id) ON DELETE CASCADE
    CHECK (typeof(space_id) = 'blob' AND length(space_id) = 16),
  device_id TEXT NOT NULL CHECK (length(CAST(device_id AS BLOB)) BETWEEN 1 AND 160),
  writer_id BLOB NOT NULL CHECK (typeof(writer_id) = 'blob' AND length(writer_id) = 16),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  cutoff_seq INTEGER NOT NULL CHECK (cutoff_seq >= 1),
  floor_revision INTEGER NOT NULL CHECK (floor_revision >= 0 AND floor_revision < revision),
  PRIMARY KEY (space_id, device_id, writer_id)
) STRICT, WITHOUT ROWID;
