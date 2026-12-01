//! 迁移：使用 `PRAGMA user_version` 做版本号，SQL 文件编译期嵌入二进制。
//! 新增迁移时只追加新文件，不要改动已发布的 SQL。

use rusqlite::Connection;

use crate::error::AppResult;

/// 每个元素对应一个版本，索引 0 即版本 1。
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_init.sql"),
    include_str!("../../migrations/0002_account_group.sql"),
];

pub fn current_version(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64
}

/// 幂等：已是最新版时直接返回。
pub fn migrate(conn: &mut Connection) -> AppResult<i64> {
    let mut version = current_version(conn)?;
    while (version as usize) < MIGRATIONS.len() {
        let next = version + 1;
        let sql = MIGRATIONS[version as usize];
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        // PRAGMA 不接受参数绑定，这里拼接的只可能是我们自己算出的整数
        tx.execute_batch(&format!("PRAGMA user_version = {next}"))?;
        tx.commit()?;
        version = next;
        tracing::info!(version = next, "已应用数据库迁移");
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn latest_matches_embedded_files() {
        assert_eq!(latest_version(), 2);
    }

    /// 已有数据必须能平滑升级：先只跑 0001 建库并塞一行，
    /// 再跑完整迁移，旧行的 group 要回落到空串（未分组），且旧字段原样保留。
    #[test]
    fn upgrade_from_v1_keeps_existing_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("legacy.db");
        {
            let conn = rusqlite::Connection::open(&path).expect("open");
            conn.execute_batch(MIGRATIONS[0]).expect("v1 schema");
            conn.execute_batch("PRAGMA user_version = 1")
                .expect("version");
            conn.execute(
                "INSERT INTO accounts (name, uid, cookie_encrypted, enabled, note, created_at, updated_at)
                 VALUES ('老账号', '10086', 'ciphertext-placeholder', 1, '备注', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                [],
            )
            .expect("seed row");
        }

        let store = Store::open(&path).expect("upgrade");
        let (_, version) = store.health().expect("health");
        assert_eq!(version, latest_version());

        store
            .with_conn(|conn| {
                let (name, group): (String, String) = conn.query_row(
                    "SELECT name, \"group\" FROM accounts WHERE uid = '10086'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                assert_eq!(name, "老账号", "升级不能丢已有数据");
                assert_eq!(group, "", "老账号默认未分组");
                Ok(())
            })
            .expect("read legacy row");
    }
}
