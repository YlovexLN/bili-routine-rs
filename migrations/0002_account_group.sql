-- 账号分组：空字符串表示未分组。
-- 用 ALTER TABLE 而不是重建表，保证已有数据与索引不受影响。
ALTER TABLE accounts ADD COLUMN "group" TEXT NOT NULL DEFAULT '';

CREATE INDEX IF NOT EXISTS idx_accounts_group ON accounts ("group");
