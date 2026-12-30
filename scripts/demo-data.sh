#!/bin/sh
# Fills a running development server with demo senders and messages.
# Needs JO_DEV_LOGIN=1 on the server. scripts/dev.sh runs this on a fresh data directory.
set -e
BASE="${1:-http://localhost:8080}"
JAR="$(mktemp)"
trap 'rm -f "$JAR"' EXIT

curl -fsS -o /dev/null -c "$JAR" "$BASE/auth/login"

# app METHOD PATH [JSON]: a call as the signed-in owner.
app() {
  if [ -n "$3" ]; then
    curl -fsS -b "$JAR" -X "$1" -H 'x-jo: 1' -H 'content-type: application/json' -d "$3" "$BASE$2"
  else
    curl -fsS -b "$JAR" -X "$1" -H 'x-jo: 1' "$BASE$2"
  fi
}

# sender NAME STREAM: creates a sender and prints its token.
sender() {
  app POST /api/app/senders "{\"name\":\"$1\",\"streams\":[\"$2\"]}" | sed -n 's/.*"token":"\([^"]*\)".*/\1/p'
}

# send TOKEN JSON: sends a message and prints its id.
send() {
  curl -fsS -H "Authorization: Bearer $1" -H 'content-type: application/json' -d "$2" "$BASE/api/v1/messages" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p'
}

# answer ID JSON: answers a message from the app, so it moves to the history.
answer() {
  app POST "/api/app/messages/$1/answer" "$2" >/dev/null
}

AGENT="$(sender deploy-agent agents)"
GRAFANA="$(sender grafana server)"
BACKREST="$(sender backrest backups)"
RENOVATE="$(sender renovate updates)"
FRIGATE="$(sender frigate cameras)"

# History
id="$(send "$AGENT" '{"stream":"agents","title":"Roll back the last deploy?","buttons":["Keep","Roll back!"]}')"
answer "$id" '{"answer_id":"demo-1","action":"Keep"}'
id="$(send "$FRIGATE" '{"stream":"cameras","title":"Who was at the door?","select":["Courier","Neighbour","Nobody"]}')"
answer "$id" '{"answer_id":"demo-2","selected":["Courier"]}'
id="$(send "$GRAFANA" '{"stream":"server","title":"Disk latency back to normal","value":"4 ms"}')"
answer "$id" '{"answer_id":"demo-3"}'
id="$(send "$GRAFANA" '{"stream":"server","title":"High memory use on db-01","value":"88 %"}')"
curl -fsS -o /dev/null -X POST -H "Authorization: Bearer $GRAFANA" "$BASE/api/v1/messages/$id/resolve"
send "$AGENT" '{"stream":"agents","title":"Run the migration now?","buttons":["Later","Run"],"expires_in":"1s"}' >/dev/null

# Inbox: questions, the one that has waited longest is on top of the stack
send "$AGENT" '{"stream":"agents","title":"Restart the web server?","text":"nginx on **web-01** has been answering slowly for ten minutes: p95 latency is 2.4 s and 3 % of requests fail.\n\nA restart takes about twenty seconds.","buttons":["No","Restart!"],"expires_in":"15m","link":"https://grafana.example.com/d/web"}' >/dev/null
send "$BACKREST" '{"stream":"backups","title":"Which snapshots can go?","text":"The backup disk is 94 % full.","select":["2026-05 · 40 GB","2026-06 · 39 GB","2026-07 · 41 GB","2026-08 · 43 GB"],"multiple":true}' >/dev/null
send "$RENOVATE" '{"stream":"updates","title":"When should updates be installed?","select":["Tonight","At the weekend","Not at all"]}' >/dev/null
send "$AGENT" '{"stream":"agents","title":"What should the new stack be called?","input":true}' >/dev/null

# Inbox: for your information
send "$RENOVATE" '{"stream":"updates","title":"jellyfin 10.11 available","value":"10.11"}' >/dev/null
send "$RENOVATE" '{"stream":"updates","title":"immich 1.140 available","value":"1.140"}' >/dev/null
send "$FRIGATE" '{"stream":"cameras","title":"Motion at the front door","text":"A person was detected at 14:02."}' >/dev/null
send "$BACKREST" '{"stream":"backups","title":"Nightly backup finished","value":"12 GB"}' >/dev/null
send "$GRAFANA" '{"stream":"server","title":"Cache pool almost full","value":"91 %","priority":"high","text":"`cache` on **nas-01** is at 91 %. At this rate it is full in about six days."}' >/dev/null

echo "Demo data loaded into $BASE"
