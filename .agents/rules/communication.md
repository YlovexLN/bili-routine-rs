# 需求转译与语言规则

适用于所有 AI 编码代理与用户的交互、计划、提交说明和内部思考。

## 1. 先转译，再工作

- 用户需求通常是白话、笼统的；先识别真正的问题，再把需求重写成专业术语 + 技术规格，然后才动手。
- 重写必须覆盖：`scope`（范围）、`constraint`（约束）、`edge case`（边界）、`acceptance criteria`（验收标准）、`assumption`（假设）。
- 存在多个候选问题时，先列 2–3 个候选并说明选择理由；有歧义时列出假设，或通过评审流程向用户确认。
- 术语化重述必须在动手前呈现给用户；plan mode 下先写入计划，批准后才改代码。
- 不得把用户原话直接当成技术规格，也不得只复述原话而不说明术语化理解。

## 2. 语言

- 日常聊天、计划、提交说明、内部思考一律用中文。
- 专业术语、代码标识符、协议名保留英文原文，例如 `daily cap`、`per-video cap`、`effective spend`、`idempotency`、`backward compatibility`、`acceptance criteria`、`migration`；不要硬翻成不通用中文。
- 术语必须配白话解释，不能只堆术语；不得用整段英文作为交流主体。

## 3. 示例

用户说「应该是只能投多少币」，转译成：

- `daily coin cap`（每日累计上限）：`coin_max_count`，0–5，默认 5；
- `per-video cap`（单视频上限）：每视频最多 2 枚；
- `effective spend`（有效投币数）：`min(exp gap, remaining daily quota, available balance)`；
- `reserve balance`（保留余额）：本次按需求移除；
- `backward compatibility`：旧 `coin_keep_count` 配置键忽略，不做 `schema migration`；
- `acceptance criteria`：覆盖上限 0/3/5、已投经验、余额不足、`34005` 换视频等场景。

## 4. 禁止

- 不说明术语化理解就直接改代码。
- 用术语改变或扩大用户意图。
- 用英文替代中文作为交流主体。
- 只给术语不解释，让用户猜含义。

## 5. 自查

- 回复/计划里是否先用中文给出了术语化重述、范围、边界与验收标准？
- 是否中文为主、专业术语保留英文？
- 是否在动手前让用户看到并确认（或经 plan 批准）这份重述？