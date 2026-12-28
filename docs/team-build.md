# 团队协作 · 本地构建说明

本仓库要同时支持两类机器，**动手前先判断自己是哪种**。

## 第一步：判断环境

```powershell
cargo --version      # 能正常输出版本号？
rustup show          # 有 active toolchain 吗？
```

| 结果 | 情况 | 走哪个分支 |
| --- | --- | --- |
| `cargo --version` 正常输出 | **有全局工具链**（大多数机器） | [分支 A](#分支-a有全局工具链) |
| 报「不是内部或外部命令」 | 无全局工具链 | [分支 B](#分支-b只有项目内-tools) |
| 有 `rustup` 但 `rustup show` 显示 `no active toolchain` | **装了一半的残废安装** | 先修好：`rustup default stable-x86_64-pc-windows-gnu` |

> **判断依据必须是 `cargo --version` 真能跑通**，不能只看 `rustup.exe` 文件存不存在。
> 「有 rustup 但没工具链」会让所有 cargo 命令失败——本机就踩过：下载了 1.7 GB 却没生成 shim。

---

## 分支 A：有全局工具链

**不需要设任何环境变量**，直接：

```powershell
cd E:\Code\bili-routine-rs
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

若遇到 `unable to make temporary file: Permission denied`，再补：

```powershell
$env:TMP = "$PWD\.tools\tmp"; $env:TEMP = "$PWD\.tools\tmp"
```

---

## 分支 B：只有项目内 `.tools/`

工具链在项目的 `.tools/`（已 gitignore）：

| 组件 | 位置 |
| --- | --- |
| Rust | `.tools/rustup` + `.tools/cargo` → `stable-x86_64-pc-windows-gnu` |
| 链接器 | **系统 MSYS2 GCC**（`C:\msys64\mingw64\bin`，已在 PATH） |

**每个新 PowerShell 进程都要执行：**

```powershell
cd E:\Code\bili-routine-rs
$env:CARGO_HOME  = "$PWD\.tools\cargo"
$env:RUSTUP_HOME = "$PWD\.tools\rustup"
$env:PATH        = "$PWD\.tools\cargo\bin;$env:PATH"
$env:TMP  = "$PWD\.tools\tmp"    # ← 不设会报 unable to make temporary file: Permission denied
$env:TEMP = "$PWD\.tools\tmp"    # ←
```

命令加 `rustup run stable-gnu` 前缀：

```powershell
rustup run stable-gnu cargo fmt --all -- --check
rustup run stable-gnu cargo clippy --all-targets --offline -- -D warnings
rustup run stable-gnu cargo test --workspace --offline
rustup run stable-gnu cargo build --release --offline
```

**不要设 `CC` / `AR` / `CARGO_TARGET_..._LINKER`** —— 系统 GCC 会被自动发现，
手动指定会覆盖自动探测。环境里有就清掉：

```powershell
Remove-Item Env:CC, Env:AR, Env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER -ErrorAction SilentlyContinue
```

---

## 关于 `--offline`

| 分支 | 是否需要 |
| --- | --- |
| A（全局） | 可加可不加，全局 cargo 能正常联网 |
| B（`.tools/`） | **必须加**，依赖缓存完整，加它避免联网等待 |

新增依赖时（任何分支），先跑一次**不带** `--offline` 的 `cargo fetch`。

---

## 排查构建失败

PowerShell 里 `cargo build 2>&1 | Select-Object -Last N` 会**把编译错误截掉**——
你只看到 `Finished`，容易拿旧产物验证、误以为改动生效。定位错误改用：

```powershell
cargo check -p bili-routine-rs --message-format=short 2>&1 | Select-String 'error|warning:'
```

（分支 B 记得前面加 `rustup run stable-gnu` 和 `--offline`。）

---

## 前端构建（React + Vite + Tailwind v4）

前端产物仍保留在仓库 `static/` 供本地 Rust 构建使用；Docker 镜像构建通过 Node 阶段从 `web/` 现场构建并覆盖，最终镜像不包含 Node。

```powershell
cd web
pnpm add <包名>          # 加依赖用这个，不要全量 pnpm install
pnpm exec tsc --noEmit   # 类型检查
pnpm exec vite build     # 产物 → ../static/
```

**改完前端必须再 `cargo build`**，否则 `rust-embed` 嵌入的还是旧资产。

### Tailwind v4 注意

v4 **没有 `tailwind.config.js`**，主题在 `web/src/index.css` 的 `@theme inline` + `:root`/`.dark` 里。

用了不存在的类名**不报错，只是静默不生成样式**。改完验证产物：

```powershell
$css = Get-Content static\app-*.css -Raw | Select-Object -First 1
@('bg-card','text-muted-foreground','border-border') | ForEach-Object {
  "{0,-24} {1}" -f $_, $(if($css -match [regex]::Escape('.' + $_)){'有'}else{'缺'})
}
```

**不要硬编码颜色**，一律用语义 token（`bg-card` / `text-foreground` / `border-border`），
否则亮暗切换一定出问题。

---

## 注意

- 运行中的服务占用 `target\release\bili-routine-rs.exe`，重建前先
  `Get-Process bili-routine-rs | Stop-Process -Force`
- 默认端口 **23386**；配置 `config/config.toml`（首次启动自动生成）；密钥默认自动生成在 `data/encryption.key`，也可用环境变量 `ENCRYPTION_KEY` 覆盖
- 不要修改 `.tools/`、`target/`、`data/`、`.env`
- 用 Python 脚本改文件，不要用 PowerShell 的 `-replace`（会吃 `$1` 反向引用、破坏中文编码）
- **`.ps1` 脚本必须存为 UTF-8 with BOM** —— PowerShell 5.1 读无 BOM 的 UTF-8 中文文件会按 GBK 解析，报语法错误
