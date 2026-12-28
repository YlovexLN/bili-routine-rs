#!/usr/bin/env bash
# 仓库资产自检：AGENTS.md / .agents/ / LICENSE 与真实凭据扫描。
# CI 的 agent-assets 任务与本地执行的是同一份脚本。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

fail() {
    echo "::error::$1" >&2
    exit 1
}

# ---- 1. AGENTS.md ----
test -f AGENTS.md || fail '缺少仓库根目录 AGENTS.md'
grep -q '.agents/rules/' AGENTS.md || fail 'AGENTS.md 必须用相对路径引用 .agents/rules/'
grep -q '.agents/checklists/' AGENTS.md || fail 'AGENTS.md 必须用相对路径引用 .agents/checklists/'
for section in '常用命令' '安全' '许可证' 'Agent 工作流' '完成定义'; do
    grep -q "$section" AGENTS.md || fail "AGENTS.md 缺少章节：$section"
done

# ---- 2. .agents 结构 ----
for dir in .agents/rules .agents/checklists; do
    test -d "$dir" || fail "缺少目录 $dir"
    count=$(find "$dir" -maxdepth 1 -name '*.md' -size +0 | wc -l)
    test "$count" -ge 1 || fail "$dir 没有非空 Markdown 规则文件"
done
for file in .agents/README.md .agents/rules/rust.md .agents/rules/security.md \
            .agents/rules/bilibili-api.md .agents/rules/license.md \
            .agents/rules/communication.md \
            .agents/prompts/implement-task.md \
            .agents/checklists/release.md .agents/checklists/security.md; do
    test -s "$file" || fail "缺少或为空：$file"
done

# ---- 3. LICENSE ----
test -f LICENSE || fail '缺少 LICENSE'
grep -q 'GNU AFFERO GENERAL PUBLIC LICENSE' LICENSE || fail 'LICENSE 不是 AGPL 全文'
grep -q 'Version 3' LICENSE || fail 'LICENSE 缺少 Version 3 标识'
grep -q 'GNU Affero General Public License' LICENSE || fail 'LICENSE 缺少 AGPL 标识'

# ---- 4. 凭据与禁提交文件 ----
# 本地可能已有 target/、node_modules/ 与 .tools/，扫描时排除以保持速度与准确。
SKIP_DIRS=(--exclude-dir=.git --exclude-dir=target --exclude-dir=node_modules --exclude-dir=.tools)
if grep -rInE 'SESSDATA=[0-9A-Za-z%_,]{16,}' "${SKIP_DIRS[@]}" .; then
    fail '疑似真实 SESSDATA'
fi
if grep -rInE 'bili_jct=[0-9a-f]{24,}' "${SKIP_DIRS[@]}" .; then
    fail '疑似真实 bili_jct'
fi
tracked=$(git ls-files)
if grep -qE '(^|/)\.env$' <<<"$tracked"; then
    fail '不允许提交 .env'
fi
if grep -qE '(^|/)config\.toml$' <<<"$tracked"; then
    fail 'config.toml 是本地运行时配置，不允许提交（只提交 config.example.toml）'
fi
if grep -rInE '^\s*ENCRYPTION_KEY\s*=' --include='*.toml' "${SKIP_DIRS[@]}" .; then
    fail '配置文件里不得出现 ENCRYPTION_KEY，它只能来自环境变量'
fi

echo "资产自检通过：AGENTS.md / .agents / LICENSE / 凭据扫描"
