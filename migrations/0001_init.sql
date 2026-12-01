-- 初始 schema。迁移只追加，不修改历史文件。

CREATE TABLE IF NOT EXISTS accounts (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    name              TEXT    NOT NULL,
    uid               TEXT    NOT NULL DEFAULT '',
    cookie_encrypted  TEXT    NOT NULL,
    enabled           INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    note              TEXT    NOT NULL DEFAULT '',
    created_at        TEXT    NOT NULL,
    updated_at        TEXT    NOT NULL,
    last_run_at       TEXT,
    last_status       TEXT,
    last_message      TEXT
);

-- Cookie 加密串本身唯一：同一账号重复扫码不会产生重复记录
CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_cookie ON accounts (cookie_encrypted);
CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_uid ON accounts (uid) WHERE uid <> '';

CREATE TABLE IF NOT EXISTS task_logs (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
    task_type   TEXT    NOT NULL,
    status      TEXT    NOT NULL CHECK (status IN ('success', 'failed', 'skipped', 'info')),
    message     TEXT    NOT NULL,
    created_at  TEXT    NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_task_logs_created ON task_logs (created_at DESC);
CREATE INDEX IF NOT EXISTS idx_task_logs_account ON task_logs (account_id, created_at DESC);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS runs (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
    trigger     TEXT    NOT NULL,
    status      TEXT    NOT NULL,
    started_at  TEXT    NOT NULL,
    finished_at TEXT,
    message     TEXT    NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_runs_started ON runs (started_at DESC);
