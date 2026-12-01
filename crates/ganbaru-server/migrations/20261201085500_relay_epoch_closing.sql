-- Newest epoch whose credentials the relay refuses although they once were current. Every epoch
-- up to it is closed.

ALTER TABLE relay_spaces
ADD COLUMN closed_through INTEGER NOT NULL DEFAULT 0 CHECK (closed_through >= 0);
