#!/usr/bin/env bash
# Check a local logical restore in isolation. Never connect a worker or send mail from the restored database.
set -euo pipefail
export PATH="$PATH:/opt/homebrew/opt/libpq/bin"
source_url="${TEST_DATABASE_URL:?Expected a local TEST_DATABASE_URL}"
if [[ ! "$source_url" =~ ^postgres(ql)?://([a-zA-Z0-9._-]+(:[a-zA-Z0-9._-]+)?@)?(localhost|127\.0\.0\.1)(:[0-9]+)?/[a-zA-Z0-9_]+_test$ ]]; then
  echo "Refusing any database other than a local *_test database." >&2
  exit 1
fi
name="lumina_restore_$(openssl rand -hex 8)"
target="${source_url%/*}/$name"
createdb --maintenance-db="$source_url" "$name"
trap 'dropdb --maintenance-db="$source_url" "$name"' EXIT
start=$SECONDS
counts='SELECT (SELECT count(*) FROM users), (SELECT count(*) FROM tasks), (SELECT count(*) FROM entries),
  (SELECT count(*) FROM projects), (SELECT count(*) FROM focus_sessions), (SELECT count(*) FROM seaql_migrations),
  (SELECT count(*) FROM journal_assets), (SELECT count(*) FROM journal_asset_refs),
  (SELECT count(*) FROM journal_links), (SELECT count(*) FROM journal_templates),
  (SELECT count(*) FROM journal_revisions), (SELECT count(journal_preview) FROM entries),
  (SELECT count(*) FROM tasks WHERE in_progress), (SELECT count(*) FROM tasks WHERE completed)'
before=$(psql -XAt -v ON_ERROR_STOP=1 "$source_url" -c "$counts")
# New pg_dump versions emit this session setting even against a pre-17
# source. Limit the compatibility edit to the header, never application data.
pg_dump --no-owner --no-privileges --format=plain "$source_url" |
  sed '1,25{ /^SET transaction_timeout = 0;$/d; }' |
  psql -Xq --single-transaction --set=ON_ERROR_STOP=1 --dbname="$target" --file=- >/dev/null
after=$(psql -XAt -v ON_ERROR_STOP=1 "$target" -c "$counts")
if [[ "$before" != "$after" ]]; then
  echo "Restored counts differ. Check for concurrent test writes." >&2
  exit 1
fi
psql -X -v ON_ERROR_STOP=1 "$target" -f migrations/tests/constraints.sql
psql -X -v ON_ERROR_STOP=1 "$target" -f migrations/tests/journal.sql
echo "Restored core table counts and verified relational constraints in $((SECONDS - start)) s."
