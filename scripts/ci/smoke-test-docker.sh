#!/usr/bin/env bash
# 容器冒烟测试：启动镜像，检查健康、/config 与 /data 落盘、登录与设置页保存。
# 依赖 docker、curl、jq；容器与命名卷在退出时（无论成败）清理。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

IMAGE="${IMAGE:-bili-routine-rs:ci}"
CONTAINER="${CONTAINER:-bili-routine-rs-ci}"
PORT="${PORT:-18686}"
WEBUI_TOKEN="${WEBUI_TOKEN:-ci-webui-token-placeholder}"

command -v docker >/dev/null || { echo "::error::缺少 docker" >&2; exit 1; }
command -v curl >/dev/null || { echo "::error::缺少 curl" >&2; exit 1; }
command -v jq >/dev/null || { echo "::error::缺少 jq（用于解析接口 JSON）" >&2; exit 1; }

mkdir -p "$ROOT/.tools"
WORK_DIR="$(mktemp -d "$ROOT/.tools/ci-smoke.XXXXXX")"
cleanup() {
    docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
    docker volume rm -f ci-config ci-data >/dev/null 2>&1 || true
    rm -rf "$WORK_DIR"
}
trap cleanup EXIT

docker run -d --name "$CONTAINER" \
    -p "${PORT}:23386" \
    -v ci-config:/config \
    -v ci-data:/data \
    -e "WEBUI_TOKEN=$WEBUI_TOKEN" \
    "$IMAGE" >/dev/null

healthy=0
for _ in $(seq 1 30); do
    if curl -fsS "http://127.0.0.1:${PORT}/healthz"; then
        healthy=1
        break
    fi
    sleep 2
done
if [ "$healthy" -ne 1 ]; then
    echo "::error::容器在 60 秒内未通过 /healthz 健康检查" >&2
    docker logs "$CONTAINER" >&2 || true
    exit 1
fi
curl -fsS "http://127.0.0.1:${PORT}/api/health" >/dev/null

# /config 与 /data 都是命名卷：首次启动已自动生成 config.toml 与 encryption.key
docker cp "$CONTAINER:/config/config.toml" "$WORK_DIR/config.toml"
test -s "$WORK_DIR/config.toml"
docker cp "$CONTAINER:/data/encryption.key" "$WORK_DIR/encryption.key"
test -s "$WORK_DIR/encryption.key"

# 用容器内的令牌登录，走一次设置页保存，确认默认部署可写配置
TOKEN=$(docker inspect "$CONTAINER" --format '{{range .Config.Env}}{{println .}}{{end}}' | sed -n 's/^WEBUI_TOKEN=//p')
curl -fsS -c "$WORK_DIR/cookies" -X POST "http://127.0.0.1:${PORT}/auth" \
    -H 'Content-Type: application/json' -d "{\"token\":\"$TOKEN\"}" > "$WORK_DIR/auth.json"
CSRF=$(jq -r '.csrf // empty' "$WORK_DIR/auth.json")
test -n "$CSRF" || { echo "::error::登录响应缺少 csrf" >&2; exit 1; }
curl -fsS -b "$WORK_DIR/cookies" "http://127.0.0.1:${PORT}/api/settings" -o "$WORK_DIR/settings.json"
jq '.data.settings' "$WORK_DIR/settings.json" > "$WORK_DIR/body.json"
test -s "$WORK_DIR/body.json"
CODE=$(curl -s -o /dev/null -w '%{http_code}' -b "$WORK_DIR/cookies" -X POST \
    "http://127.0.0.1:${PORT}/api/settings" \
    -H 'Content-Type: application/json' -H "X-CSRF-Token: $CSRF" \
    --data-binary @"$WORK_DIR/body.json")
test "$CODE" = "200" || { echo "::error::保存设置返回 $CODE" >&2; exit 1; }

docker logs "$CONTAINER"
echo "容器冒烟测试通过"
