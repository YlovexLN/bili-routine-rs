# 许可证规则（AGPL-3.0-only）

本项目以 **GNU Affero General Public License v3.0 only** 发布。
仓库根目录 `LICENSE` 必须是 AGPL-3.0 全文，任何情况下都不得替换为其他许可证。

## 1. 基本义务

- 分发（Docker 镜像、二进制、源码包）时必须附带 `LICENSE` 全文与版权声明。
- 修改后的版本必须以 AGPL-3.0-only 授权，并显著说明“你修改了什么、什么时候修改的”。
- 不得增加额外限制（例如禁止商用、要求署名才能使用等与 AGPL 冲突的条款）。

## 2. 第 13 条：通过网络提供服务

修改本项目并通过网络向用户提供服务（例如自己部署公网 WebUI）时：

- 必须向**所有**通过网络交互的用户提供机会，获取你运行版本的**完整对应源码**（Corresponding Source）。
- 提供方式必须免费、可通过网络服务器获取（例如：页面页脚的“源码”链接指向你部署版本的源码仓库/归档）。
- 只链接回上游仓库而用户实际运行的是你的修改版，**不满足**第 13 条。

本项目页面已放置“源码与文档”入口（侧边栏底部，见 `web/src/components/layout/AppSidebar.tsx`），
部署者必须把它替换为自己部署版本的源码地址，或另行提供等价的源码获取入口。

## 3. 源码中的声明

- `src/lib.rs` 头部保留 AGPL 版权与许可声明，不得删除。
- 新增 `.rs` 文件建议至少包含：
  `// SPDX-License-Identifier: AGPL-3.0-only`
- 不得移除页脚、README 中的许可证说明。
- Docker 镜像中不包含源码是允许的，但第 13 条的“网络服务提供源码”义务依然存在。

## 4. README 要求

README 必须包含以下内容，且不得弱化：

1. 一句明确声明：“本项目以 AGPL-3.0 授权。如果你修改本项目并通过网络向用户提供服务，必须依据 AGPL 第 13 条向这些用户提供修改后的源代码。”
2. 免责声明：非官方项目，仅用于个人学习与账号日常任务，遵守 B 站服务条款，风险自负。
3. 指向 `LICENSE` 的链接与许可证全名。

## 5. CI 校验

`.github/workflows/ci.yml` 的 `agent-assets` 任务会检查：

- `LICENSE` 存在；
- 含 `GNU AFFERO GENERAL PUBLIC LICENSE`；
- 含 `Version 3`；
- 含 `GNU Affero General Public License`。

修改 LICENSE 或 CI 校验规则时，必须在 PR 中说明原因。

## 6. 依赖许可证

新增依赖必须与 AGPL-3.0 兼容（MIT / Apache-2.0 / BSD / ISC / MPL-2.0 / Unlicense 一般可接受）。
引入 GPL-2.0-only、SSPL、BUSL 等不兼容许可证的依赖会被 CI/审查拒绝。
