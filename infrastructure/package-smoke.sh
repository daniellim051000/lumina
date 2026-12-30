#!/usr/bin/env bash
# Test production packaging with an isolated loopback database and SMTP sink.
# Docker mode targets Linux CI. Native mode accepts the same bundle and locally built binaries.
set -euo pipefail
umask 077
dir=$(mktemp -d)
run="lumina-ci-$(openssl rand -hex 6)"
export LOCO_ENV=test BINDING=127.0.0.1 PORT=5160 WEB_PORT=5320 WEB_BIND=127.0.0.1
export MAIL_MODE=mailpit MAILPIT_HOST=127.0.0.1 UPLOADS_DIR=/tmp/lumina-test-uploads
export APP_ORIGIN="http://127.0.0.1:$WEB_PORT" API_UPSTREAM="127.0.0.1:$PORT"
unset OTEL_EXPORTER_OTLP_ENDPOINT
mode=${1:-docker}
cleanup() {
  if [[ $mode = docker ]]; then
    for container in web worker api; do
      docker rm -f "$run-$container" >/dev/null 2>&1 || true
    done
  else
    for pid in ${web_pid:-} ${worker_pid:-} ${api_pid:-}; do
      kill "$pid" 2>/dev/null || true
    done
  fi
  rm -f "$dir/cookies" "$dir/api.log" "$dir/worker.log" "$dir/web.log"
  rmdir "$dir"
}
trap cleanup EXIT
for port in "$WEB_PORT" "$PORT"; do
  if curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$port"; then
    echo "Test port $port is already in use." >&2
    exit 1
  fi
done
inbox() {
  curl -fsS --get --data-urlencode 'query=to:demo@lumina.test subject:"Reset your Lumina password"' http://127.0.0.1:8025/api/v1/search | python3 -c 'import json,sys; print(json.load(sys.stdin)["total"])'
}
initial=$(inbox)
if [[ $mode = docker ]]; then
  # No development configuration is baked into either release image.
  opts=(--network host -e LOCO_ENV -e BINDING -e PORT -e TEST_DATABASE_URL -e APP_ORIGIN
    -e UPLOADS_DIR -e MAILPIT_HOST -e MAIL_MODE
    --mount "type=bind,source=$PWD/apps/api/config/test.yaml,target=/app/config/test.yaml,readonly")
  docker run --rm "${opts[@]}" lumina-api:ci db migrate
  docker run --rm "${opts[@]}" lumina-api:ci db seed
  docker run -d --name "$run-api" "${opts[@]}" lumina-api:ci start --no-banner >/dev/null
  docker run -d --name "$run-worker" "${opts[@]}" lumina-api:ci start --worker --no-banner >/dev/null
  docker run -d --name "$run-web" --network host -e API_UPSTREAM -e WEB_PORT -e WEB_BIND lumina-web:ci >/dev/null
elif [[ $mode = native ]]; then
  export UPLOADS_DIR="$PWD/.local/test-uploads" STATIC_ROOT="$PWD/.local/web-image/site"
  bin="$PWD/target/debug/lumina-api"
  (cd apps/api && "$bin" db migrate && "$bin" db seed)
  (cd apps/api && exec "$bin" start --no-banner) >"$dir/api.log" 2>&1 &
  api_pid=$!
  (cd apps/api && exec "$bin" start --worker --no-banner) >"$dir/worker.log" 2>&1 &
  worker_pid=$!
  caddy run --config "$PWD/.local/web-image/Caddyfile" >"$dir/web.log" 2>&1 &
  web_pid=$!
else
  exit 2
fi
curl --retry 12 --retry-all-errors --retry-delay 1 -fsS "$APP_ORIGIN/health/ready" -o /dev/null
curl -fsS "$APP_ORIGIN/" | grep -q TrunkApplicationStarted
post=(curl -fsS -H "Origin: $APP_ORIGIN" -H 'X-Lumina: 1' -H 'Content-Type: application/json')
"${post[@]}" -c "$dir/cookies" --data '{"email":"demo@lumina.test","password":"LuminaDemo!42"}' "$APP_ORIGIN/api/v1/auth/login" -o /dev/null
curl -fsS -b "$dir/cookies" "$APP_ORIGIN/api/v1/tasks" | python3 -c '
from datetime import datetime
import json, sys
tasks = json.load(sys.stdin)["items"]
assert len(tasks) >= 6
for t in tasks:
    assert isinstance(t["in_progress"], bool)
    assert not (t["completed"] and t["in_progress"])
    assert datetime.fromisoformat(t["created_at"].replace("Z", "+00:00")).tzinfo is not None
'
"${post[@]}" --data '{"email":"demo@lumina.test"}' "$APP_ORIGIN/api/v1/auth/forgot" -o /dev/null
"${post[@]}" -b "$dir/cookies" --data '{}' "$APP_ORIGIN/api/v1/auth/logout" -o /dev/null
for _ in {1..60}; do
  if (( $(inbox) > initial )); then
    echo "Same-origin sign-in, authorized task list, session logout and separate worker delivery passed."
    exit 0
  fi
  sleep 1
done
echo "The separate worker did not deliver to Mailpit." >&2
exit 1
