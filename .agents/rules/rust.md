# Rust 规则

适用于 `src/`、`tests/` 下的全部代码。

## 工具链与必过命令

提交前必须全部通过：

```bash
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`clippy` 使用 `-D warnings`：不要用 `#[allow(...)]` 绕过，除非能在注释里说明原因。

## 错误处理

- 领域错误统一放在 `src/error.rs` 的 `AppError`，用 `thiserror` 描述。
- 新增 `AppError` 变体时，必须同时更新 `status()` 与 `code()` 的映射。
- `anyhow` 只用于 `main.rs` 与测试代码；库代码返回 `AppResult<T>`。
- 错误信息只写“发生了什么 + 怎么办”，不写内部值（URL、Cookie、SQL 参数）。
- `From<rusqlite::Error>` / `From<reqwest::Error>` 已经做了降噪映射，新增 `From` 时保持同样原则。

## 禁止事项

| 禁止 | 替代做法 |
| --- | --- |
| 对用户输入 `unwrap()` / `expect()` | `ok_or_else(...)` / `map_err(...)`，或解析后校验 |
| `panic!` 处理可恢复错误 | 返回 `AppError` |
| 字符串拼接 SQL | 常量 SQL + `params![]` 绑定 |
| 把 `Cookie` / `bili_jct` / 密钥写进 `tracing::info!` | 先过 `redact::scrub()`，或根本不打 |
| `unsafe` | 不允许（除非有 ADR 与审查，目前项目中没有任何 `unsafe`） |
| 在 tokio worker 上做阻塞 IO | 用 `Store::with_conn`（内部调度线程池）或 `tokio::task::spawn_blocking` |

`Mutex`/`RwLock` 中毒的 `unwrap()` 可以改为 `unwrap_or_else(|e| e.into_inner())`；
这不算对用户输入解包，但同样不要写成 `expect("poisoned")`。

## 模块边界

```
config ──▶ 无依赖（config.toml + 少量环境变量覆盖）
error  ──▶ 被所有模块引用（含 Secret）
crypto ──▶ 依赖 error
redact ──▶ 依赖 error
bilibili ─▶ 依赖 error / redact（不依赖 store、web）
store  ──▶ 依赖 error / crypto（只放账号、日志、迁移；不存配置）
tasks  ──▶ 依赖 bilibili / store / scheduler::EventBus / config
scheduler ─▶ 依赖 tasks / store
web    ──▶ 依赖以上全部（唯一允许“横切”的层）
```

- 不允许下层 `use crate::web::*`。
- `web::auth` 只通过 `AppState` 读取依赖，避免与 `web::pages` 形成循环引用。
- 配置不再经过 `store`：`store::runtime_settings` 已删除，配置读写只发生在 `config.rs`。

## 配置规范

- `src/config.rs` 是配置结构的**唯一事实来源**：结构体、`Default` 实现、`validate()` 都在这里。
  所有配置结构体都是 `#[serde(default)]`，新增字段必须给默认值，保证旧 `config.toml` 仍能解析。
- 新增可配置项时，同一提交里必须一起改：
  1. `src/config.rs`——结构体字段 + `Default` + `validate()` 的范围校验；
  2. `config.example.toml`——补上该键（带一行注释说明默认值与取值范围）；
  3. WebUI 任务页字段——任务参数放进对应的 `[tasks.<id>]`，并在 `web/api/settings.rs` 的
     `task_value` / `apply_task_patch` 与 `web/src/pages/TasksPage.tsx` 的 `TASK_META` / `TASK_FIELDS` 里登记；
  4. 涉及的 README 配置说明（由文档负责人同步）。
- `Settings::save()` 会把整份配置写回 `config.toml`；新增字段不得破坏往返（`roundtrip_toml` 测试必须覆盖）。
- **不要**为新的可配置项新增环境变量。环境变量只保留 Docker 部署需要的
  `ENCRYPTION_KEY` / `WEBUI_TOKEN` / `BIND_ADDR` / `PORT` / `DB_PATH` / `TZ` / `CONFIG_FILE`。
- 密钥类字段（如 `ENCRYPTION_KEY`）一律不进配置结构体的序列化结果（`#[serde(skip)]`）。

## 数据模型

- 对外结构体（返回给前端）不得包含 Cookie/密钥字段；`Account` 视图刻意不含 `cookie_encrypted`。
- B 站响应结构体放 `src/bilibili/model.rs`，字段加 `#[serde(default)]`，避免上游加字段导致解析失败。
- 枚举用 `#[serde(rename_all = "snake_case")]`，并手写 `as_str()` / `from_str_opt()` 保证入库值稳定。

## 测试要求

- 每个公开函数至少一个“正常 + 一个边界”测试；投币计算、加密、Cron 解析、响应解析必须有边界测试。
- 涉及网络的新代码：在 `tests/support.rs` 增加 mock 路由，在 `tests/suite/*.rs` 增加断言。
- 测试**不得**访问真实网络；所有请求指向 `127.0.0.1` 的 mock。
- 断言优先用“行为可观察的结果”（mock 收到的请求顺序、数据库内容），不要断言内部实现细节。

## 性能与体积

- release profile 固定为 `opt-level=3`、`lto="fat"`、`codegen-units=1`、`panic="abort"`、`strip=true`，不要为了调试改动提交。
- 不要引入大型依赖（例如完整 ORM、重型前端框架、WASM 运行时）。
- 静态资源必须嵌入二进制（`rust-embed`），不要在运行期读盘。
