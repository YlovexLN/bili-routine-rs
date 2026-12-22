//! `/api/settings` 与 `/api/tasks/:id`：读写 `config.toml`。
//!
//! 所有写操作都会立即落盘，并热重载调度器，无需重启进程。

use axum::extract::{Path, State};
use axum::Json;

use crate::config::Settings;
use crate::error::{AppError, AppResult};
use crate::scheduler::validate_cron;
use crate::web::api::{ok, ApiOk};
use crate::web::AppState;

fn current() -> AppResult<Settings> {
    Settings::load()
}

/// 校验并保存整份配置（`config.toml`）。
async fn persist(state: &AppState, mut settings: Settings) -> AppResult<Settings> {
    // 密钥来自环境变量，不写回文件
    settings.encryption_key_hex = state.settings.encryption_key_hex.clone();
    settings.validate()?;
    validate_cron(&settings.schedule.cron)
        .map_err(|e| AppError::BadRequest(format!("Cron 表达式无效：{e}")))?;
    crate::notify::Notifier::from_config(&settings.notify)?;
    settings.save()?;
    state.webui_token.update(&settings.web.token);
    state.webui_token.set_api_enabled(settings.web.api_enabled);
    if let Err(err) = state
        .scheduler
        .reload(settings.schedule.enabled, &settings.schedule.cron)
        .await
    {
        tracing::warn!(error = %err, "重载调度器失败");
    }
    Ok(settings)
}

/// `GET /api/settings`
pub async fn show() -> AppResult<Json<ApiOk<serde_json::Value>>> {
    Ok(ok(
        serde_json::json!({ "settings": mask_notify(current()?) }),
    ))
}

/// `POST /api/settings`
///
/// 推送凭据在页面上以 `__KEEP__` 占位符呈现：提交该占位符表示"不修改"，
/// 提交空串表示"清空"。这里先按此规则还原成真实值，再覆盖写入。
pub async fn save(
    State(state): State<AppState>,
    Json(mut payload): Json<Settings>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let previous = current()?;
    unmask_notify(&mut payload, &previous);
    let saved = persist(&state, payload).await?;
    Ok(ok(serde_json::json!({ "settings": mask_notify(saved) })))
}

/// 把 `__KEEP__` 还原成旧值。
fn unmask_notify(incoming: &mut Settings, previous: &Settings) {
    use crate::web::pages::unmask;
    incoming.web.token = unmask(&incoming.web.token, &previous.web.token);
    let p = &previous.notify;
    let n = &mut incoming.notify;
    n.telegram_bot_token = unmask(&n.telegram_bot_token, &p.telegram_bot_token);
    n.wecom_webhook = unmask(&n.wecom_webhook, &p.wecom_webhook);
    n.dingtalk_webhook = unmask(&n.dingtalk_webhook, &p.dingtalk_webhook);
    n.bark_url = unmask(&n.bark_url, &p.bark_url);
    n.pushplus_token = unmask(&n.pushplus_token, &p.pushplus_token);
    n.serverchan_sendkey = unmask(&n.serverchan_sendkey, &p.serverchan_sendkey);
    n.webhook_url = unmask(&n.webhook_url, &p.webhook_url);
    n.webhook_token = unmask(&n.webhook_token, &p.webhook_token);
    n.milky_token = unmask(&n.milky_token, &p.milky_token);
    // chat_id 不是秘密，原样保留用户提交的值
}

/// 返回给前端前，把已配置的凭据替换成占位符，避免明文进入 DOM。
fn mask_notify(mut settings: Settings) -> Settings {
    let m = crate::web::pages::masked;
    // WEBUI_TOKEN 同样必须脱敏：否则任何已登录用户都能从 GET /api/settings
    // 读到明文令牌，等于把访问凭据直接发出去。
    settings.web.token = m(&settings.web.token);
    let n = &mut settings.notify;
    n.telegram_bot_token = m(&n.telegram_bot_token);
    n.wecom_webhook = m(&n.wecom_webhook);
    n.dingtalk_webhook = m(&n.dingtalk_webhook);
    n.bark_url = m(&n.bark_url);
    n.pushplus_token = m(&n.pushplus_token);
    n.serverchan_sendkey = m(&n.serverchan_sendkey);
    n.webhook_url = m(&n.webhook_url);
    n.webhook_token = m(&n.webhook_token);
    n.milky_token = m(&n.milky_token);
    settings
}

/// `GET /api/tasks/:id` —— 读取单个任务的配置。
pub async fn show_task(Path(id): Path<String>) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let settings = current()?;
    let value = task_value(&settings, &id)?;
    Ok(ok(serde_json::json!({ "task": id, "config": value })))
}

/// `POST /api/tasks/:id` —— 只更新单个任务的配置片段。
pub async fn save_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<serde_json::Value>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let mut settings = current()?;
    apply_task_patch(&mut settings, &id, payload)?;
    let saved = persist(&state, settings).await?;
    let value = task_value(&saved, &id)?;
    Ok(ok(serde_json::json!({ "task": id, "config": value })))
}

/// 到任务的 JSON 视图。
///
/// 每个任务结构体类型不同，这里显式 clone 一份再序列化：
/// 配置对象很小（几个字段），比引入 `erased_serde` 之类的抽象更划算。
pub fn task_value(settings: &Settings, id: &str) -> AppResult<serde_json::Value> {
    let t = &settings.tasks;
    let value = match id {
        "daily" => serde_json::to_value(t.daily),
        "live_medal" => serde_json::to_value(t.live_medal.clone()),
        "vip_sign" => serde_json::to_value(t.vip_sign),
        "vip_privilege" => serde_json::to_value(t.vip_privilege),
        "manga" => serde_json::to_value(t.manga),
        "silver2coin" => serde_json::to_value(t.silver2coin),
        "unfollow" => serde_json::to_value(t.unfollow.clone()),
        "charge" => serde_json::to_value(t.charge),
        other => return Err(AppError::NotFound(format!("未知任务：{other}"))),
    };
    value.map_err(|e| AppError::Config(format!("序列化任务配置失败：{e}")))
}
/// 用 JSON 片段覆盖单个任务的配置（只覆盖出现的字段）。
pub fn apply_task_patch(
    settings: &mut Settings,
    id: &str,
    payload: serde_json::Value,
) -> AppResult<()> {
    fn merge<T: serde::de::DeserializeOwned + serde::Serialize>(
        current: &T,
        patch: serde_json::Value,
    ) -> AppResult<T> {
        let mut base = serde_json::to_value(current)
            .map_err(|e| AppError::Config(format!("读取任务配置失败：{e}")))?;
        merge_json(&mut base, patch);
        serde_json::from_value(base)
            .map_err(|e| AppError::BadRequest(format!("任务配置字段不合法：{e}")))
    }

    let t = &mut settings.tasks;
    match id {
        "daily" => t.daily = merge(&t.daily, payload)?,
        "live_medal" => t.live_medal = merge(&t.live_medal, payload)?,
        "vip_sign" => t.vip_sign = merge(&t.vip_sign, payload)?,
        "vip_privilege" => t.vip_privilege = merge(&t.vip_privilege, payload)?,
        "manga" => t.manga = merge(&t.manga, payload)?,
        "silver2coin" => t.silver2coin = merge(&t.silver2coin, payload)?,
        "unfollow" => t.unfollow = merge(&t.unfollow, payload)?,
        "charge" => t.charge = merge(&t.charge, payload)?,
        other => return Err(AppError::NotFound(format!("未知任务：{other}"))),
    }
    Ok(())
}

/// 浅合并两个 JSON 对象：`patch` 中的键覆盖 `base`。
fn merge_json(base: &mut serde_json::Value, patch: serde_json::Value) {
    match (base, patch) {
        (serde_json::Value::Object(b), serde_json::Value::Object(p)) => {
            for (k, v) in p {
                merge_json(b.entry(k).or_insert(serde_json::Value::Null), v);
            }
        }
        (slot, value) => *slot = value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_only_given_fields() {
        let mut s = Settings::default();
        let before = s.tasks.daily.watch_step_secs;
        apply_task_patch(
            &mut s,
            "daily",
            serde_json::json!({ "watch_duration_secs": 600 }),
        )
        .expect("patch");
        assert_eq!(s.tasks.daily.watch_duration_secs, 600);
        assert_eq!(
            s.tasks.daily.watch_step_secs, before,
            "未提交的字段不应改动"
        );
    }

    #[test]
    fn unknown_task_is_404() {
        let mut s = Settings::default();
        let err = apply_task_patch(&mut s, "nope", serde_json::json!({})).unwrap_err();
        assert_eq!(err.code(), "not_found");
    }

    #[test]
    fn web_token_is_masked_and_kept_on_save() {
        // WEBUI_TOKEN 绝不能从 GET /api/settings 明文下发
        let mut s = Settings::default();
        s.web.token = "super-secret-token".into();

        let masked = mask_notify(s.clone());
        assert_eq!(masked.web.token, "__KEEP__");

        // 提交 __KEEP__ 表示不修改，必须还原成原值
        let mut incoming = mask_notify(s.clone());
        unmask_notify(&mut incoming, &s);
        assert_eq!(incoming.web.token, "super-secret-token");

        // 显式清空则真的清空
        let mut cleared = s.clone();
        cleared.web.token = String::new();
        unmask_notify(&mut cleared, &s);
        assert_eq!(cleared.web.token, "");
    }

    #[test]
    fn notify_tokens_are_masked_and_kept_on_save() {
        let mut s = Settings::default();
        s.notify.webhook_token = "hook-secret".into();
        s.notify.milky_token = "milky-secret".into();
        s.notify.milky_url = "http://127.0.0.1:3000".into();
        s.notify.milky_group_id = "123456".into();

        let masked = mask_notify(s.clone());
        assert_eq!(masked.notify.webhook_token, "__KEEP__");
        assert_eq!(masked.notify.milky_token, "__KEEP__");
        // 地址与群号不是秘密，必须原样回传
        assert_eq!(masked.notify.milky_url, "http://127.0.0.1:3000");
        assert_eq!(masked.notify.milky_group_id, "123456");

        let mut incoming = mask_notify(s.clone());
        unmask_notify(&mut incoming, &s);
        assert_eq!(incoming.notify.webhook_token, "hook-secret");
        assert_eq!(incoming.notify.milky_token, "milky-secret");

        let mut cleared = s.clone();
        cleared.notify.webhook_token = String::new();
        unmask_notify(&mut cleared, &s);
        assert_eq!(cleared.notify.webhook_token, "");
    }

    #[test]
    fn invalid_type_is_bad_request() {
        let mut s = Settings::default();
        let err = apply_task_patch(
            &mut s,
            "daily",
            serde_json::json!({ "watch_step_secs": "not-a-number" }),
        )
        .unwrap_err();
        assert_eq!(err.code(), "bad_request");
    }
}
