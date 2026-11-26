-- The message ids the polling device admitted from its person mailbox, each with its expiry,
-- so a restart does not admit an acknowledged message a hostile relay serves again. Written
-- with read_through after each acknowledged page; ids lapse with their messages. 98304 bytes
-- is 4096 ids of 24 bytes each.

ALTER TABLE collaboration_mailbox ADD COLUMN seen BLOB NOT NULL DEFAULT x'' CHECK (
  typeof(seen) = 'blob' AND length(seen) <= 98304 AND length(seen) % 24 = 0
);
