# 变更单｜版本号改为初始版本 0.0.1

> 提出：2026-12-21 用户指示"版本号改为初始版本 0.0.1"。
> 范围：最小改动，只改版本号及其派生产物。

## 要改的地方

| 位置 | 现状 | 改为 |
| --- | --- | --- |
| `Cargo.toml:8`（`[workspace.package]`） | `version = "0.1.0"` | `version = "0.0.1"` |
| `web/package.json:4` | `"version": "0.1.0"` | `"version": "0.0.1"` |
| `Cargo.lock`（`bili-routine-rs`、`bili-routine-rs-tests` 两条） | `version = "0.1.0"` | 由 cargo 重新生成/更新为 `0.0.1` |

说明：
- `src` 与 `tests` 两个 crate 都通过 `version.workspace = true` 继承版本，改 `Cargo.toml` 一处即生效；`src/lib.rs:26` 的 `VERSION = env!("CARGO_PKG_VERSION")`，因此 `/api/version`、`/api/health` 与侧边栏/设置页显示的版本会自动变成 `0.0.1`，**前端无需改代码**。
- CI 使用 `--locked`（`ci.yml` 的 `cargo test --workspace --locked` / `cargo build --release --locked`），`Cargo.lock` 必须同步并一起提交。
- 不要改数据库 `PRAGMA user_version`（与产品版本无关）、不要改任何第三方依赖版本、不要改 `docker-compose.yml` 的 `:latest` 镜像标签。

## 验收

- `Cargo.toml:8`、`web/package.json:4`、`Cargo.lock` 两条 workspace crate 均为 `0.0.1`；全仓库无被误改的依赖版本。
- 已有测试通过；可在 `tests/suite/web_api.rs:106` 附近把版本断言加强为 `json["version"] == env!("CARGO_PKG_VERSION")`（可选，不做硬编码 "0.0.1"）。
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`cargo build --release` 全绿。
- 提交并推送后 CI 四个 job（agent-assets / test / frontend / docker）全绿。
- 前端未改源码，无需重建 `static/`；若执行时确认 `static/` 无 diff，不要产生新的前端产物。
