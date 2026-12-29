#!/bin/sh
# Local start without OIDC: /auth/login signs in directly. Development only.
set -e
cd "$(dirname "$0")/.."
[ -d web/node_modules ] || (cd web && pnpm install)
(cd web && pnpm build)
JO_DEV_LOGIN=1 JO_DATA_DIR=data JO_BASE_URL="http://localhost:${PORT:-8080}" JO_LISTEN="127.0.0.1:${PORT:-8080}" exec cargo run -- "$@"
