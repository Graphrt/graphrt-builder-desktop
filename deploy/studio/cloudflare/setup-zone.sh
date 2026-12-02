#!/usr/bin/env bash
# One-time (idempotent) zone settings Graphrt Studio needs on the graphrt.com zone:
#
#   1. Authenticated Origin Pulls (zone level): Cloudflare presents its origin-pull client
#      certificate to every origin. Only origins that ask for it (the Studio tasks) check
#      it; other hosts of the zone are unaffected.
#   2. A Configuration Rule "studio-origin-strict" that sets SSL to Full (strict) for the
#      Studio origins (*-studio-origin.graphrt.com) without changing the zone's SSL mode
#      for its other hosts.
#
# Usage: deploy/studio/cloudflare/setup-zone.sh
# Environment: CLOUDFLARE_API_TOKEN_FILE (default ~/.config/graphrt-secrets/cloudflare-studio.token),
# CLOUDFLARE_ZONE_ID (default the graphrt.com zone), ORIGIN_SUFFIX (default -studio-origin.graphrt.com).
set -euo pipefail

exec python3 - <<'PY'
import json, os, sys, urllib.error, urllib.request

token = open(os.environ.get("CLOUDFLARE_API_TOKEN_FILE",
             os.path.expanduser("~/.config/graphrt-secrets/cloudflare-studio.token"))).read().strip()
zone = os.environ.get("CLOUDFLARE_ZONE_ID", "86ff4e3b22b51e4569b366754359659e")
suffix = os.environ.get("ORIGIN_SUFFIX", "-studio-origin.graphrt.com")
base = f"https://api.cloudflare.com/client/v4/zones/{zone}"
REF = "studio-origin-strict"


def call(method, path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(base + path, data=data, method=method,
                                     headers={"Authorization": f"Bearer {token}",
                                              "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(request) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        answer = json.loads(error.read() or b"{}")
        if error.code == 404:
            return answer
        sys.exit(f"{method} {path}: HTTP {error.code} {answer.get('errors')}")


answer = call("PATCH", "/settings/tls_client_auth", {"value": "on"})
print("authenticated origin pulls:", answer["result"]["value"])

rule = {
    "ref": REF,
    "description": "Graphrt Studio origins: SSL Full (strict)",
    "expression": f'ends_with(http.host, "{suffix}")',
    "action": "set_config",
    "action_parameters": {"ssl": "strict"},
    "enabled": True,
}
current = call("GET", "/rulesets/phases/http_config_settings/entrypoint")
rules = [r for r in (current.get("result") or {}).get("rules", []) if r.get("ref") != REF]
keep = [{k: r[k] for k in ("ref", "description", "expression", "action", "action_parameters", "enabled")
         if k in r} for r in rules]
answer = call("PUT", "/rulesets/phases/http_config_settings/entrypoint", {"rules": keep + [rule]})
print("configuration rules:", [r.get("ref") or r.get("description") for r in answer["result"]["rules"]])
PY
