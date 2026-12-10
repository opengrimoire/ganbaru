-- The heading of each Quick note body line, carried by every run of the line: 0 is normal text,
-- and 1 and 2 are the large and small headings. Existing runs stay normal text.
ALTER TABLE quick_note_text_runs
  ADD COLUMN heading INTEGER NOT NULL DEFAULT 0 CHECK (heading IN (0, 1, 2));
