-- 按 task_type 聚合最新日志：让每个任务行不依赖日志列表窗口，也避免全表扫描
CREATE INDEX IF NOT EXISTS idx_task_logs_task_type ON task_logs (task_type, id DESC);
