-- The recognized words of a voice recording on this device, as a JSON array of words with their
-- times. A recording without speech keeps an empty array. The audio file is the source of truth, so
-- another device recognizes its own copy, and every note that references the file shares one row.
CREATE TABLE quick_note_recording_transcripts (
  sha256 TEXT PRIMARY KEY NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
  words TEXT NOT NULL CHECK (json_valid(words) AND json_type(words) = 'array'),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) CHECK (trim(created_at) <> '')
);
