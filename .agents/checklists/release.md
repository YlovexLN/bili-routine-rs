# 发布前检查表

打 tag / 合并到 `main` 前逐条勾选。任何一条不能勾选，就不要发布。

> 验证默认由 GitHub Actions 执行；本机命令仅在用户明确要求或需要复现问题时运行。

## 1. 构建与测试

- [ ] `cargo fmt --all -- --check` 通过
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` 通过
- [ ] `cargo test --workspace` 通过（含 mock 集成测试）
- [ ] `cargo build --release` 通过
- [ ] `Cargo.lock` 已提交，且 `cargo build --locked` 可用
- [ ] `[profile.release]` 仍为 `opt-level=3` / `lto="fat"` / `codegen-units=1` / `panic="abort"` / `strip=true`

## 2. Docker

- [ ] `docker build -t bili-routine-rs:local .` 成功
- [ ] `docker compose up -d --build` 后 <http://localhost:23386> 可打开
- [ ] 容器以非 root 运行（`docker exec bili-routine-rs id` 不是 uid 0）
- [ ] `./config` 与 `./data` 绑定挂载生效，重启容器后账号仍在
- [ ] `config/config.toml`、`data/encryption.key` 与 `data/bili.db` 在挂载目录里，重启容器后配置、密钥与数据仍在
- [ ] 镜像体积符合预期（目标 < 60MB；如超标，在 PR 中说明原因）
- [ ] `.dockerignore` 排除了 `.agents/`、`data/`、`.env`、`target/`

## 3. 功能

- [ ] 扫码登录 → 账号出现在首页
- [ ] 手动“运行”后 SSE 实时日志可见
- [ ] `task_logs` / `runs` 表有记录
- [ ] 投币：先查 `coin/today/exp`，再投；重复运行不会重复投币
- [ ] 设置页保存后 Cron 立即生效（`/api/tasks/status` 的 `scheduler.cron` 变化）
- [ ] `/tasks` 页上 8 个任务都能开关并展开保存（8 个 id 全试一遍：
      `daily`、`live_medal`、`vip_sign`、`vip_privilege`、
      `manga`、`silver2coin`、`unfollow`、`charge`）
- [ ] 任务页保存后，`config/config.toml` 里对应的 `[tasks.<id>]` 段确实变化且无需重启

## 4. 安全

- [ ] 通过 `.agents/checklists/security.md` 全部条目
- [ ] `git grep -nE 'SESSDATA=[0-9A-Za-z%_,]{16,}'` 无真实值
- [ ] `git grep -nE 'bili_jct=[0-9a-f]{24,}'` 无真实值
- [ ] `git ls-files | grep -E '(^|/)\.env$'` 为空
- [ ] `git ls-files | grep -E '(^|/)config\.toml$'` 为空（只提交 `config.example.toml`）
- [ ] 仓库里没有遗留的旧令牌环境变量名（统一使用 `WEBUI_TOKEN`）
- [ ] 数据库文件中搜索不到明文 Cookie（`grep -a SESSDATA data/bili.db` 为空）

## 5. 文档与许可

- [ ] README 标题为 `# bili-routine-rs`（不含中文副标题）
- [ ] README 含免责声明（非官方、仅个人学习、遵守 B 站服务条款、风险自负）
- [ ] README 含 AGPL-3.0 合规说明与第 13 条义务
- [ ] README 文档索引包含 AI 代理约定入口（`docs/development.md` 的 AI 代理开发说明并链接 `AGENTS.md`）
- [ ] README 写明端口 23386、首次启动自动生成 `config/config.toml` 与 `encryption.key`、`WEBUI_TOKEN` 可选语义
- [ ] `LICENSE` 为 AGPL-3.0 全文
- [ ] `AGENTS.md` 存在，且包含常用命令、安全规则、许可证规则、Agent 工作流、DoD
- [ ] `config.example.toml` 的字段与 `src/config.rs` 一致（增删字段后同步更新）
- [ ] `.agents/README.md` 索引表与实际文件一致
- [ ] `.agents/rules/`、`.agents/checklists/` 目录非空
- [ ] 配置文件模板、Dockerfile 等注释未膨胀（文件头 ≤ 5 行、单键 ≤ 1 行，见 `.agents/rules/comments.md`）

## 6. 版本与发布

- [ ] `Cargo.toml` 的 `version` 已递增
- [ ] `CHANGELOG`/Release Notes 写明本次变更与破坏性改动
- [ ] Docker 镜像 tag 与版本号一致（`ghcr.io/<owner>/bili-routine-rs:<version>`）
- [ ] CI 的 `Agent assets & license`、`fmt / clippy / test`、`frontend typecheck & build`、`docker build` 四个 job 全绿
