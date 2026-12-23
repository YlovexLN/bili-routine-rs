//! `/api/accounts*`：账号增删改查、批量导入与手动运行。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

use crate::bilibili::CookieJar;
use crate::error::{AppError, AppResult};
use crate::store::RunTrigger;
use crate::store::{account, logs, AccountPatch};
use crate::tasks::RunScope;
use crate::web::api::{ok, ApiOk};
use crate::web::AppState;

/// 批量导入的条目上限。每一条都要打一次真实接口校验 Cookie，
/// 条数越多越容易触发风控，所以宁可让用户分批提交。
pub const MAX_IMPORT_BATCH: usize = 50;

/// 批量导入时相邻两条之间的随机延迟区间（毫秒）。
pub const IMPORT_DELAY_MIN_MS: u64 = 1_000;
pub const IMPORT_DELAY_MAX_MS: u64 = 2_000;

#[derive(Debug, Deserialize)]
pub struct CreateAccountRequest {
    /// 用户粘贴的 Cookie 字符串（`a=b; c=d`）。与 `qrcode_key` 至少给一个。
    pub cookie: Option<String>,
    /// 扫码后由前端带回的一次性 key（服务端内存中校验并消费）。
    pub qrcode_key: Option<String>,
    pub name: Option<String>,
    /// 账号分组，可省略（省略 = 未分组 / 保持已有分组）。
    pub group: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RunRequest {
    #[serde(default)]
    pub all: bool,
    /// 只运行某个任务（任务页卡片 id）；省略表示整轮。
    #[serde(default)]
    pub task: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ImportItem {
    pub name: Option<String>,
    pub cookie: String,
    pub group: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ImportRequest {
    pub accounts: Vec<ImportItem>,
}

/// 一条导入失败的原因。`reason` 只取自 [`AppError`] 的安全文案
/// （上游错误码 / 校验提示），**绝不回显提交的 Cookie**。
#[derive(Debug, Serialize)]
pub struct ImportFailure {
    /// 请求体 `accounts` 数组里的下标，从 0 开始。
    pub index: usize,
    /// 用户提交的名字（已清洗）；没填则为空串。
    pub name: String,
    /// 稳定错误码，前端可据此分类展示，不要匹配中文文案。
    pub code: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    /// 成功处理（新建 + 更新已有）的账号数。
    pub imported: usize,
    /// 其中新建了几个。
    pub created: usize,
    pub failed: Vec<ImportFailure>,
}

/// 启动时的头像回填：给 `face` 为空的老账号用公开的 card 接口拉一次头像。
/// 尽力而为，单个失败只记日志，不影响服务与任务。
pub async fn backfill_faces(state: AppState) {
    let accounts = match account::list(&state.store) {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(%err, "读取账号列表失败，跳过头像回填");
            return;
        }
    };
    let mut filled = 0usize;
    for acc in accounts {
        if !acc.face.is_empty() {
            continue;
        }
        let Ok(mid) = acc.uid.parse::<u64>() else {
            continue;
        };
        if mid == 0 {
            continue;
        }
        match state.client.user_face(mid).await {
            Ok(raw) => {
                let cleaned = account::sanitize_face(&raw);
                if !cleaned.is_empty() {
                    match account::set_face(&state.store, acc.id, &cleaned) {
                        Ok(()) => filled += 1,
                        Err(err) => tracing::warn!(account_id = acc.id, %err, "写入头像失败"),
                    }
                }
            }
            Err(err) => tracing::debug!(account_id = acc.id, %err, "回填头像失败"),
        }
        // 公开接口也要控制节奏，别一次刷太多请求
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    if filled > 0 {
        tracing::info!(filled, "已回填账号头像");
    }
}

/// `GET /api/accounts`
pub async fn list(State(state): State<AppState>) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let accounts = account::list(&state.store)?;
    Ok(ok(serde_json::json!({ "accounts": accounts })))
}

/// `POST /api/accounts` —— 用 Cookie 或扫码结果添加账号。
pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<CreateAccountRequest>,
) -> AppResult<(StatusCode, Json<ApiOk<serde_json::Value>>)> {
    let mut cookie = match (body.cookie.as_deref(), body.qrcode_key.as_deref()) {
        (_, Some(key)) => {
            let pending = state
                .login
                .take_confirmed(key)?
                .ok_or_else(|| AppError::BadRequest("扫码结果不存在或已过期，请重新扫码".into()))?;
            pending.cookie
        }
        (Some(raw), None) => {
            let jar = CookieJar::parse_cookie_header(raw);
            jar.header_value()?;
            jar
        }
        (None, None) => {
            return Err(AppError::BadRequest(
                "请提供 cookie 或先完成扫码登录".into(),
            ))
        }
    };

    if let Err(err) = state.client.ensure_fingerprint(&mut cookie).await {
        tracing::warn!(error = %err, "获取设备指纹失败，将在任务运行时重试");
    }

    // 用 nav 校验 Cookie 并拿到昵称；失败则不落库
    let nav = state.client.require_login(&cookie).await?;
    let (mut account, created) = account::upsert_login(
        &state.store,
        &state.crypto,
        &nav,
        &cookie,
        body.group.as_deref(),
    )?;
    // 若用户显式填写了备注名（非空），以用户指定的名字覆盖
    if let Some(custom_name) = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        account = account::update(
            &state.store,
            account.id,
            AccountPatch {
                name: Some(custom_name.to_string()),
                ..Default::default()
            },
            &state.crypto,
        )?;
    }
    logs::insert(
        &state.store,
        Some(account.id),
        "account",
        logs::LogLevel::Info,
        "账号已保存",
    )?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((
        status,
        ok(serde_json::json!({ "account": account, "created": created })),
    ))
}

/// `GET /api/accounts/:id/medals` —— 该账号已有粉丝牌对应的主播，供粉丝牌名单选择。
///
/// 只返回选择器需要的公开字段；Cookie 只在服务端解密使用，绝不回传。
pub async fn medals(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let secrets = account::load_secrets(&state.store, &state.crypto, id)?;
    let items = state.client.all_medals(&secrets.cookie).await?;
    // 按主播 UID 去重；同一主播若出现多条，保留先出现的一条。
    let mut by_uid: BTreeMap<u64, MedalAnchor> = BTreeMap::new();
    for medal in items {
        if medal.target_id == 0 {
            continue;
        }
        let name = medal.anchor_name().trim();
        let name = if name.is_empty() {
            format!("UID {}", medal.target_id)
        } else {
            name.to_string()
        };
        by_uid
            .entry(medal.target_id)
            .or_insert_with(|| MedalAnchor {
                uid: medal.target_id.to_string(),
                name,
                level: medal.level,
                roomid: medal.roomid,
                is_lighted: medal.lit(),
            });
    }
    Ok(ok(serde_json::json!({
        "medals": by_uid.into_values().collect::<Vec<_>>()
    })))
}

/// 粉丝牌名单选择器中的主播条目。
#[derive(Debug, Serialize)]
pub struct MedalAnchor {
    /// 主播 UID（字符串，与前端账号 UID 类型一致）
    pub uid: String,
    /// 主播昵称；上游缺失时回退为 "UID xxxx"
    pub name: String,
    pub level: i64,
    pub roomid: u64,
    pub is_lighted: bool,
}

/// `POST /api/accounts/import` —— 批量导入。
///
/// * 最多 [`MAX_IMPORT_BATCH`] 条，超出直接 400（不静默截断）。
/// * 逐条独立处理：某条 Cookie 失效只记进 `failed`，不打断其余条目。
/// * 相邻两条之间随机 sleep [`IMPORT_DELAY_MIN_MS`]..=[`IMPORT_DELAY_MAX_MS`] 毫秒。
/// * 响应与日志里都不出现 Cookie（错误只取 `AppError` 的安全文案）。
pub async fn import(
    State(state): State<AppState>,
    Json(body): Json<ImportRequest>,
) -> AppResult<Json<ApiOk<ImportResult>>> {
    if body.accounts.is_empty() {
        return Err(AppError::BadRequest("请至少提供一条账号".into()));
    }
    if body.accounts.len() > MAX_IMPORT_BATCH {
        return Err(AppError::BadRequest(format!(
            "一次最多导入 {MAX_IMPORT_BATCH} 条，当前 {} 条",
            body.accounts.len()
        )));
    }

    let total = body.accounts.len();
    let mut result = ImportResult {
        imported: 0,
        created: 0,
        failed: Vec::new(),
    };

    for (index, item) in body.accounts.into_iter().enumerate() {
        // 条目之间加随机延迟，避免短时间内对 B 站连发几十次 nav 请求
        if index > 0 {
            sleep_between_imports().await;
        }
        // 失败时回显的名字用用户提交的那个（清洗过），方便前端定位是哪一行
        let submitted_name = item.name.as_deref().map(echo_name).unwrap_or_default();
        match import_one(&state, item).await {
            Ok(created) => {
                result.imported += 1;
                result.created += usize::from(created);
            }
            Err((code, reason)) => result.failed.push(ImportFailure {
                index,
                name: submitted_name,
                code,
                reason,
            }),
        }
    }

    logs::insert(
        &state.store,
        None,
        "account",
        logs::LogLevel::Info,
        &format!(
            "批量导入：成功 {} / {} 条，失败 {} 条",
            result.imported,
            total,
            result.failed.len()
        ),
    )?;
    Ok(ok(result))
}

/// 导入一条。成功返回 `Ok(is_new)`；失败返回 `(code, 安全文案)`。
async fn import_one(state: &AppState, item: ImportItem) -> Result<bool, (String, String)> {
    let mut jar = CookieJar::parse_cookie_header(&item.cookie);
    if let Err(err) = state.client.ensure_fingerprint(&mut jar).await {
        tracing::warn!(error = %err, "获取设备指纹失败，导入后将在任务运行时重试");
    }
    // header_value() 的报错文案只提字段名，不含值
    jar.header_value()
        .map_err(|err| (err.code().to_string(), err.to_string()))?;

    let nav = state
        .client
        .require_login(&jar)
        .await
        .map_err(|err| (err.code().to_string(), err.to_string()))?;

    let (account, created) = account::upsert_login(
        &state.store,
        &state.crypto,
        &nav,
        &jar,
        item.group.as_deref(),
    )
    .map_err(|err| (err.code().to_string(), err.to_string()))?;
    if let Some(custom_name) = item
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = account::update(
            &state.store,
            account.id,
            AccountPatch {
                name: Some(custom_name.to_string()),
                ..Default::default()
            },
            &state.crypto,
        )
        .map_err(|err| (err.code().to_string(), err.to_string()))?;
    }

    let _ = logs::insert(
        &state.store,
        Some(account.id),
        "account",
        logs::LogLevel::Info,
        "批量导入成功",
    );
    Ok(created)
}

/// 回显用的名字：去控制字符、截到账号名的长度上限，但不做「未命名账号」替换。
fn echo_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(64)
        .collect()
}

fn sleep_between_imports() -> impl std::future::Future<Output = ()> {
    use rand::Rng;
    let ms = rand::thread_rng().gen_range(IMPORT_DELAY_MIN_MS..=IMPORT_DELAY_MAX_MS);
    tokio::time::sleep(Duration::from_millis(ms))
}

/// `PATCH /api/accounts/:id` —— 改名 / 改分组 / 启用禁用 / 更新 Cookie。
pub async fn patch(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(patch): Json<AccountPatch>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let updated = account::update(&state.store, id, patch, &state.crypto)?;
    Ok(ok(serde_json::json!({ "account": updated })))
}

/// `DELETE /api/accounts/:id`
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let removed = account::delete(&state.store, id)?;
    if !removed {
        return Err(AppError::NotFound("账号不存在".into()));
    }
    Ok(ok(serde_json::json!({ "deleted": id })))
}

/// `POST /api/accounts/:id/run` —— 手动运行。`id` 为 0 且 `all=true` 时运行全部启用账号。
pub async fn run(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    body: Option<Json<RunRequest>>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let request = body.map(|b| b.0).unwrap_or(RunRequest {
        all: false,
        task: None,
    });
    let run_all = id == 0 && request.all && request.task.is_none();
    if run_all {
        let scheduler = state.scheduler.clone();
        tokio::spawn(async move {
            scheduler.run_all(RunTrigger::Manual).await;
        });
        return Ok(ok(serde_json::json!({ "accepted": true, "scope": "all" })));
    }
    let scope = match request
        .task
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            RunScope::parse(raw).ok_or_else(|| AppError::BadRequest(format!("未知任务：{raw}")))?
        }
        None => RunScope::All,
    };
    let handle = state
        .scheduler
        .run_now_scoped(id, scope, RunTrigger::Manual)
        .await?;
    Ok(ok(serde_json::json!(handle)))
}

/// 供页面模板使用：账号 + 最近一次运行记录。
#[derive(Debug, Serialize)]
pub struct AccountView {
    pub id: i64,
    pub name: String,
    pub uid: String,
    /// 头像地址；空串表示尚未获取。
    pub face: String,
    /// 账号分组；空串表示未分组。
    pub group: String,
    pub enabled: bool,
    pub note: String,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub last_message: Option<String>,
    pub running: bool,
}

pub fn to_view(state: &AppState, accounts: Vec<account::Account>) -> Vec<AccountView> {
    let running = state.scheduler.running().snapshot();
    accounts
        .into_iter()
        .map(|a| AccountView {
            id: a.id,
            name: a.name,
            uid: a.uid,
            face: a.face,
            group: a.group,
            enabled: a.enabled,
            note: a.note,
            last_run_at: a
                .last_run_at
                .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
            last_status: a.last_status.map(|s| s.as_str().to_string()),
            last_message: a.last_message,
            running: running.contains(&a.id),
        })
        .collect()
}
