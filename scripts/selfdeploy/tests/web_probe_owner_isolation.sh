#!/usr/bin/env bash
# web probe が CELERIS_WEB_PROBE=1 で起動し、owner socket を渡さないことを検証する。
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

mkdir -p "$root/app/server" "$root/app/node_modules" "$root/config"
: >"$root/app/server/index.js"
# 偽の node は環境を書き終えてから /healthz に答える。probe はその応答で終わるので、書き終える前に止められない
# （以前は 1 秒の上限で止めていて、負荷で env を書く前に止まりうった）。
cat >"$root/node" <<EOF
#!/bin/sh
env >"$root/env.out"
exec python3 -c '
import json, os
from http.server import BaseHTTPRequestHandler, HTTPServer
host, port = os.environ["CELERIS_WEB_BIND"].rsplit(":", 1)
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        body = json.dumps({"release": os.environ["CELERIS_WEB_RELEASE"]}).encode()
        self.send_response(200); self.end_headers(); self.wfile.write(body)
    def log_message(self, *_a):
        pass
HTTPServer((host, int(port)), H).serve_forever()
'
EOF
chmod +x "$root/node"
printf 'CELERIS_WEB_OWNER_SOCKET=/run/prod/owner.sock\nCELERIS_WEB_OWNER_ID=alice\nCELERIS_API_URL=http://127.0.0.1:9999\n' >"$root/config/web.env"

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')"
(
  export CELERIS_CONFIG_DIR="$root/config" SD_WEB_NODE="$root/node" SD_WEB_PROBE_TIMEOUT=30
  export CELERIS_WEB_OWNER_SOCKET=/run/outer/owner.sock
  # shellcheck disable=SC1091
  source "$here/lib.sh"
  sd_web_app_probe "$root/app" "$port" aaaaaaaaaaaa
) >/dev/null 2>&1 || fail "probe did not see the fake node answer"
[ -s "$root/env.out" ] || fail "fake node was not started"
grep -qx 'CELERIS_WEB_PROBE=1' "$root/env.out" || fail "CELERIS_WEB_PROBE=1 missing"
! grep -q '^CELERIS_WEB_OWNER_SOCKET=' "$root/env.out" || fail "owner socket leaked"
grep -qx 'CELERIS_WEB_OWNER_ID=alice' "$root/env.out" || fail "other web.env value lost"
grep -qx 'CELERIS_API_URL=http://127.0.0.1:9999' "$root/env.out" || fail "web.env override lost"
grep -qx "CELERIS_WEB_BIND=127.0.0.1:$port" "$root/env.out" || fail "bind missing"
grep -qx 'CELERIS_WEB_RELEASE=aaaaaaaaaaaa' "$root/env.out" || fail "release missing"

# SD_WEB_ENV は既定の web.env より勝つ（config の書式が変わる昇格の前の verify 用）。
printf 'CELERIS_API_URL=http://127.0.0.1:9998\n' >"$root/config/web.env.new"
rm -f "$root/env.out"
(
  export CELERIS_CONFIG_DIR="$root/config" SD_WEB_NODE="$root/node" SD_WEB_PROBE_TIMEOUT=30
  export SD_WEB_ENV="$root/config/web.env.new"
  # shellcheck disable=SC1091
  source "$here/lib.sh"
  sd_web_app_probe "$root/app" "$port" aaaaaaaaaaaa
) >/dev/null 2>&1 || fail "probe with SD_WEB_ENV did not see the fake node answer"
grep -qx 'CELERIS_API_URL=http://127.0.0.1:9998' "$root/env.out" || fail "SD_WEB_ENV not read"
! grep -q '^CELERIS_WEB_OWNER_ID=' "$root/env.out" || fail "default web.env read despite SD_WEB_ENV"
echo 'web_probe_owner_isolation: all ok'
