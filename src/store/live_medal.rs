//! 粉丝牌当天动作进度：多时段运行与自动补点都以这里为准，避免同日重复点赞/弹幕。

use rusqlite::params;

use crate::error::AppResult;
use crate::store::Store;

/// 单个粉丝牌当天已完成的动作。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MedalProgress {
    pub medal_id: i64,
    pub liked: bool,
    pub danmaku: bool,
}

/// 读取某账号在某自然日（配置时区 `YYYY-MM-DD`）的进度。
pub fn progress_for_day(
    store: &Store,
    account_id: i64,
    day: &str,
) -> AppResult<Vec<MedalProgress>> {
    let day = day.to_string();
    store.with_conn(move |conn| {
        let mut stmt = conn.prepare(
            "SELECT medal_id, liked, danmaku FROM live_medal_progress WHERE account_id = ?1 AND day = ?2",
        )?;
        let rows = stmt.query_map(params![account_id, day], |row| {
            Ok(MedalProgress {
                medal_id: row.get(0)?,
                liked: row.get::<_, i64>(1)? != 0,
                danmaku: row.get::<_, i64>(2)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    })
}

/// 记录某个粉丝牌当天完成的动作；已完成的标记只增不减。
pub fn mark(
    store: &Store,
    account_id: i64,
    day: &str,
    medal_id: u64,
    liked: bool,
    danmaku: bool,
) -> AppResult<()> {
    let day = day.to_string();
    let medal_id = i64::try_from(medal_id).unwrap_or(i64::MAX);
    let now = chrono::Utc::now().to_rfc3339();
    store.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO live_medal_progress (account_id, day, medal_id, liked, danmaku, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account_id, day, medal_id) DO UPDATE SET
               liked = MAX(liked, excluded.liked),
               danmaku = MAX(danmaku, excluded.danmaku),
               updated_at = excluded.updated_at",
            params![account_id, day, medal_id, i64::from(liked), i64::from(danmaku), now],
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilibili::CookieJar;
    use crate::crypto::CryptoKey;

    #[test]
    fn progress_is_scoped_by_day_and_merges_actions() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = CryptoKey::from_bytes(&[31u8; 32]).expect("key");
        let jar = CookieJar::parse_cookie_header("SESSDATA=s; bili_jct=j; DedeUserID=1; buvid3=b");
        let acc = crate::store::account::insert_with_cookie(&store, &key, "进度账号", &jar, None)
            .expect("insert");
        assert!(progress_for_day(&store, acc.id, "2026-12-23")
            .expect("progress")
            .is_empty());

        mark(&store, acc.id, "2026-12-23", 101, true, false).expect("mark liked");
        mark(&store, acc.id, "2026-12-23", 101, false, true).expect("merge danmaku");
        let today = progress_for_day(&store, acc.id, "2026-12-23").expect("progress");
        assert_eq!(
            today,
            vec![MedalProgress {
                medal_id: 101,
                liked: true,
                danmaku: true
            }]
        );
        assert!(progress_for_day(&store, acc.id, "2026-12-24")
            .expect("next day")
            .is_empty());
    }
}
