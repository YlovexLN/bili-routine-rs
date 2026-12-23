-- 粉丝牌当天动作进度：同一账号同一自然日每个勋章只做一次点赞/弹幕。
-- 主键保证多时段运行与自动补点共用同一份进度，跨天后自然重新开始。
CREATE TABLE live_medal_progress (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    medal_id INTEGER NOT NULL,
    liked INTEGER NOT NULL DEFAULT 0,
    danmaku INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (account_id, day, medal_id)
);
