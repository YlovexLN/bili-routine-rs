//! MCP（Model Context Protocol）服务：HTTP `/mcp`，JSON-RPC 2.0（Streamable HTTP，无状态）。
//!
//! 认证复用 `WEBUI_TOKEN`（`Authorization: Bearer` 或 `X-Webui-Token`）；
//! 权限由 `[mcp] enabled` 与 4 个写权限开关（`allow_run_tasks` / `allow_task_config` /
//! `allow_account_toggle` / `allow_delete_account`）控制，只能通过 WebUI 或 `config.toml`
//! 修改，本模块不提供修改 MCP 配置的工具。

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

use crate::config::{McpConfig, Settings};
use crate::error::AppError;
use crate::store::{account, logs, RunTrigger};
use crate::tasks::RunScope;
use crate::web::AppState;

const PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "bili-routine-rs";
const MAX_LOGS_LIMIT: u32 = 500;
const MAX_RUNS_LIMIT: u32 = 100;

fn http_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    {
        if let Some(rest) = value.trim().strip_prefix("Bearer ") {
            let token = rest.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    headers
        .get("x-webui-token")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// `POST /mcp` —— JSON-RPC 2.0 入口（支持单条与批量消息）。
pub async fn handle(State(state): State<AppState>, headers: HeaderMap, body: String) -> Response {
    if !state.webui_token.required() {
        return http_error(
            StatusCode::FORBIDDEN,
            "未配置 WEBUI_TOKEN：MCP 服务需要访问令牌才能使用",
        );
    }
    let Some(token) = bearer_token(&headers) else {
        return http_error(
            StatusCode::UNAUTHORIZED,
            "缺少 Authorization: Bearer <WEBUI_TOKEN>",
        );
    };
    if !state.webui_token.verify(&token) {
        return http_error(StatusCode::UNAUTHORIZED, "WEBUI_TOKEN 无效");
    }
    let settings = match Settings::load() {
        Ok(settings) => settings,
        Err(err) => return http_error(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    };
    if !settings.mcp.enabled {
        return http_error(
            StatusCode::FORBIDDEN,
            "MCP 服务未启用：请在系统设置 → MCP 中开启",
        );
    }

    let payload: Value = match serde_json::from_str(&body) {
        Ok(value) => value,
        Err(_) => {
            return Json(rpc_error(Value::Null, -32700, "请求体不是合法 JSON")).into_response()
        }
    };

    match payload {
        Value::Array(items) => {
            let mut responses = Vec::new();
            for item in &items {
                if let Some(reply) = dispatch(&state, &settings, item).await {
                    responses.push(reply);
                }
            }
            if responses.is_empty() {
                StatusCode::ACCEPTED.into_response()
            } else {
                Json(Value::Array(responses)).into_response()
            }
        }
        other => match dispatch(&state, &settings, &other).await {
            Some(reply) => Json(reply).into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        },
    }
}

/// `GET /mcp` —— 本服务不提供 SSE 流，返回 405。
pub async fn method_not_allowed() -> Response {
    let mut response = Json(json!({ "error": "MCP 仅支持 POST（JSON-RPC）" })).into_response();
    *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST, DELETE"));
    response
}

/// `DELETE /mcp` —— 无状态服务，直接返回 204。
pub async fn delete_session() -> StatusCode {
    StatusCode::NO_CONTENT
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

async fn dispatch(state: &AppState, settings: &Settings, message: &Value) -> Option<Value> {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id").cloned();
    let Some(method) = method else {
        return id.map(|id| rpc_error(id, -32600, "缺少 method"));
    };
    if method.starts_with("notifications/") {
        return None;
    }
    let id = id?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);

    match method {
        "initialize" => Some(rpc_ok(id, initialize_result(&params))),
        "ping" => Some(rpc_ok(id, json!({}))),
        "tools/list" => Some(rpc_ok(id, json!({ "tools": tool_defs(&settings.mcp) }))),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let result = match call_tool(state, settings, &name, &args).await {
                Ok(value) => value,
                Err(message) => tool_error(&message),
            };
            Some(rpc_ok(id, result))
        }
        other => Some(rpc_error(id, -32601, &format!("未知方法：{other}"))),
    }
}

fn initialize_result(params: &Value) -> Value {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(PROTOCOL_VERSION);
    let protocol_version = if matches!(requested, "2024-11-05" | "2025-03-26" | "2025-06-18") {
        requested
    } else {
        PROTOCOL_VERSION
    };
    json!({
        "protocolVersion": protocol_version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": SERVER_NAME, "version": crate::VERSION }
    })
}

fn text_result(value: Value) -> Value {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "null".to_string());
    json!({ "content": [{ "type": "text", "text": text }] })
}

fn tool_error(message: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": message }], "isError": true })
}

fn schema(properties: Value, required: &[&str]) -> Value {
    let mut map = Map::new();
    map.insert("type".to_string(), json!("object"));
    map.insert("properties".to_string(), properties);
    if !required.is_empty() {
        map.insert("required".to_string(), json!(required));
    }
    Value::Object(map)
}

fn tool_defs(mcp: &McpConfig) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "health",
            "description": "查看实例健康状态、版本、数据库与调度状态。",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "list_accounts",
            "description": "列出账号（不含 Cookie）：启用状态、分组与最近运行结果。",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "get_account_medals",
            "description": "读取某账号已有粉丝牌对应的主播列表（等级、房间号、是否点亮）。",
            "inputSchema": schema(
                json!({ "account_id": { "type": "integer", "description": "账号 ID" } }),
                &["account_id"],
            ),
        }),
        json!({
            "name": "get_task_status",
            "description": "查看调度状态与每个账号今日任务完成情况。",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "recent_logs",
            "description": "读取最近的执行日志（已脱敏）。",
            "inputSchema": schema(
                json!({ "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LOGS_LIMIT, "description": "条数，默认 100，最大 500" } }),
                &[],
            ),
        }),
        json!({
            "name": "recent_runs",
            "description": "读取最近的运行记录（触发方式、状态、耗时与摘要）。",
            "inputSchema": schema(
                json!({ "limit": { "type": "integer", "minimum": 1, "maximum": MAX_RUNS_LIMIT, "description": "条数，默认 50，最大 100" } }),
                &[],
            ),
        }),
        json!({
            "name": "get_settings",
            "description": "读取配置（凭据与令牌已脱敏为占位符）。",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "get_task_config",
            "description": "读取单个任务的配置。",
            "inputSchema": schema(
                json!({ "task": { "type": "string", "description": "任务 id，如 daily / live_medal / vip_sign" } }),
                &["task"],
            ),
        }),
    ];

    if mcp.allow_run_tasks {
        tools.extend([
            json!({
                "name": "run_account",
                "description": "手动运行单个账号；可选 task 只运行指定任务。",
                "inputSchema": schema(
                    json!({
                        "account_id": { "type": "integer", "description": "账号 ID" },
                        "task": { "type": "string", "description": "可选，任务 id；省略表示整轮" }
                    }),
                    &["account_id"],
                ),
            }),
            json!({
                "name": "run_all",
                "description": "立即运行全部启用账号。",
                "inputSchema": schema(json!({}), &[]),
            }),
        ]);
    }

    if mcp.allow_task_config {
        tools.push(json!({
            "name": "update_task_config",
            "description": "局部更新单个任务的配置（只覆盖传入的字段）。",
            "inputSchema": schema(
                json!({
                    "task": { "type": "string", "description": "任务 id" },
                    "config": { "type": "object", "description": "要覆盖的字段" }
                }),
                &["task", "config"],
            ),
        }));
    }

    if mcp.allow_account_toggle {
        tools.push(json!({
            "name": "set_account_enabled",
            "description": "启用或禁用账号。",
            "inputSchema": schema(
                json!({
                    "account_id": { "type": "integer", "description": "账号 ID" },
                    "enabled": { "type": "boolean", "description": "true 启用，false 禁用" }
                }),
                &["account_id", "enabled"],
            ),
        }));
    }

    if mcp.allow_delete_account {
        tools.push(json!({
            "name": "delete_account",
            "description": "删除账号及其加密凭据与执行记录，不可撤销。",
            "inputSchema": schema(
                json!({ "account_id": { "type": "integer", "description": "账号 ID" } }),
                &["account_id"],
            ),
        }));
    }

    tools
}

fn err_text(err: AppError) -> String {
    crate::redact::scrub(&err.to_string())
}

fn ensure_permission(allowed: bool, label: &str) -> Result<(), String> {
    if allowed {
        Ok(())
    } else {
        Err(format!(
            "当前 MCP 未开启「{label}」权限：请在 WebUI 的系统设置 → MCP 中开启"
        ))
    }
}

fn arg_i64(args: &Value, key: &str) -> Result<i64, String> {
    args.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("缺少或非法的参数 {key}"))
}

fn arg_bool(args: &Value, key: &str) -> Result<bool, String> {
    args.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("缺少或非法的参数 {key}"))
}

fn arg_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("缺少或非法的参数 {key}"))
}

fn arg_str_opt(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn arg_limit(args: &Value, default: u32, max: u32) -> Result<u32, String> {
    match args.get("limit") {
        None | Some(Value::Null) => Ok(default),
        Some(value) => {
            let raw = value
                .as_u64()
                .ok_or_else(|| "limit 必须是正整数".to_string())?;
            Ok(u32::try_from(raw).unwrap_or(max).clamp(1, max))
        }
    }
}

async fn call_tool(
    state: &AppState,
    settings: &Settings,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    match name {
        "health" => {
            let Json(report) = crate::web::api::health::health(State(state.clone())).await;
            Ok(text_result(
                serde_json::to_value(report).map_err(|err| err.to_string())?,
            ))
        }
        "list_accounts" => {
            let accounts = account::list(&state.store).map_err(err_text)?;
            let views = crate::web::api::accounts::to_view(state, accounts);
            Ok(text_result(
                serde_json::to_value(views).map_err(|err| err.to_string())?,
            ))
        }
        "get_account_medals" => {
            let id = arg_i64(args, "account_id")?;
            let secrets =
                account::load_secrets(&state.store, &state.crypto, id).map_err(err_text)?;
            let items = state
                .client
                .all_medals(&secrets.cookie)
                .await
                .map_err(err_text)?;
            let mut by_uid: BTreeMap<u64, Value> = BTreeMap::new();
            for medal in items {
                if medal.target_id == 0 {
                    continue;
                }
                let anchor = medal.anchor_name().trim();
                let anchor = if anchor.is_empty() {
                    format!("UID {}", medal.target_id)
                } else {
                    anchor.to_string()
                };
                by_uid.entry(medal.target_id).or_insert_with(|| {
                    json!({
                        "uid": medal.target_id.to_string(),
                        "name": anchor,
                        "level": medal.level,
                        "roomid": medal.roomid,
                        "is_lighted": medal.lit(),
                    })
                });
            }
            Ok(text_result(
                json!({ "medals": by_uid.into_values().collect::<Vec<_>>() }),
            ))
        }
        "get_task_status" => {
            let Json(payload) = crate::web::api::tasks::status(State(state.clone()))
                .await
                .map_err(err_text)?;
            Ok(text_result(payload.data))
        }
        "recent_logs" => {
            let limit = arg_limit(args, 100, MAX_LOGS_LIMIT)?;
            let entries = logs::recent(&state.store, limit).map_err(err_text)?;
            Ok(text_result(
                serde_json::to_value(entries).map_err(|err| err.to_string())?,
            ))
        }
        "recent_runs" => {
            let limit = arg_limit(args, 50, MAX_RUNS_LIMIT)?;
            let records = logs::recent_runs(&state.store, limit).map_err(err_text)?;
            let views: Vec<crate::web::api::logs::RunView> =
                records.into_iter().map(Into::into).collect();
            Ok(text_result(
                serde_json::to_value(views).map_err(|err| err.to_string())?,
            ))
        }
        "get_settings" => {
            let current = Settings::load().map_err(err_text)?;
            let masked = crate::web::api::settings::mask_notify(current);
            Ok(text_result(
                serde_json::to_value(masked).map_err(|err| err.to_string())?,
            ))
        }
        "get_task_config" => {
            let task = arg_str(args, "task")?;
            let current = Settings::load().map_err(err_text)?;
            let config =
                crate::web::api::settings::task_value(&current, &task).map_err(err_text)?;
            Ok(text_result(json!({ "task": task, "config": config })))
        }
        "run_account" => {
            ensure_permission(settings.mcp.allow_run_tasks, "运行任务")?;
            let account_id = arg_i64(args, "account_id")?;
            let scope = match arg_str_opt(args, "task") {
                Some(raw) => RunScope::parse(&raw).ok_or_else(|| format!("未知任务：{raw}"))?,
                None => RunScope::All,
            };
            let handle = state
                .scheduler
                .run_now_scoped(account_id, scope, RunTrigger::Manual)
                .await
                .map_err(err_text)?;
            Ok(text_result(
                serde_json::to_value(handle).map_err(|err| err.to_string())?,
            ))
        }
        "run_all" => {
            ensure_permission(settings.mcp.allow_run_tasks, "运行任务")?;
            let scheduler = state.scheduler.clone();
            tokio::spawn(async move {
                scheduler.run_all(RunTrigger::Manual).await;
            });
            Ok(text_result(json!({ "accepted": true, "scope": "all" })))
        }
        "set_account_enabled" => {
            ensure_permission(settings.mcp.allow_account_toggle, "启用 / 禁用账号")?;
            let account_id = arg_i64(args, "account_id")?;
            let enabled = arg_bool(args, "enabled")?;
            account::set_enabled(&state.store, account_id, enabled).map_err(err_text)?;
            Ok(text_result(
                json!({ "account_id": account_id, "enabled": enabled }),
            ))
        }
        "update_task_config" => {
            ensure_permission(settings.mcp.allow_task_config, "修改任务配置")?;
            let task = arg_str(args, "task")?;
            let patch = args
                .get("config")
                .cloned()
                .ok_or_else(|| "缺少参数 config".to_string())?;
            if !patch.is_object() {
                return Err("config 必须是 JSON 对象".to_string());
            }
            let mut current = Settings::load().map_err(err_text)?;
            crate::web::api::settings::apply_task_patch(&mut current, &task, patch)
                .map_err(err_text)?;
            let saved = crate::web::api::settings::persist(state, current)
                .await
                .map_err(err_text)?;
            let config = crate::web::api::settings::task_value(&saved, &task).map_err(err_text)?;
            Ok(text_result(json!({ "task": task, "config": config })))
        }
        "delete_account" => {
            ensure_permission(settings.mcp.allow_delete_account, "删除账号")?;
            let account_id = arg_i64(args, "account_id")?;
            let removed = account::delete(&state.store, account_id).map_err(err_text)?;
            if !removed {
                return Err(format!("账号 {account_id} 不存在"));
            }
            Ok(text_result(json!({ "deleted": account_id })))
        }
        other => Err(format!("未知工具：{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(mcp: &McpConfig) -> Vec<String> {
        tool_defs(mcp)
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn default_is_read_only() {
        let list = names(&McpConfig::default());
        assert!(list.contains(&"list_accounts".to_string()));
        assert!(list.contains(&"recent_logs".to_string()));
        assert!(!list.contains(&"run_account".to_string()));
        assert!(!list.contains(&"run_all".to_string()));
        assert!(!list.contains(&"update_task_config".to_string()));
        assert!(!list.contains(&"set_account_enabled".to_string()));
        assert!(!list.contains(&"delete_account".to_string()));
    }

    #[test]
    fn run_tasks_permission_exposes_run_tools() {
        let mcp = McpConfig {
            allow_run_tasks: true,
            ..McpConfig::default()
        };
        let list = names(&mcp);
        assert!(list.contains(&"run_account".to_string()));
        assert!(list.contains(&"run_all".to_string()));
        assert!(!list.contains(&"update_task_config".to_string()));
        assert!(!list.contains(&"set_account_enabled".to_string()));
        assert!(!list.contains(&"delete_account".to_string()));
    }

    #[test]
    fn task_config_permission_exposes_only_update_task_config() {
        let mcp = McpConfig {
            allow_task_config: true,
            ..McpConfig::default()
        };
        let list = names(&mcp);
        assert!(list.contains(&"update_task_config".to_string()));
        assert!(!list.contains(&"run_account".to_string()));
        assert!(!list.contains(&"set_account_enabled".to_string()));
        assert!(!list.contains(&"delete_account".to_string()));
    }

    #[test]
    fn account_toggle_permission_exposes_only_set_account_enabled() {
        let mcp = McpConfig {
            allow_account_toggle: true,
            ..McpConfig::default()
        };
        let list = names(&mcp);
        assert!(list.contains(&"set_account_enabled".to_string()));
        assert!(!list.contains(&"run_account".to_string()));
        assert!(!list.contains(&"update_task_config".to_string()));
        assert!(!list.contains(&"delete_account".to_string()));
    }

    #[test]
    fn delete_account_permission_exposes_only_delete_account() {
        let mcp = McpConfig {
            allow_delete_account: true,
            ..McpConfig::default()
        };
        let list = names(&mcp);
        assert!(list.contains(&"delete_account".to_string()));
        assert!(!list.contains(&"run_account".to_string()));
        assert!(!list.contains(&"update_task_config".to_string()));
        assert!(!list.contains(&"set_account_enabled".to_string()));
    }

    #[test]
    fn all_permissions_expose_all_write_tools() {
        let mcp = McpConfig {
            enabled: true,
            allow_run_tasks: true,
            allow_task_config: true,
            allow_account_toggle: true,
            allow_delete_account: true,
        };
        let list = names(&mcp);
        assert!(list.contains(&"run_account".to_string()));
        assert!(list.contains(&"run_all".to_string()));
        assert!(list.contains(&"update_task_config".to_string()));
        assert!(list.contains(&"set_account_enabled".to_string()));
        assert!(list.contains(&"delete_account".to_string()));
    }

    #[test]
    fn ensure_permission_reports_missing_label() {
        assert!(ensure_permission(true, "运行任务").is_ok());
        let message = ensure_permission(false, "运行任务").unwrap_err();
        assert!(message.contains("运行任务"));
    }

    #[test]
    fn arg_helpers_validate_input() {
        let args = json!({ "account_id": 3, "enabled": true, "task": "live_medal" });
        assert_eq!(arg_i64(&args, "account_id").unwrap(), 3);
        assert!(arg_bool(&args, "enabled").unwrap());
        assert_eq!(arg_str(&args, "task").unwrap(), "live_medal");
        assert!(arg_i64(&args, "missing").is_err());
        assert_eq!(arg_limit(&json!({}), 100, MAX_LOGS_LIMIT).unwrap(), 100);
        assert_eq!(
            arg_limit(&json!({ "limit": 9999 }), 100, MAX_LOGS_LIMIT).unwrap(),
            MAX_LOGS_LIMIT
        );
    }
}
