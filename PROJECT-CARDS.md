<!-- deep-ptc:project-cards v1 next=T23 -->
# Project cards

> Maintained by Deep PTC in DeepSeek Harness: edit in a Deep PTC conversation, view 特点卡片 / Project cards.
> User-approved settings guide this project. Features and requirements are records that can be checked and corrected.

## 构建环境与验收基线
<!-- card id=c1 kind=setting category=stack rev=2 updated=2026-12-12T15:08:48.474Z -->

- **R1** 本机无全局 cargo，所有 Rust 命令在项目内 .tools 工具链下执行：先设 CARGO_HOME=$PWD\.tools\cargo、RUSTUP_HOME=$PWD\.tools\rustup、PATH 前置 .tools\cargo\bin、TMP/TEMP=$PWD\.tools\tmp，并加 `rustup run stable-gnu` 前缀与 `--offline`；不设 CC/AR/LINKER。
- **R2** 验收默认交给 GitHub Actions：推送后由 CI 跑 fmt / clippy / test / release build / 前端产物同步 / Docker 构建，以 CI 结果为准。本机默认不跑整套验收；只有用户明确要求（例如查看前端效果）或需要复现本机专属问题时才执行，且未跑过的检查不得报为已通过。
- **R3** 改动前端后必须 `cd web && pnpm exec vite build` 再 `cargo build`，rust-embed 才会嵌入新 static/；只跑 vite build 页面不变。
- **R4** `cargo build --release` 前先停掉运行中的 bili-routine-rs 进程，否则 exe 被占用无法替换。
- **R10** 有 fl_bash 时优先用它执行命令（UTF-8 处理更稳），没有才用 PowerShell；Get-Content 必须带 -Encoding UTF8；不假设系统默认编码是 UTF-8；PowerShell 读写中文文件优先 [System.IO.File]::ReadAllText。


## Completed tasks / 已完成任务
<!-- card id=tasks kind=tasks rev=22 updated=2026-12-12T15:39:29.697Z -->

- **T1** [done] 初始化 git 仓库，提交全部应纳入的文件，推送到 https://github.com/YlovexLN/bili-r — 初始化 git 仓库，166 文件提交并推送到 GitHub main（0344df1）；.gitignore 补充忽略 config.toml，密钥/数据/缓存均未入库。 (12/01)
- **T2** [done] 把「直播签到」和「直播间弹幕」不再作为独立任务列出，归并到直播粉丝牌功能下，因为要签到/发弹幕的直播间就是按账号已有粉丝 — 直播任务并入粉丝牌并推送：任务 10→8，新增按粉丝牌房间发弹幕与点赞，2 个提交推到 GitHub main（8c84e53）。 (12/02)
- **T3** [done] 新增一条项目规则：测试生成的文件/代码/文本只能生成在项目文件夹内。 — 规则已落地：AGENTS.md 新增硬性约束第 14 条与独立小节，测试改用项目内临时目录，清理 .tools 残留 166MB。 (12/09)
- **T4** [done] 启动 bili-routine-rs 让用户在 WebUI 里看到实际界面。 — 按钮内图标默认尺寸从 24px 修为 16px（button.tsx 增加 [&_svg:not([class*=size-])]:size-4），release 已重建重启。 (12/09)
- **T5** [done] 顶部「bili-routine-rs 工作台」这行面包屑去掉，只保留页面标题（如「总览」），并重新排版该区域。 — 前端视觉升级：重做设计令牌与 8 个组件，7 页 × 亮暗 14 张截图，对比度全部达标（正文 16.57/17.62，主按钮 4.55）。 (12/09)
- **T6** [done] 修侧边栏底部三块排版与设置页标签图标过大问题。 — 侧边栏底部三块左边缘对齐到 20px、hover 改轻提亮、源码链接指向真实仓库；TabsTrigger 图标 24→16px，亮暗截图验证。 (12/09)
- **T7** [done] 确认「给每个牌子直播间点赞」功能是否真的做完、能不能用，并给出证据。 — 确认点赞功能代码完整（接口/编排/配置/UI/测试），但从未用真实账号验证成功点赞。 (12/09)
- **T8** [done] 「单次最多点亮」这个配置项没意义，去掉它，点亮行为固定为全部未点亮牌子。 — 移除「单次最多点亮」：Rust/前端/模板/README/测试同步，点亮固定为全部未点亮；旧配置带该字段仍可加载。 (12/09)
- **T9** [done] 关闭正在运行的 bili-routine-rs 进程并重新启动。 — 进程已关闭并重启：旧 PID 15884 退出、端口释放，新 PID 12944 启动，健康检查 ok。 (12/09)
- **T10** [done] 用户询问 WebUI 访问令牌是多少，需要确认当前生效的令牌。 — 确认令牌明文存于 config.toml 第 9 行 [web] token，长度 11；harness 脱敏使我看不到明文，已告知用户自行查看与重置方式。 (12/09)
- **T11** [done] 登录页去掉「扫码」和「Cookie」两个标签页，只保留令牌登录。 — 登录页只剩令牌登录（0 个标签）；扫码/Cookie 迁到账号管理页的添加账号对话框（2 个标签实测可用）；界面许可证显示 AGPL-3.0。 (12/09)
- **T12** [done] 用户填了 config.toml 里的令牌却提示「令牌错误」，需查清原因。 — 定位并修复登录 401：前端把 /auth 拼成了 /api/auth（client 自动加 /api 前缀），后端无此路由。加 rootPath 选项后登录实测 200 并跳转首页。 (12/09)
- **T13** [done] 换成新的 logo.png（旧图背景不透明）。 — 换用透明底新 logo：重生成 icon-128/256、favicon.ico、favicon-32、apple-touch；侧边栏与登录页实测显示正常，服务已重启。 (12/09)
- **T14** [done] 关闭正在运行的 bili-routine-rs 进程，用户要关机。 — 进程已关闭（PID 15632 退出，端口 23386 释放），无残留 Chrome 进程，可安全关机。 (12/09)
- **T15** [done] logo 图标不做裁切，改为整张图等比缩放。 (12/12)
- **T16** [done] 登录页 logo 去掉边框与描边、去掉圆角外框，直接显示透明背景原图。 (12/12)
- **T17** [done] 删除侧边栏品牌区的中文副标题，统一使用项目英文名 bili-routine-rs。 (12/12)
- **T18** [done] 删除所有页面 PageHeader 的 description 说明文字。 (12/12)
- **T19** [done] 把当前工作区的改动提交并推送到 origin/main。 (12/12)
- **T20** [done] 删除 docs/ 下 17 张旧界面截图，用当前界面重拍 4 张替换 README 展示。 (12/12)
- **T21** [done] 提交并推送本次仓库整理的改动。 (12/12)
- **T22** [done] 把当前工作区剩余的改动提交并推送。 (12/12)


## 测试产物与临时文件
<!-- card id=c2 kind=setting category=conventions rev=1 updated=2026-12-09T12:13:45.758Z -->

- **R5** 测试/调试产生的文件、脚本、文本只能写在项目目录内（优先 `.tools/`、`target/`），禁止写到系统临时目录、用户目录等项目外位置；Rust/Node 的 TMP/TEMP 统一指向 `$PWD\.tools\tmp`。
- **R6** 测试代码用 `tests/support.rs` 的 `project_temp_dir()`，不要直接调用 `tempfile::tempdir()`（后者会落到系统临时目录）。TempDir 的 Drop 保证一次性产物自动清理。
- **R7** 一次性产物（冒烟数据库、单次验证脚本、临时提交信息、构建日志、无头浏览器配置目录）测试结束立即删除，不得留在工作区过夜。
- **R8** 可复用产物（工具链、历史截图、基线数据）可保留，但必须放在项目内固定位置并能说明用途；说不清用途的一律按一次性删除。
- **R9** 冒烟测试不得指向真实 `config.toml` 与 `data/bili.db`，必须用独立配置路径与数据库文件，避免测试值覆盖用户配置。
