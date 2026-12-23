CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL,
    task TEXT NOT NULL CHECK(length(task) BETWEEN 1 AND 4000),
    created_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('saved-local'))
);
CREATE INDEX IF NOT EXISTS idx_tasks_created_at ON tasks(created_at DESC);
