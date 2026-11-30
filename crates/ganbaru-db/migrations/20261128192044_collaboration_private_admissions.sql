-- Device-local, never replicated: the people the founding device means to admit to a private
-- channel or direct conversation it creates, kept until each admission lands or the
-- conversation goes. Only the device that anchors the project founds and admits, so the intent
-- never needs to leave it, and a failed founding or admission is finished from this list
-- without asking for the people again. A direct conversation's id is random, so this list is
-- also how the creating device finds its own conversation with a person before they are
-- admitted.

CREATE TABLE collaboration_private_admissions (
  conversation_id TEXT NOT NULL REFERENCES chat_conversations(id)
    ON UPDATE CASCADE ON DELETE CASCADE,
  person_key TEXT NOT NULL CHECK (length(person_key) BETWEEN 1 AND 128),
  created_at_ms INTEGER NOT NULL CHECK (created_at_ms >= 0),
  PRIMARY KEY (conversation_id, person_key)
) STRICT, WITHOUT ROWID;

CREATE INDEX idx_collaboration_private_admissions_person
ON collaboration_private_admissions(person_key, conversation_id);
