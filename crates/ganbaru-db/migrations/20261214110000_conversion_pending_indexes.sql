-- The conversion passes run at every vault open and look for rows that still need them. Each index
-- holds only such rows, so it is empty in a converted vault and the pass reads nothing.
CREATE INDEX idx_project_custom_emojis_unsized ON project_custom_emojis(id) WHERE asset_byte_size IS NULL;

-- Attachments whose file name is not their digest name. The extensions match the Chat attachment
-- naming, which a Chat test compares with this condition.
CREATE INDEX idx_chat_attachments_unconverted ON chat_attachments(id)
WHERE managed_relative_path <> 'assets/chat/attachments/' || sha256 || '.' || CASE mime_type
    WHEN 'image/png' THEN 'png'
    WHEN 'image/jpeg' THEN 'jpg'
    WHEN 'image/webp' THEN 'webp'
    WHEN 'image/gif' THEN 'gif'
    WHEN 'text/plain' THEN 'txt'
    ELSE 'bin'
END;
