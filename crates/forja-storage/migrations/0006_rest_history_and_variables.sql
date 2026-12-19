DROP TABLE IF EXISTS rest_history;

CREATE TABLE IF NOT EXISTS rest_history (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    request_json TEXT NOT NULL,
    response_json TEXT NULL,
    error_text TEXT NULL,
    status_code INTEGER NULL,
    elapsed_ms INTEGER NULL,
    executed_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_rest_history_ws_time
    ON rest_history (workspace_id, executed_at DESC);

CREATE TABLE IF NOT EXISTS rest_variable_stores (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    name TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS rest_variables (
    id TEXT PRIMARY KEY,
    store_id TEXT NOT NULL REFERENCES rest_variable_stores(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);
