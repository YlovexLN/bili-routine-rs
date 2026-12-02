<!-- deep-ptc:project-cards v1 next=R5,F1,Q1,T2 -->
# Project cards

> Maintained by Deep PTC in DeepSeek Harness: edit in a Deep PTC conversation, view 特点卡片 / Project cards.
> User-approved settings guide this project. Features and requirements are records that can be checked and corrected.

## 构建环境与验收基线
<!-- card id=c1 kind=setting category=stack rev=1 updated=2026-12-01T15:25:51.574Z -->

- **R1** 本机无全局 cargo，所有 Rust 命令在项目内 .tools 工具链下执行：先设 CARGO_HOME=$PWD\.tools\cargo、RUSTUP_HOME=$PWD\.tools\rustup、PATH 前置 .tools\cargo\bin、TMP/TEMP=$PWD\.tools\tmp，并加 `rustup run stable-gnu` 前缀与 `--offline`；不设 CC/AR/LINKER。
- **R2** 任何改动完成前必须全绿：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（基线 196 通过）、`cd web && pnpm exec tsc --noEmit`。未跑过的检查不得报为已通过。
- **R3** 改动前端后必须 `cd web && pnpm exec vite build` 再 `cargo build`，rust-embed 才会嵌入新 static/；只跑 vite build 页面不变。
- **R4** `cargo build --release` 前先停掉运行中的 bili-routine-rs 进程，否则 exe 被占用无法替换。


## Completed tasks / 已完成任务
<!-- card id=tasks kind=tasks rev=1 updated=2026-12-01T15:36:35.238Z -->

- **T1** [done] 初始化 git 仓库，提交全部应纳入的文件，推送到 https://github.com/YlovexLN/bili-r — 初始化 git 仓库，166 文件提交并推送到 GitHub main（0344df1）；.gitignore 补充忽略 config.toml，密钥/数据/缓存均未入库。 (12/01)
