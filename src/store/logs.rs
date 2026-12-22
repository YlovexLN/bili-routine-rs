//! 任务日志与运行记录。

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

use crate::error::AppResult;
use crate::store::Store;

/// 一条任务日志。`account_name` 由查询时联表补充。
#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub id: i64,
    pub account_id: Option<i64>,
    pub account_name: Option<String>,
    pub task_type: String,
    pub status: String,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Success,
    Failed,
    Skipped,
    Info,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Success => "success",
            LogLevel::Failed => "failed",
            LogLevel::Skipped => "skipped",
            LogLevel::Info => "info",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "success" => Some(LogLevel::Success),
            "failed" => Some(LogLevel::Failed),
            "skipped" => Some(LogLevel::Skipped),
            "info" => Some(LogLevel::Info),
            _ => None,
        }
    }

    /// 是否代表失败（用于统计运行结果）。
    pub fn is_failure(self) -> bool {
        matches!(self, LogLevel::Failed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunTrigger {
    Manual,
    Schedule,
}

impl RunTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            RunTrigger::Manual => "manual",
            RunTrigger::Schedule => "schedule",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunRecord {
    pub id: i64,
    pub account_id: Option<i64>,
    pub trigger: String,
    pub status: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub message: String,
}

impl RunRecord {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            account_id: row.get("account_id")?,
            trigger: row.get("trigger")?,
            status: row.get("status")?,
            started_at: row.get("started_at")?,
            finished_at: row.get("finished_at")?,
            message: row.get("message")?,
        })
    }

    /// 运行耗时（毫秒）。未结束或时间戳异常（负数）时为 `None`。
    pub fn duration_ms(&self) -> Option<i64> {
        let finished = self.finished_at?;
        let ms = (finished - self.started_at).num_milliseconds();
        (ms >= 0).then_some(ms)
    }
}

/// 写一条任务日志。消息统一脱敏后再落库，长度截断到 1000 字符。
pub fn insert(
    store: &Store,
    account_id: Option<i64>,
    task_type: &str,
    level: LogLevel,
    message: &str,
) -> AppResult<LogEntry> {
    let task_type: String = task_type.chars().take(32).collect();
    let message: String = crate::redact::scrub(message).chars().take(1000).collect();
    let created_at = Utc::now();
    let entry = store.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO task_logs (account_id, task_type, status, message, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![account_id, task_type, level.as_str(), message, created_at],
        )?;
        Ok(LogEntry {
            id: conn.last_insert_rowid(),
            account_id,
            account_name: None,
            task_type,
            status: level.as_str().to_string(),
            message,
            created_at,
        })
    })?;
    Ok(entry)
}

pub fn recent(store: &Store, limit: u32) -> AppResult<Vec<LogEntry>> {
    let limit = limit.clamp(1, 500) as i64;
    store.with_conn(move |conn| {
        let mut stmt = conn.prepare(
            "SELECT l.id, l.account_id, a.name AS account_name, l.task_type, l.status, l.message, l.created_at
             FROM task_logs l LEFT JOIN accounts a ON a.id = l.account_id
             ORDER BY l.id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(LogEntry {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    account_name: row.get(2)?,
                    task_type: row.get(3)?,
                    status: row.get(4)?,
                    message: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// 某账号在 UTC 时间区间 `[day_start, day_end)` 内已成功完成的任务类型集合，
/// 用于“先查后做”的本地缓存。区间由调用方按本地时区日界换算得到。
pub fn completed_today(
    store: &Store,
    account_id: i64,
    day_start: DateTime<Utc>,
    day_end: DateTime<Utc>,
) -> AppResult<Vec<String>> {
    store.with_conn(move |conn| {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT task_type FROM task_logs
             WHERE account_id = ?1 AND status = 'success'
               AND created_at >= ?2 AND created_at < ?3",
        )?;
        let rows = stmt
            .query_map(params![account_id, day_start, day_end], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// 计算 `now` 在指定时区下所在自然日的 UTC 半开区间 `[day_start, day_end)`。
///
/// “今日已完成”必须按配置时区的本地日界统计，而不是 UTC 日界；
/// 否则在本地 00:00–08:00（如 Asia/Shanghai）会查到前一天的记录。
pub fn local_day_bounds(
    tz: chrono_tz::Tz,
    now: DateTime<Utc>,
) -> AppResult<(DateTime<Utc>, DateTime<Utc>)> {
    use chrono::{NaiveTime, TimeZone};
    let today = now.with_timezone(&tz).date_naive();
    let next = today
        .succ_opt()
        .ok_or_else(|| crate::error::AppError::Config("无法计算本地日期".into()))?;
    let day_start = tz
        .from_local_datetime(&today.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| crate::error::AppError::Config("无法计算本地日界".into()))?;
    let day_end = tz
        .from_local_datetime(&next.and_time(NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| crate::error::AppError::Config("无法计算本地日界".into()))?;
    Ok((day_start.with_timezone(&Utc), day_end.with_timezone(&Utc)))
}

pub fn start_run(store: &Store, account_id: i64, trigger: RunTrigger) -> AppResult<i64> {
    store.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO runs (account_id, trigger, status, started_at, message)
             VALUES (?1, ?2, 'running', ?3, '')",
            params![account_id, trigger.as_str(), Utc::now()],
        )?;
        Ok(conn.last_insert_rowid())
    })
}

pub fn finish_run(store: &Store, run_id: i64, status: &str, message: &str) -> AppResult<()> {
    let status: String = status.chars().take(32).collect();
    let message: String = crate::redact::scrub(message).chars().take(500).collect();
    store.with_conn(move |conn| {
        conn.execute(
            "UPDATE runs SET status = ?2, finished_at = ?3, message = ?4 WHERE id = ?1",
            params![run_id, status, Utc::now(), message],
        )?;
        Ok(())
    })
}

pub fn recent_runs(store: &Store, limit: u32) -> AppResult<Vec<RunRecord>> {
    let limit = limit.clamp(1, 200) as i64;
    store.with_conn(move |conn| {
        let mut stmt = conn.prepare(
            "SELECT id, account_id, trigger, status, started_at, finished_at, message
             FROM runs ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit], RunRecord::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn latest_run_for(store: &Store, account_id: i64) -> AppResult<Option<RunRecord>> {
    store.with_conn(move |conn| {
        Ok(conn
            .query_row(
                "SELECT id, account_id, trigger, status, started_at, finished_at, message
                 FROM runs WHERE account_id = ?1 ORDER BY id DESC LIMIT 1",
                params![account_id],
                RunRecord::from_row,
            )
            .optional()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn insert_log_at(store: &Store, account_id: i64, task_type: &'static str, at: DateTime<Utc>) {
        store
            .with_conn(move |conn| {
                conn.execute(
                    "INSERT INTO task_logs (account_id, task_type, status, message, created_at)
                     VALUES (?1, ?2, 'success', '', ?3)",
                    params![account_id, task_type, at],
                )?;
                Ok(())
            })
            .expect("insert log");
    }

    fn record(started_at: DateTime<Utc>, finished_at: Option<DateTime<Utc>>) -> RunRecord {
        RunRecord {
            id: 1,
            account_id: Some(1),
            trigger: "manual".into(),
            status: if finished_at.is_some() {
                "success".into()
            } else {
                "running".into()
            },
            started_at,
            finished_at,
            message: String::new(),
        }
    }

    #[test]
    fn duration_is_finished_minus_started() {
        let start = Utc::now();
        let done = record(start, Some(start + chrono::Duration::milliseconds(2_500)));
        assert_eq!(done.duration_ms(), Some(2_500));
    }

    #[test]
    fn duration_is_none_while_running() {
        assert_eq!(record(Utc::now(), None).duration_ms(), None);
    }

    #[test]
    fn duration_is_none_when_timestamps_go_backwards() {
        let start = Utc::now();
        let backwards = record(start, Some(start - chrono::Duration::seconds(5)));
        assert_eq!(backwards.duration_ms(), None, "负数耗时不对外暴露");
    }

    #[test]
    fn duration_ms_round_trips_through_the_database() {
        let (store, _dir) = Store::open_temp().expect("store");
        // runs.account_id 有外键约束，先建一个账号
        let key = crate::crypto::CryptoKey::from_bytes(&[9u8; 32]).expect("key");
        let jar = crate::bilibili::CookieJar::parse_cookie_header(
            "SESSDATA=s; bili_jct=j; DedeUserID=1; buvid3=b",
        );
        let acc = super::super::account::insert_with_cookie(&store, &key, "耗时", &jar, None)
            .expect("insert");
        let account_id = acc.id;

        let run_id = start_run(&store, account_id, RunTrigger::Manual).expect("start");
        finish_run(&store, run_id, "success", "完成").expect("finish");

        let record = latest_run_for(&store, account_id)
            .expect("query")
            .expect("record exists");
        let ms = record.duration_ms().expect("已结束的运行应有耗时");
        assert!(ms >= 0, "耗时不能为负：{ms}");
        assert!(record.finished_at.is_some());
    }

    #[test]
    fn completed_today_uses_local_day_boundaries() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = crate::crypto::CryptoKey::from_bytes(&[9u8; 32]).expect("key");
        let jar = crate::bilibili::CookieJar::parse_cookie_header(
            "SESSDATA=s; bili_jct=j; DedeUserID=1; buvid3=b",
        );
        let acc = super::super::account::insert_with_cookie(&store, &key, "时区", &jar, None)
            .expect("insert");
        let account_id = acc.id;

        // 本地 2026-12-21（Asia/Shanghai）= UTC 2026-12-20 16:00 ~ 2026-12-21 16:00
        let tz = chrono_tz::Asia::Shanghai;
        let day_start = tz
            .with_ymd_and_hms(2026, 12, 21, 0, 0, 0)
            .single()
            .expect("day start")
            .with_timezone(&Utc);
        let day_end = tz
            .with_ymd_and_hms(2026, 12, 22, 0, 0, 0)
            .single()
            .expect("day end")
            .with_timezone(&Utc);

        // 本地 2026-12-21 00:10（UTC 2026-12-20 16:10）应算当天
        insert_log_at(
            &store,
            account_id,
            "watch",
            Utc.with_ymd_and_hms(2026, 12, 20, 16, 10, 0)
                .single()
                .expect("utc"),
        );
        // 本地 2026-12-20 23:50（UTC 2026-12-20 15:50）属于前一天，不应命中
        insert_log_at(
            &store,
            account_id,
            "share",
            Utc.with_ymd_and_hms(2026, 12, 20, 15, 50, 0)
                .single()
                .expect("utc"),
        );
        // 本地 2026-12-21 23:50（UTC 2026-12-21 15:50）仍算当天
        insert_log_at(
            &store,
            account_id,
            "coin",
            Utc.with_ymd_and_hms(2026, 12, 21, 15, 50, 0)
                .single()
                .expect("utc"),
        );
        // 本地 2026-12-22 00:10（UTC 2026-12-21 16:10）属于下一天，不应命中
        insert_log_at(
            &store,
            account_id,
            "manga_sign",
            Utc.with_ymd_and_hms(2026, 12, 21, 16, 10, 0)
                .single()
                .expect("utc"),
        );

        let mut done = completed_today(&store, account_id, day_start, day_end).expect("query");
        done.sort();
        assert_eq!(done, vec!["coin".to_string(), "watch".to_string()]);
    }
}
