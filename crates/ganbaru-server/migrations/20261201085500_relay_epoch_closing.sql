-- Newest epoch whose credentials the relay refuses although they once were current. Every epoch
-- up to it is closed. revoked_through is the part of it an admin closed, which a later repair keeps.

ALTER TABLE relay_spaces
ADD COLUMN closed_through INTEGER NOT NULL DEFAULT 0 CHECK (closed_through >= 0);

ALTER TABLE relay_spaces
ADD COLUMN revoked_through INTEGER NOT NULL DEFAULT 0 CHECK (revoked_through >= 0);

-- The admin whose epoch repairs the relay takes, and the authorization epoch it named.

ALTER TABLE relay_spaces ADD COLUMN epoch_holder_key BLOB;

ALTER TABLE relay_spaces
ADD COLUMN epoch_holder_term INTEGER NOT NULL DEFAULT 0 CHECK (epoch_holder_term >= 0);
