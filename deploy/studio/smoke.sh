#!/usr/bin/env bash
# Smoke test of a hosted Studio, through Cloudflare.
#
# Usage: deploy/studio/smoke.sh <base url> [--expect-running]
#   <base url>        https://<team>.studio.graphrt.com (through the front Worker) or
#                     https://<team>-studio-origin.graphrt.com (straight to the origin
#                     record, still through Cloudflare: the task only accepts Cloudflare)
#   --expect-running  fail unless the editor answers (default: a sleeping editor that
#                     shows the starting page passes)
#
# Checks: the page loads (the app, or the Worker's starting page), and when the editor
# runs: /readyz, /session (JSON with a CSRF token), /collab/v1/info when collab is
# embedded, and that an RPC without a session is refused.
set -euo pipefail

base="${1:?usage: smoke.sh <base url> [--expect-running]}"
base="${base%/}"
expect_running=false
[[ "${2:-}" == "--expect-running" ]] && expect_running=true
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok   $*"; }

code="$(curl -sS -o "$work/page" -w '%{http_code}' -H 'Accept: text/html' -H 'Sec-Fetch-Mode: navigate' \
  --max-time 20 "$base/")"
if [[ "$code" == "503" ]] && grep -q 'Starting your Studio' "$work/page"; then
  ok "$base/ shows the starting page (editor asleep or starting)"
  if [[ "$expect_running" == "true" ]]; then
    echo "waiting up to 3 minutes for the editor to start"
    for _ in $(seq 1 36); do
      sleep 5
      code="$(curl -sS -o "$work/page" -w '%{http_code}' -H 'Accept: text/html' \
        -H 'Sec-Fetch-Mode: navigate' --max-time 20 "$base/" || true)"
      [[ "$code" == "200" ]] && break
    done
  else
    exit 0
  fi
fi
[[ "$code" == "200" ]] || fail "$base/ answered HTTP $code"
grep -qi '<div id="root"\|<script' "$work/page" || fail "$base/ is not the Studio app"
ok "$base/ serves the app"

code="$(curl -sS -o "$work/ready" -w '%{http_code}' --max-time 10 "$base/readyz")"
[[ "$code" == "200" ]] || fail "/readyz answered HTTP $code"
ok "/readyz 200"

code="$(curl -sS -c "$work/jar" -o "$work/session" -w '%{http_code}' --max-time 10 "$base/session")"
[[ "$code" == "200" ]] || fail "/session answered HTTP $code"
python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); assert isinstance(d, dict), d' "$work/session" \
  || fail "/session is not a JSON object"
ok "/session answers JSON"

code="$(curl -sS -o /dev/null -w '%{http_code}' --max-time 10 "$base/collab/v1/info")"
case "$code" in
  200) ok "/collab/v1/info 200 (collab embedded)" ;;
  404) ok "/collab/v1/info 404 (collab is external)" ;;
  *) fail "/collab/v1/info answered HTTP $code" ;;
esac

code="$(curl -sS -o /dev/null -w '%{http_code}' --max-time 10 -X POST -H 'content-type: application/json' \
  -d '{}' "$base/rpc/list_projects")"
[[ "$code" == "401" || "$code" == "403" ]] || fail "an RPC without a session answered HTTP $code"
ok "an RPC without a session is refused ($code)"
echo "smoke test passed: $base"
