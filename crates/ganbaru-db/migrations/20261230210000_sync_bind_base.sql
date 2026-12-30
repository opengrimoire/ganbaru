-- How the rows a bind moves reach the bound space: `restated` when the space's own log restates
-- them, `kept` when every member holds the parent's log and reads them from it, and `dropped`
-- when this device removed them because it does not belong to the space.
ALTER TABLE sync_binds ADD COLUMN base TEXT NOT NULL DEFAULT 'restated'
    CHECK (base IN ('restated', 'kept', 'dropped'));
