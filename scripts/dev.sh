#!/bin/sh
# Local start without OIDC: /auth/login signs in directly. Development only.
# A fresh data directory is filled with demo data; delete it to start over.
set -e
cd "$(dirname "$0")/.."
[ -d web/node_modules ] || (cd web && pnpm install)
(cd web && pnpm build)
PORT="${PORT:-8080}"
export JO_DEV_LOGIN=1 JO_DATA_DIR="${JO_DATA_DIR:-data}" JO_BASE_URL="http://localhost:$PORT" JO_LISTEN="127.0.0.1:$PORT"
if [ $# -eq 0 ] && [ ! -f "$JO_DATA_DIR/jo.db" ]; then
  (
    until curl -fs -o /dev/null "$JO_BASE_URL/healthz"; do sleep 0.5; done
    scripts/demo-data.sh "$JO_BASE_URL"
  ) &
fi
exec cargo run -- "$@"
