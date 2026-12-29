#!/usr/bin/env bash
# Native PostgreSQL and Mailpit for Macs without a running Docker daemon.
set -euo pipefail
umask 077
root="$(pwd)/.local"
mkdir -p "$root"
export PATH="$root/node_modules/@embedded-postgres/darwin-arm64/native/bin:/opt/homebrew/opt/libpq/bin:$PATH"
if [[ "$1" == "stop" ]]; then
  if pg_ctl -D "$root/db" status >/dev/null; then pg_ctl -D "$root/db" stop -m fast; fi
  if [[ -f "$root/mailpit.pid" ]]; then
    pid=$(cat "$root/mailpit.pid")
    if ps -p "$pid" -o command= | grep -q 'mailpit --listen 127.0.0.1:8025 --smtp 127.0.0.1:1025'; then kill "$pid"; fi
  fi
  exit 0
fi
for binary in initdb pg_ctl createdb psql mailpit; do
  command -v "$binary" >/dev/null || { echo "Native development requires $binary on PATH" >&2; exit 1; }
done
if [[ ! -e "$root/db/PG_VERSION" ]]; then
  printf '%s\n' "${POSTGRES_PASSWORD:?Run just setup first}" > "$root/pg.secret"
  initdb -D "$root/db" -U lumina --pwfile="$root/pg.secret" --locale=C --encoding=UTF8 --auth-local=scram-sha-256 --auth-host=scram-sha-256
fi
if ! pg_ctl -D "$root/db" status >/dev/null; then
  pg_ctl -D "$root/db" -l "$root/pg.log" -o "-h 127.0.0.1 -p 55433 -k ''" start
fi
export PGHOST=127.0.0.1 PGPORT=55433 PGUSER=lumina PGPASSWORD=$(cat "$root/pg.secret")
for db in lumina_test lumina_v2; do
  if [[ $(psql postgres -XAt -v ON_ERROR_STOP=1 -c "select count(*) from pg_database where datname='$db'") == 0 ]]; then createdb "$db"; fi
done
if ! curl -fsS http://127.0.0.1:8025/api/v1/messages >/dev/null 2>&1; then
  nohup mailpit --listen 127.0.0.1:8025 --smtp 127.0.0.1:1025 </dev/null >"$root/mailpit.log" 2>&1 &
  echo $! >"$root/mailpit.pid"
fi
