set dotenv-load
set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

setup:
    #!/usr/bin/env bash
    set -euo pipefail
    umask 077
    if [[ ! -e .env ]]; then
      sed -e "s/REPLACE_DB/$(openssl rand -hex 24)/g" -e "s/REPLACE_S3/$(openssl rand -hex 24)/g" .env.example >.env
    fi
    rustup target add wasm32-unknown-unknown
    command -v trunk >/dev/null || cargo install trunk --locked
    cargo fetch --locked

services:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ "${LUMINA_NATIVE:-0}" = 1 ]]; then
      bash infrastructure/native.sh start
    else
      docker compose --env-file .env -f infrastructure/local.yaml up -d --wait postgres mailpit storage
      docker compose --env-file .env -f infrastructure/local.yaml run --rm bucket
    fi

build-api:
    cargo build --locked -p lumina-api

migrate: build-api
    cd apps/api && ../../target/debug/lumina-api db migrate -e development

seed: migrate
    cd apps/api && ../../target/debug/lumina-api db seed -e development

api: build-api
    cd apps/api && ../../target/debug/lumina-api start --server-and-worker -e development

web:
    cd apps/web && trunk serve --port 5318

web-bundle:
    cd apps/web && trunk build --release --locked --dist ../../.local/web-image/site
    python3 infrastructure/web-bundle.py

images: web-bundle
    docker build -t lumina-api:local -f infrastructure/api.Dockerfile .
    docker build -t lumina-web:local -f infrastructure/web.Dockerfile .local/web-image

dev: services build-api
    #!/usr/bin/env bash
    set -euo pipefail
    (cd apps/api && exec ../../target/debug/lumina-api start --server-and-worker -e development) &
    api=$!
    trap 'kill "$api" 2>/dev/null || true' EXIT
    for i in {1..60}; do
      if curl -fsS http://127.0.0.1:5150/health/ready >/dev/null 2>&1; then break; fi
      kill -0 "$api"
      sleep 1
    done
    curl -fsS http://127.0.0.1:5150/health/ready >/dev/null
    just web

mac:
    cd apps/apple && swift run LuminaMac

schema:
    cargo run --locked -q -p lumina-contracts --features schema --bin openapi > contracts/openapi.json

check:
    cargo fmt --all -- --check
    cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
    cargo run -q --locked -p lumina-contracts --features schema --bin openapi | diff -u contracts/openapi.json -

test: build-api
    cd apps/api && ../../target/debug/lumina-api db migrate -e test
    PATH="$PATH:/opt/homebrew/opt/libpq/bin" psql "$TEST_DATABASE_URL" -X -v ON_ERROR_STOP=1 -f migrations/tests/constraints.sql
    PATH="$PATH:/opt/homebrew/opt/libpq/bin" psql "$TEST_DATABASE_URL" -X -v ON_ERROR_STOP=1 -f migrations/tests/journal.sql
    cargo test --locked --workspace --all-features

observability:
    docker compose --env-file .env -f infrastructure/local.yaml --profile observability up -d telemetry

journey: build-api
    cd apps/api && ../../target/debug/lumina-api db migrate -e test
    cargo test --workspace --all-features --locked --test journey -- --ignored
    cargo test --workspace --all-features --locked --test task_journey -- --ignored

restore-test:
    bash infrastructure/restore-test.sh

down:
    if [[ "${LUMINA_NATIVE:-0}" = 1 ]]; then bash infrastructure/native.sh stop; else docker compose --env-file .env -f infrastructure/local.yaml --profile observability down; fi
