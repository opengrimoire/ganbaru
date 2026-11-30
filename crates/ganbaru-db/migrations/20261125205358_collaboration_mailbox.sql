-- The person's relay mailbox as this device created it, never replicated: only the creating
-- device polls it and names it in the cards it signs, so one device acknowledges and answers
-- the messages that arrive.
--
-- relay_address is the card form of the relay's address, relay_pin the SHA-256 of its TLS
-- certificate, mailbox_id the random id on the relay, and read_through the last sequence this
-- device acknowledged.

CREATE TABLE collaboration_mailbox (
  singleton INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
  relay_address TEXT NOT NULL CHECK (length(relay_address) BETWEEN 1 AND 64),
  relay_pin BLOB NOT NULL CHECK (typeof(relay_pin) = 'blob' AND length(relay_pin) = 32),
  mailbox_id BLOB NOT NULL CHECK (typeof(mailbox_id) = 'blob' AND length(mailbox_id) = 16),
  read_through INTEGER NOT NULL CHECK (read_through >= 0)
) STRICT;
