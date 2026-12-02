#!/usr/bin/env bash
# Fill the two secrets of a team that come from outside AWS (stack
# graphrt-studio-<team>-secrets makes them as placeholders):
#
#   graphrt-studio/<team>/origin-tls   a new Cloudflare Origin CA certificate (ECDSA P-256,
#                                      15 years) for <team>-studio-origin.<zone>, its key
#                                      (made here, never written outside a 0700 temp dir),
#                                      and the Authenticated Origin Pulls CA
#   graphrt-studio/<team>/cloudflare   the DNS-only token the task uses for its origin record
#
# Usage: deploy/studio/aws/put-team-secrets.sh <team> [tls|dns|all]
#
# Environment:
#   CLOUDFLARE_API_TOKEN_FILE   token with Zone SSL and Certificates: Edit (default
#                               ~/.config/graphrt-secrets/cloudflare-studio.token)
#   CLOUDFLARE_DNS_TOKEN_FILE   token the task gets, Zone DNS: Edit only (default
#                               ~/.config/graphrt-secrets/cloudflare-dns.token)
#   ORIGIN_ZONE                 default graphrt.com
#   AWS_PROFILE / AWS_REGION    default graphrt / ap-southeast-1
# Nothing secret is printed.
set -euo pipefail

team="${1:?usage: put-team-secrets.sh <team> [tls|dns|all]}"
what="${2:-all}"
[[ "$team" =~ ^[a-z][a-z0-9-]{2,30}$ ]] || { echo "bad team name" >&2; exit 2; }
export AWS_PROFILE="${AWS_PROFILE:-graphrt}" AWS_REGION="${AWS_REGION:-ap-southeast-1}"
zone="${ORIGIN_ZONE:-graphrt.com}"
host="${team}-studio-origin.${zone}"
api_token_file="${CLOUDFLARE_API_TOKEN_FILE:-$HOME/.config/graphrt-secrets/cloudflare-studio.token}"
dns_token_file="${CLOUDFLARE_DNS_TOKEN_FILE:-$HOME/.config/graphrt-secrets/cloudflare-dns.token}"
aop_ca_url="https://developers.cloudflare.com/ssl/static/authenticated_origin_pull_ca.pem"

work="$(mktemp -d)"
chmod 700 "$work"
trap 'rm -rf "$work"' EXIT

put_tls() {
  openssl ecparam -name prime256v1 -genkey -noout -out "$work/key.pem" 2>/dev/null
  openssl req -new -key "$work/key.pem" -subj "/CN=${host}" -out "$work/csr.pem" 2>/dev/null
  curl -sSf "$aop_ca_url" -o "$work/aop_ca.pem"
  python3 - "$work" "$host" "$api_token_file" <<'PY'
import json, sys, urllib.request
work, host, token_file = sys.argv[1:4]
token = open(token_file).read().strip()
body = json.dumps({"csr": open(f"{work}/csr.pem").read(), "hostnames": [host],
                   "request_type": "origin-ecc", "requested_validity": 5475}).encode()
request = urllib.request.Request("https://api.cloudflare.com/client/v4/certificates", data=body,
                                 method="POST", headers={"Authorization": f"Bearer {token}",
                                                         "Content-Type": "application/json"})
with urllib.request.urlopen(request) as response:
    answer = json.load(response)
if not answer.get("success"):
    sys.exit(f"Origin CA refused: {answer.get('errors')}")
result = answer["result"]
secret = {"cert": result["certificate"], "key": open(f"{work}/key.pem").read(),
          "client_ca": open(f"{work}/aop_ca.pem").read()}
with open(f"{work}/secret.json", "w") as out:
    json.dump(secret, out)
print(f"Origin CA certificate {result['id']} for {host}, expires {result['expires_on']}")
PY
  aws secretsmanager put-secret-value --secret-id "graphrt-studio/${team}/origin-tls" \
    --secret-string "file://$work/secret.json" --query VersionId --output text >/dev/null
  echo "graphrt-studio/${team}/origin-tls updated"
}

put_dns() {
  python3 - "$dns_token_file" "$work/dns.json" <<'PY'
import json, sys
json.dump({"dns_token": open(sys.argv[1]).read().strip()}, open(sys.argv[2], "w"))
PY
  aws secretsmanager put-secret-value --secret-id "graphrt-studio/${team}/cloudflare" \
    --secret-string "file://$work/dns.json" --query VersionId --output text >/dev/null
  echo "graphrt-studio/${team}/cloudflare updated"
}

case "$what" in
  tls) put_tls ;;
  dns) put_dns ;;
  all) put_tls; put_dns ;;
  *) echo "usage: put-team-secrets.sh <team> [tls|dns|all]" >&2; exit 2 ;;
esac
