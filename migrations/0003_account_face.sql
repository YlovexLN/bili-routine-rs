-- 账号头像：存 B 站返回的头像地址（https），空字符串表示尚未获取。
-- 用 ALTER TABLE 追加列，已有数据默认空串，不影响既有记录与索引。
ALTER TABLE accounts ADD COLUMN face TEXT NOT NULL DEFAULT '';
