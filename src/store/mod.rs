//! SQLite 持久化。单文件数据库 + 小连接池：任务线程与 Web 线程共用同一个 [`Store`]。
//!
//! 所有 SQL 都是常量 + 参数绑定，不接受拼接进来的用户输入。

pub mod account;
pub mod live_medal;
pub mod logs;
pub mod migrations;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use scheduled_thread_pool::ScheduledThreadPool;

use crate::error::{AppError, AppResult};

pub use account::{Account, AccountPatch, AccountStatus};
pub use logs::{LogEntry, LogLevel, RunRecord, RunTrigger};

/// `rusqlite` 的连接是同步 API，这里用一个小的调度线程池承载，
/// 避免在 tokio worker 上做阻塞 IO。
pub struct Store {
    path: PathBuf,
    pool: Arc<ScheduledThreadPool>,
    max_connections: usize,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> AppResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| AppError::Storage(format!("创建数据目录失败：{e}")))?;
            }
        }
        let store = Self {
            path,
            pool: Arc::new(ScheduledThreadPool::new(2)),
            max_connections: 4,
        };
        store.with_conn(migrations::migrate)?;
        Ok(store)
    }

    /// 仅供测试：独立的临时文件库，行为与生产一致。
    #[cfg(test)]
    pub fn open_temp() -> AppResult<(Self, tempfile::TempDir)> {
        let dir =
            tempfile::tempdir().map_err(|e| AppError::Storage(format!("创建临时目录失败：{e}")))?;
        let store = Self::open(dir.path().join("bili.db"))?;
        Ok((store, dir))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn max_connections(&self) -> usize {
        self.max_connections
    }

    /// 在调度线程池里同步执行一段数据库操作并等待结果。
    pub fn with_conn<T, F>(&self, f: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
    {
        let path = self.path.clone();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.pool.execute(move || {
            let result = (|| {
                let mut conn = open_connection(&path, false)?;
                f(&mut conn)
            })();
            // 接收端可能已经超时离开，忽略发送失败
            let _ = tx.send(result);
        });
        rx.recv_timeout(Duration::from_secs(30))
            .map_err(|_| AppError::Storage("数据库操作超时".into()))?
    }

    /// 健康检查：`SELECT 1` + 迁移版本。
    pub fn health(&self) -> AppResult<(i64, i64)> {
        self.with_conn(|conn| {
            let one: i64 = conn.query_row("SELECT 1", [], |row| row.get(0))?;
            let version: i64 = migrations::current_version(conn)?;
            Ok((one, version))
        })
    }
}

fn open_connection(path: &Path, read_only: bool) -> AppResult<Connection> {
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI
    };
    let conn = Connection::open_with_flags(path, flags)
        .map_err(|e| AppError::Storage(format!("打开数据库失败：{e}")))?;
    conn.busy_timeout(Duration::from_secs(10))
        .map_err(|e| AppError::Storage(format!("设置 busy_timeout 失败：{e}")))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;",
    )
    .map_err(|e| AppError::Storage(format!("初始化 PRAGMA 失败：{e}")))?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_and_are_idempotent() {
        let (store, _dir) = Store::open_temp().expect("open");
        let (one, version) = store.health().expect("health");
        assert_eq!(one, 1);
        assert!(version >= 1);
        // 再跑一次迁移不应报错
        store.with_conn(migrations::migrate).expect("re-migrate");
    }

    #[test]
    fn opens_file_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested/bili.db");
        let store = Store::open(&path).expect("open");
        assert!(path.exists());
        assert_eq!(store.path(), path.as_path());
    }
}
