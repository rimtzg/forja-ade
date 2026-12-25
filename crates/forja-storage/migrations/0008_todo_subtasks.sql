ALTER TABLE todo_tasks
    ADD COLUMN parent_task_id TEXT NULL REFERENCES todo_tasks(id) ON DELETE CASCADE;

CREATE INDEX IF NOT EXISTS idx_todo_tasks_parent_pos
    ON todo_tasks (parent_task_id, position ASC, created_at ASC);
