# 提示词模板：实现单个任务

把下面 `{...}` 替换成本次任务内容后交给编码代理。

---

## 任务

实现：**{一句话描述要做的事}**

相关文件（已知的）：{`src/...`、`tests/...`}

## 步骤

1. **读规则**
   先读 `.agents/rules/` 下全部规则，至少包含 `communication.md`、`rust.md`、`frontend.md`、`testing.md`、`security.md`、`bilibili-api.md`、`license.md`。
   如涉及界面、构建或部署，再读 `AGENTS.md` 对应章节。

2. **术语化需求**
   用中文把用户的白话需求转成专业术语 + 技术规格：`scope`、`constraint`、`edge case`、`acceptance criteria`、`assumption`；术语保留英文并配白话解释。

3. **计划（先不要改代码）**
   输出：
   - 改动点清单（文件路径 + 一句话说明）
   - 是否需要数据库迁移（是/否，新增表或字段；注意配置**不进**数据库）
   - 是否需要新增配置项（是/否：`src/config.rs` + `config.example.toml` + 对应任务页字段）
   - 是否需要新增/修改 B 站接口调用（会影响 mock 与测试）
   - 验证命令

4. **最小 diff**
   - 一次只改一个关注点；不顺手重构无关代码。
   - 保持既有代码风格（错误映射、日志脱敏、参数校验方式）。
   - 新增外部输入必须有校验；新增敏感数据必须走 `Secret` / `CookieJar`。

5. **测试**
   - 纯逻辑：在文件内 `#[cfg(test)] mod tests` 覆盖正常 + 边界。
   - 网络：在 `tests/support.rs` 增加 mock 路由，在 `tests/suite/` 增加断言（绝不访问真实 B 站）。
   - 安全：若涉及凭据，在 `src/selftests/security.rs` 增加 canary 断言。

6. **验证**（CI 默认必过；本机仅在用户要求或需要复现问题时执行）

   ```bash
   cargo fmt --all
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo build --release
   ```

   涉及部署/界面时追加（默认端口 23386，可配 `WEBUI_TOKEN`）：

   ```bash
   docker compose up -d --build
   docker compose logs -f
   ```

7. **自查**
   逐条核对 `.agents/checklists/security.md`；若本次是发布相关改动，再核对 `.agents/checklists/release.md`。

## 输出格式

- 变更文件列表（路径 + 一句话）
- 关键实现说明（不超过 10 行）
- 验证命令与结果
- 已知限制 / 未做的事

## 禁止

- 提交真实 Cookie、`ENCRYPTION_KEY`、`WEBUI_TOKEN`、`qrcode_key`、数据库文件、`data/` 目录、`config/config.toml`。
- 把真实密钥写进 `config/config.toml` / `config.example.toml` / `encryption.key`（密钥由程序自动生成或环境变量覆盖）。
- 为新的可配置项新增环境变量（配置只走 `config/config.toml`）。
- 使用 `unwrap()` / `expect()` 处理外部输入。
- 为了让测试通过而放宽校验或删除断言。
- 一次性提交多个不相关的大改动。
