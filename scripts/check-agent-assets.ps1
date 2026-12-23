# 检查仓库的 Agent 资产是否符合 CI 的要求（与 .github/workflows/ci.yml 的
# `agent-assets` 任务等价，方便在本地 / VS Code 里一次跑完）。
#
# 用法： pwsh -NoProfile -File scripts/check-agent-assets.ps1

$ErrorActionPreference = 'Stop'
$failed = $false

function Fail($msg) {
    Write-Host "FAIL: $msg" -ForegroundColor Red
    $script:failed = $true
}

function Ok($msg) {
    Write-Host "ok:   $msg" -ForegroundColor Green
}

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    # 1. AGENTS.md
    if (-not (Test-Path 'AGENTS.md')) {
        Fail '缺少仓库根目录 AGENTS.md'
    } else {
        $agents = Get-Content 'AGENTS.md' -Raw -Encoding UTF8
        foreach ($section in @('常用命令', '安全规则', '许可证规则', 'Agent 工作流', '完成定义')) {
            if ($agents -notmatch [regex]::Escape($section)) { Fail "AGENTS.md 缺少章节：$section" }
        }
        if ($agents -notmatch '\.agents/rules/') { Fail 'AGENTS.md 必须用相对路径引用 .agents/rules/' }
        if ($agents -notmatch '\.agents/checklists/') { Fail 'AGENTS.md 必须用相对路径引用 .agents/checklists/' }
        Ok 'AGENTS.md 结构完整'
    }

    # 2. .agents 结构
    $required = @(
        '.agents/README.md',
        '.agents/rules/rust.md',
        '.agents/rules/security.md',
        '.agents/rules/bilibili-api.md',
        '.agents/rules/license.md',
        '.agents/rules/communication.md',
        '.agents/prompts/implement-task.md',
        '.agents/checklists/release.md',
        '.agents/checklists/security.md'
    )
    foreach ($file in $required) {
        if (-not (Test-Path $file) -or (Get-Item $file).Length -eq 0) {
            Fail "缺少或为空：$file"
        }
    }
    foreach ($dir in @('.agents/rules', '.agents/checklists')) {
        $count = (Get-ChildItem $dir -Filter *.md | Where-Object { $_.Length -gt 0 }).Count
        if ($count -lt 1) { Fail "$dir 没有非空 Markdown 文件" }
    }
    if (-not $failed) { Ok '.agents/ 结构完整' }

    # 3. LICENSE
    if (-not (Test-Path 'LICENSE')) {
        Fail '缺少 LICENSE'
    }
    else {
        $license = Get-Content 'LICENSE' -Raw -Encoding UTF8
        if ($license -notmatch 'GNU AFFERO GENERAL PUBLIC LICENSE') { Fail 'LICENSE 不是 AGPL 全文' }
        if ($license -notmatch 'Version 3') { Fail 'LICENSE 缺少 Version 3 标识' }
        if ($license -notmatch 'GNU Affero General Public License') { Fail 'LICENSE 缺少 AGPL 标识' }
        if (-not $failed) { Ok 'LICENSE 为 AGPL-3.0' }
    }

    # 4. 真实凭据扫描
    #    `.env` 允许存在于本地开发机，但不允许被 git 跟踪
    if (Test-Path '.env') {
        $tracked = $false
        if (Test-Path '.git') {
            $null = & git ls-files --error-unmatch .env 2>&1
            $tracked = ($LASTEXITCODE -eq 0)
        }
        if ($tracked) {
            Fail '.env 已被 git 跟踪，必须从仓库中移除'
        }
        else {
            Write-Host 'note: 检测到本地 .env（未被 git 跟踪，仅供本机测试）' -ForegroundColor DarkGray
        }
    }
    $suspicious = @()
    Get-ChildItem -Recurse -File |
        Where-Object { $_.FullName -notmatch '\\(\.git|target|\.tools|node_modules)\\' -and $_.Extension -match '^\.(rs|md|toml|yml|yaml|json|html|css|js|sql|example)$' } |
        ForEach-Object {
            $text = Get-Content $_.FullName -Raw -Encoding UTF8
            if ($text -match 'SESSDATA=[0-9A-Za-z%_,]{16,}') { $suspicious += "疑似 SESSDATA：$($_.FullName)" }
            if ($text -match 'bili_jct=[0-9a-f]{24,}') { $suspicious += "疑似 bili_jct：$($_.FullName)" }
        }
    if ($suspicious.Count -gt 0) { $suspicious | ForEach-Object { Fail $_ } } else { Ok '未发现真实凭据特征' }
}
finally {
    Pop-Location
}

if ($failed) {
    Write-Host "`n检查未通过" -ForegroundColor Red
    exit 1
}
Write-Host "`n全部检查通过" -ForegroundColor Green
exit 0
