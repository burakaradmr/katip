-- The assignee as the notes step wrote it, kept when no named person matched yet; naming a
-- speaker with that name links the task.
ALTER TABLE tasks ADD COLUMN assignee_name TEXT;
