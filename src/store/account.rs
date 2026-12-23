//! 账号 CRUD。Cookie 以 AEAD 密文落库，读出时由调用方显式解密。

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::bilibili::CookieJar;
use crate::crypto::CryptoKey;
use crate::error::{AppError, AppResult, Secret};
use crate::store::Store;

/// 最近一次运行的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    Success,
    Partial,
    Failed,
    /// Cookie 失效，需要重新扫码
    Relogin,
}

impl AccountStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountStatus::Success => "success",
            AccountStatus::Partial => "partial",
            AccountStatus::Failed => "failed",
            AccountStatus::Relogin => "relogin",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "success" => Some(AccountStatus::Success),
            "partial" => Some(AccountStatus::Partial),
            "failed" => Some(AccountStatus::Failed),
            "relogin" => Some(AccountStatus::Relogin),
            _ => None,
        }
    }
}

/// 对外暴露的账号视图：**不含** Cookie 字段。
#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub uid: String,
    /// 头像地址（https）。空串表示尚未获取，前端回退到首字母头像。
    pub face: String,
    /// 账号分组名；空串表示未分组。
    pub group: String,
    pub enabled: bool,
    pub note: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_status: Option<AccountStatus>,
    pub last_message: Option<String>,
    /// AEAD 密文。被 `skip_serializing` 挡住，不会出现在任何 API 响应里；
    /// 只在内部解密时读取。
    #[serde(skip_serializing)]
    pub(crate) cookie_encrypted: String,
}

impl Account {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let last_status: Option<String> = row.get("last_status")?;
        Ok(Self {
            id: row.get("id")?,
            name: row.get("name")?,
            uid: row.get("uid")?,
            face: row.get("face")?,
            group: row.get("group")?,
            enabled: row.get::<_, i64>("enabled")? != 0,
            note: row.get("note")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            last_run_at: row.get("last_run_at")?,
            last_status: last_status.as_deref().and_then(AccountStatus::from_str_opt),
            last_message: row.get("last_message")?,
            cookie_encrypted: row.get("cookie_encrypted")?,
        })
    }
}

/// 局部更新；`None` 表示不改。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AccountPatch {
    pub name: Option<String>,
    pub enabled: Option<bool>,
    pub note: Option<String>,
    /// 传空字符串表示清空备注
    pub cookie: Option<String>,
    /// 账号分组；传空字符串表示移出分组
    pub group: Option<String>,
}

const SELECT_COLUMNS: &str = "id, name, uid, face, \"group\", enabled, note, created_at, updated_at, last_run_at, last_status, last_message, cookie_encrypted";

pub fn list(store: &Store) -> AppResult<Vec<Account>> {
    store.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLUMNS} FROM accounts ORDER BY id ASC"
        ))?;
        let rows = stmt
            .query_map([], Account::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn get(store: &Store, id: i64) -> AppResult<Option<Account>> {
    store.with_conn(move |conn| get_conn(conn, id))
}

pub(super) fn get_conn(conn: &Connection, id: i64) -> AppResult<Option<Account>> {
    Ok(conn
        .query_row(
            &format!("SELECT {SELECT_COLUMNS} FROM accounts WHERE id = ?1"),
            params![id],
            Account::from_row,
        )
        .optional()?)
}

pub fn enabled(store: &Store) -> AppResult<Vec<Account>> {
    store.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SELECT_COLUMNS} FROM accounts WHERE enabled = 1 ORDER BY id ASC"
        ))?;
        let rows = stmt
            .query_map([], Account::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

/// 解密后的完整凭据，只在任务执行与运行期使用。
pub struct AccountSecrets {
    pub account: Account,
    pub cookie: CookieJar,
}

/// 插入或更新（按 uid 去重）。返回账号视图与是否新建。
///
/// `group` 为 `None` 时，已存在的账号保留原分组、新账号落到未分组；
/// 为 `Some` 时统一写进去（空串即移出分组）。
pub fn upsert_login(
    store: &Store,
    key: &CryptoKey,
    site: &crate::bilibili::model::NavUserInfo,
    cookie: &CookieJar,
    group: Option<&str>,
) -> AppResult<(Account, bool)> {
    let name = sanitize_name(&site.uname);
    let uid = site.mid.to_string();
    let face = sanitize_face(&site.face);
    let group = group.map(sanitize_group);
    let now = Utc::now();
    let encrypted = key.encrypt_str(&cookie_json(cookie)?)?;

    let account = store.with_conn(move |conn| {
        let existing: Option<(i64, String, String)> = conn
            .query_row(
                "SELECT id, COALESCE(NULLIF(name, ''), ?2), \"group\" FROM accounts WHERE uid = ?1",
                params![uid, name],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;

        if let Some((id, current_name, current_group)) = existing {
            // 未显式指定分组时不动已有分组，避免重新扫码把用户的分组冲掉
            let next_group = group.clone().unwrap_or(current_group);
            conn.execute(
                "UPDATE accounts SET cookie_encrypted = ?2, name = ?3, \"group\" = ?4, updated_at = ?5, \
                        face = CASE WHEN ?6 = '' THEN face ELSE ?6 END \
                 WHERE id = ?1",
                params![id, encrypted, current_name, next_group, now, face],
            )?;
            let account = get_conn(conn, id)?
                .ok_or_else(|| AppError::Storage("账号在更新后消失".into()))?;
            Ok((account, false))
        } else {
            conn.execute(
                "INSERT INTO accounts (name, uid, face, \"group\", cookie_encrypted, enabled, note, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, '', ?6, ?6)",
                params![name, uid, face, group.unwrap_or_default(), encrypted, now],
            )?;
            let id = conn.last_insert_rowid();
            let account = get_conn(conn, id)?
                .ok_or_else(|| AppError::Storage("账号在插入后消失".into()))?;
            Ok((account, true))
        }
    })?;
    Ok(account)
}

pub fn insert_with_cookie(
    store: &Store,
    key: &CryptoKey,
    name: &str,
    cookie: &CookieJar,
    group: Option<&str>,
) -> AppResult<Account> {
    let name = sanitize_name(name);
    let group = group.map(sanitize_group).unwrap_or_default();
    let uid = cookie.dede_user_id.trim().to_string();
    let now = Utc::now();
    let encrypted = key.encrypt_str(&cookie_json(cookie)?)?;
    store.with_conn(move |conn| {
        conn.execute(
            "INSERT INTO accounts (name, uid, \"group\", cookie_encrypted, enabled, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, '', ?5, ?5)",
            params![name, uid, group, encrypted, now],
        )?;
        let id = conn.last_insert_rowid();
        get_conn(conn, id)?.ok_or_else(|| AppError::Storage("账号在插入后消失".into()))
    })
}

pub fn delete(store: &Store, id: i64) -> AppResult<bool> {
    store.with_conn(move |conn| {
        let affected = conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    })
}

pub fn update(store: &Store, id: i64, patch: AccountPatch, key: &CryptoKey) -> AppResult<Account> {
    let name = patch.name.as_deref().map(sanitize_name);
    let note = patch
        .note
        .map(|n| n.trim().chars().take(200).collect::<String>());
    let group = patch.group.as_deref().map(sanitize_group);
    let enabled = patch.enabled.map(i64::from);
    let now = Utc::now();
    let encrypted = match patch.cookie.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => {
            return Err(AppError::BadRequest("Cookie 不能为空".into()))
        }
        Some(raw) => {
            let jar = CookieJar::parse_cookie_header(raw);
            // 先校验能组成请求头，避免把残缺 Cookie 存进库
            jar.header_value()?;
            Some(key.encrypt_str(&cookie_json(&jar)?)?)
        }
    };

    store.with_conn(move |conn| {
        let affected = conn.execute(
            "UPDATE accounts SET
                name = COALESCE(?2, name),
                note = COALESCE(?3, note),
                enabled = COALESCE(?4, enabled),
                cookie_encrypted = COALESCE(?5, cookie_encrypted),
                \"group\" = COALESCE(?6, \"group\"),
                updated_at = ?7
             WHERE id = ?1",
            params![id, name, note, enabled, encrypted, group, now],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound("账号不存在".into()));
        }
        get_conn(conn, id)?.ok_or_else(|| AppError::Storage("账号在更新后消失".into()))
    })
}

pub fn set_enabled(store: &Store, id: i64, enabled: bool) -> AppResult<()> {
    store.with_conn(move |conn| {
        let affected = conn.execute(
            "UPDATE accounts SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, i64::from(enabled), Utc::now()],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound("账号不存在".into()));
        }
        Ok(())
    })
}

/// 用新 Cookie 覆盖账号的加密凭据（仅内部流程，例如刷新设备指纹）。
pub fn save_cookie(store: &Store, id: i64, key: &CryptoKey, cookie: &CookieJar) -> AppResult<()> {
    let encrypted = key.encrypt_str(&cookie_json(cookie)?)?;
    let now = Utc::now();
    store.with_conn(move |conn| {
        let affected = conn.execute(
            "UPDATE accounts SET cookie_encrypted = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, encrypted, now],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound("账号不存在".into()));
        }
        Ok(())
    })
}
pub fn record_run(store: &Store, id: i64, status: AccountStatus, message: &str) -> AppResult<()> {
    let message = crate::redact::scrub(message);
    let message: String = message.chars().take(500).collect();
    let now = Utc::now();
    store.with_conn(move |conn| {
        conn.execute(
            "UPDATE accounts SET last_run_at = ?2, last_status = ?3, last_message = ?4, updated_at = ?2
             WHERE id = ?1",
            params![id, now, status.as_str(), message],
        )?;
        Ok(())
    })
}

/// 读取并解密 Cookie（密文已随账号一起读出，不需要再查库）。
pub fn load_cookie(_store: &Store, key: &CryptoKey, account: &Account) -> AppResult<CookieJar> {
    let json = key.decrypt_str(&account.cookie_encrypted)?;
    let stored: StoredCookie =
        serde_json::from_str(&json).map_err(|_| AppError::Crypto("Cookie 内容已损坏".into()))?;
    Ok(CookieJar::from(stored))
}

pub fn load_secrets(store: &Store, key: &CryptoKey, id: i64) -> AppResult<AccountSecrets> {
    let account = get(store, id)?.ok_or_else(|| AppError::NotFound("账号不存在".into()))?;
    let cookie = load_cookie(store, key, &account)?;
    Ok(AccountSecrets { account, cookie })
}

/// Cookie 的落库表示。只用于加密前的序列化与解密后的反序列化，
/// 其 `Debug` 也不会被打印（外层是密文）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StoredCookie {
    #[serde(default)]
    sessdata: String,
    #[serde(default)]
    bili_jct: String,
    #[serde(default)]
    dede_user_id: String,
    #[serde(default)]
    dede_user_id_ckmd5: String,
    #[serde(default)]
    buvid3: String,
    #[serde(default)]
    buvid4: String,
    #[serde(default)]
    refresh_token: String,
}

impl From<&CookieJar> for StoredCookie {
    fn from(jar: &CookieJar) -> Self {
        Self {
            sessdata: jar.sessdata.expose().to_string(),
            bili_jct: jar.bili_jct.expose().to_string(),
            dede_user_id: jar.dede_user_id.clone(),
            dede_user_id_ckmd5: jar.dede_user_id_ckmd5.expose().to_string(),
            buvid3: jar.buvid3.expose().to_string(),
            buvid4: jar.buvid4.expose().to_string(),
            refresh_token: jar.refresh_token.expose().to_string(),
        }
    }
}

impl From<StoredCookie> for CookieJar {
    fn from(stored: StoredCookie) -> Self {
        CookieJar {
            sessdata: Secret::new(stored.sessdata),
            bili_jct: Secret::new(stored.bili_jct),
            dede_user_id: stored.dede_user_id,
            dede_user_id_ckmd5: Secret::new(stored.dede_user_id_ckmd5),
            buvid3: Secret::new(stored.buvid3),
            buvid4: Secret::new(stored.buvid4),
            refresh_token: Secret::new(stored.refresh_token),
        }
    }
}

fn cookie_json(cookie: &CookieJar) -> AppResult<String> {
    let stored = StoredCookie::from(cookie);
    serde_json::to_string(&stored).map_err(|e| AppError::Crypto(format!("序列化 Cookie 失败：{e}")))
}

pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "未命名账号".to_string()
    } else {
        cleaned
    }
}

/// 分组名的最大长度（字符数，不是字节）。
pub const MAX_GROUP_LEN: usize = 32;

/// 清洗用户输入的分组名：去掉控制字符、截断到 [`MAX_GROUP_LEN`]。
/// 空串表示未分组，这里不做「未分组」之类的占位替换——空就是空。
pub fn sanitize_group(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_GROUP_LEN)
        .collect()
}

/// 清洗头像地址：只接受 http(s) 且限制长度；http 与协议相对地址统一升级为 https，空串表示不展示。
pub fn sanitize_face(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let normalized = if let Some(rest) = cleaned.strip_prefix("http://") {
        format!("https://{rest}")
    } else if let Some(rest) = cleaned.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        cleaned
    };
    if normalized.starts_with("https://") && normalized.chars().count() <= 512 {
        normalized
    } else {
        String::new()
    }
}

/// 头像回填/运行期刷新：清洗后为空或与现值相同就不写库，避免无意义更新。
pub fn set_face(store: &Store, id: i64, raw: &str) -> AppResult<()> {
    let face = sanitize_face(raw);
    if face.is_empty() {
        return Ok(());
    }
    store.with_conn(move |conn| {
        conn.execute(
            "UPDATE accounts SET face = ?2 WHERE id = ?1 AND face <> ?2",
            params![id, face],
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilibili::model::NavUserInfo;

    fn key() -> CryptoKey {
        CryptoKey::from_bytes(&[3u8; 32]).expect("key")
    }

    fn jar() -> CookieJar {
        CookieJar::parse_cookie_header("SESSDATA=seed; bili_jct=jct; DedeUserID=42; buvid3=b3")
    }

    fn nav(mid: u64, uname: &str) -> NavUserInfo {
        NavUserInfo {
            is_login: true,
            mid,
            uname: uname.to_string(),
            face: String::new(),
            vip_status: 0,
            money: 7.0,
            level_info: crate::bilibili::model::LevelInfo { current_level: 3 },
        }
    }

    #[test]
    fn upsert_is_idempotent_by_uid() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let (a, created) =
            upsert_login(&store, &key, &nav(42, "测试用户"), &jar(), None).expect("insert");
        assert!(created);
        let (b, created_again) =
            upsert_login(&store, &key, &nav(42, "改名后"), &jar(), None).expect("update");
        assert!(!created_again);
        assert_eq!(a.id, b.id);
        // 已有账号保留用户自定义名字
        assert_eq!(b.name, "测试用户");
        assert_eq!(list(&store).expect("list").len(), 1);
    }

    #[test]
    fn upsert_keeps_group_unless_explicitly_given() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let jar =
            CookieJar::parse_cookie_header("SESSDATA=seed; bili_jct=jct; DedeUserID=7; buvid3=b3");
        let (created, _) =
            upsert_login(&store, &key, &nav(7, "分组账号"), &jar, Some("主号")).expect("insert");
        assert_eq!(created.group, "主号");

        // 不传分组：保留原分组
        let (kept, _) = upsert_login(&store, &key, &nav(7, "分组账号"), &jar, None).expect("keep");
        assert_eq!(kept.group, "主号");

        // 显式传空串：移出分组
        let (cleared, _) =
            upsert_login(&store, &key, &nav(7, "分组账号"), &jar, Some("")).expect("clear");
        assert_eq!(cleared.group, "");

        // 显式传新分组：覆盖
        let (moved, _) =
            upsert_login(&store, &key, &nav(7, "分组账号"), &jar, Some("小号")).expect("move");
        assert_eq!(moved.group, "小号");
    }

    #[test]
    fn cookie_is_encrypted_at_rest() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let account = insert_with_cookie(&store, &key, "acc", &jar(), None).expect("insert");
        let account_id = account.id;
        let raw: String = store
            .with_conn(move |conn| {
                Ok(conn.query_row(
                    "SELECT cookie_encrypted FROM accounts WHERE id = ?1",
                    params![account_id],
                    |row| row.get(0),
                )?)
            })
            .expect("raw");
        assert!(!raw.contains("SESSDATA"));
        assert!(!raw.contains("seed"));
        let loaded = load_cookie(&store, &key, &account).expect("load");
        assert_eq!(loaded.sessdata.expose(), "seed");
    }

    #[test]
    fn delete_and_update_work() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let account =
            insert_with_cookie(&store, &key, "a", &jar(), Some("默认组")).expect("insert");
        let updated = update(
            &store,
            account.id,
            AccountPatch {
                name: Some("  新名字  ".into()),
                enabled: Some(false),
                group: Some("  新组  ".into()),
                ..Default::default()
            },
            &key,
        )
        .expect("update");
        assert_eq!(updated.name, "新名字");
        assert_eq!(updated.group, "新组");
        assert!(!updated.enabled);
        assert!(delete(&store, account.id).expect("delete"));
        assert!(!delete(&store, account.id).expect("delete again"));
        assert!(enabled(&store).expect("enabled").is_empty());
    }

    #[test]
    fn patch_without_group_leaves_group_untouched() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let account =
            insert_with_cookie(&store, &key, "a", &jar(), Some("保留组")).expect("insert");
        let patched = update(
            &store,
            account.id,
            AccountPatch {
                note: Some("只改备注".into()),
                ..Default::default()
            },
            &key,
        )
        .expect("update");
        assert_eq!(patched.group, "保留组");

        // 显式空串 = 移出分组
        let cleared = update(
            &store,
            account.id,
            AccountPatch {
                group: Some(String::new()),
                ..Default::default()
            },
            &key,
        )
        .expect("update");
        assert_eq!(cleared.group, "");
    }

    #[test]
    fn empty_name_falls_back() {
        assert_eq!(sanitize_name("   "), "未命名账号");
        assert_eq!(sanitize_name("a\nb"), "ab");
    }

    #[test]
    fn group_is_sanitized_and_capped() {
        assert_eq!(sanitize_group("  hello  "), "hello");
        assert_eq!(sanitize_group("a\tb\nc"), "abc");
        assert_eq!(sanitize_group("   "), "");
        let long = "组".repeat(MAX_GROUP_LEN + 10);
        assert_eq!(sanitize_group(&long).chars().count(), MAX_GROUP_LEN);
        // 中文按字符截断，不会切出半个字符的乱码
        assert_eq!(sanitize_group(&"组".repeat(5)), "组组组组组");
    }

    #[test]
    fn face_is_sanitized() {
        assert_eq!(
            sanitize_face("  https://i0.hdslb.com/a.jpg \n"),
            "https://i0.hdslb.com/a.jpg"
        );
        // http 与协议相对地址统一升级为 https
        assert_eq!(
            sanitize_face("http://i0.hdslb.com/a.jpg"),
            "https://i0.hdslb.com/a.jpg"
        );
        assert_eq!(
            sanitize_face("//i0.hdslb.com/a.jpg"),
            "https://i0.hdslb.com/a.jpg"
        );
        // 非 http(s) 协议与超长地址一律丢弃，前端回退首字母
        assert_eq!(sanitize_face("javascript:alert(1)"), "");
        assert_eq!(sanitize_face("file:///etc/passwd"), "");
        assert_eq!(sanitize_face(""), "");
        let long = format!("https://i0.hdslb.com/{}", "a".repeat(600));
        assert_eq!(sanitize_face(&long), "");
    }

    #[test]
    fn upsert_login_stores_face_and_keeps_old_when_nav_has_none() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let mut info = nav(42, "头像账号");
        info.face = "https://i0.hdslb.com/bfs/face/42.jpg".into();
        let (created, is_new) = upsert_login(&store, &key, &info, &jar(), None).expect("insert");
        assert!(is_new);
        assert_eq!(created.face, "https://i0.hdslb.com/bfs/face/42.jpg");

        // 重新扫码时 nav 没带头像：不能把已有头像清掉
        let (kept, _) =
            upsert_login(&store, &key, &nav(42, "头像账号"), &jar(), None).expect("update");
        assert_eq!(kept.face, "https://i0.hdslb.com/bfs/face/42.jpg");
    }

    #[test]
    fn set_face_updates_only_when_changed() {
        let (store, _dir) = Store::open_temp().expect("store");
        let key = key();
        let account = insert_with_cookie(&store, &key, "a", &jar(), None).expect("insert");
        assert_eq!(account.face, "");
        set_face(&store, account.id, "https://i0.hdslb.com/bfs/face/a.jpg").expect("set");
        let got = get(&store, account.id).expect("get").expect("account");
        assert_eq!(got.face, "https://i0.hdslb.com/bfs/face/a.jpg");
        // 非法地址不覆盖已有头像
        set_face(&store, account.id, "javascript:alert(1)").expect("ignore");
        let got = get(&store, account.id).expect("get").expect("account");
        assert_eq!(got.face, "https://i0.hdslb.com/bfs/face/a.jpg");
    }
}
