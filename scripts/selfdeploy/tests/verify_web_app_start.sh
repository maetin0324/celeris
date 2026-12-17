#!/usr/bin/env bash
# ADR-0135 D4: verify records web app probe success/failure as a mandatory check.
set -euo pipefail
# 理由: worker の環境は本番の CELERIS_LOGS_DIR を継ぎ、継いだままだと台本が偽の要約の行を本番の release-records.jsonl に足す。
unset CELERIS_BACKUPS_DIR CELERIS_LOGS_DIR

here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
# 道具が無いことを合格にしない（自動の経路では「走らなかった」が見えない。ADR 2026-12-16-selfdeploy-tests-run-from-cargo D3）。
command -v sqlite3 >/dev/null 2>&1 || { echo "FAIL: verify_web_app_start needs sqlite3" >&2; exit 1; }
[ -x /usr/bin/node ] || { echo "FAIL: verify_web_app_start needs /usr/bin/node" >&2; exit 1; }

fail() { echo "FAIL: $*" >&2; [ -f "$root/verify.out" ] && tail -n 50 "$root/verify.out" >&2; exit 1; }
free_ports() {
  python3 - <<'PY'
import socket
socks = []
for _ in range(4):
    s = socket.socket(); s.bind(("127.0.0.1", 0)); socks.append(s)
print(" ".join(str(s.getsockname()[1]) for s in socks))
PY
}

sqlite3 "$root/prod.sqlite3" <<'SQL'
CREATE TABLE tasks (id TEXT, status TEXT);
CREATE TABLE projects (id TEXT);
CREATE TABLE milestones (id TEXT);
CREATE TABLE org_nodes (id TEXT);
CREATE TABLE approvals (id TEXT, decision TEXT);
CREATE TABLE reports (id TEXT, node_id TEXT);
CREATE TABLE messages (id TEXT, node_id TEXT);
CREATE TABLE schema_migrations (version INTEGER);
INSERT INTO schema_migrations VALUES (5);
SQL
read -r api_port old_port web_port unused_port <<<"$(free_ports)"
mkdir -p "$root/bin" "$root/config" "$root/state/releases/aaaaaaaaaaaa/bin" \
  "$root/state/releases/aaaaaaaaaaaa/web/app/server"
: >"$root/config/config.toml"
rel="$root/state/releases/aaaaaaaaaaaa"
printf '{"sha12":"aaaaaaaaaaaa","schema_version":5}\n' >"$rel/manifest.json"
# TS 制御層の bundle の gate（verify.sh が script-bundle-gate.sh verify-release で照合する）。
mkdir -p "$rel/script-bundle"
printf 'export const v = 1;\n' >"$rel/script-bundle/bundle.mjs"
bsha="$(sha256sum "$rel/script-bundle/bundle.mjs" | cut -d' ' -f1)"
printf '{"bundle_sha256":"%s"}\n' "$bsha" >"$rel/script-bundle/manifest.json"
printf '{"ok":true,"web":{"ok":true},"script_bundle":{"bundle_sha256":"%s","dir":"script-bundle"},"steps":[%s]}\n' "$bsha" \
  '{"step":"control-ts-install","exit":0,"skipped":false},{"step":"control-ts-bundle","exit":0,"skipped":false},{"step":"script-bundle-verify","exit":0,"skipped":false},{"step":"script-bundle-tests","exit":0,"skipped":false}' \
  >"$rel/gate.json"

cat >"$root/fake-celeris.py" <<'PY'
import json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
args=sys.argv[1:]; listen=args[args.index('--listen')+1]; release=args[args.index('--release')+1]
host,port=listen.rsplit(':',1)
class H(BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def send(self,obj):
        body=json.dumps(obj).encode(); self.send_response(200); self.send_header('Content-Type','application/json'); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self):
        p=self.path.split('?')[0]
        if p=='/api/v1/health': return self.send({'schema_version':5,'mode':'verify','release':release})
        if p=='/api/v1/tasks': return self.send({'items':[],'next_cursor':None,'total':0})
        if p=='/api/v1/tasks/t1': return self.send({'task':{'status':'done'}})
        if p=='/api/v1/tasks/t1/events': return self.send({'items':[{'event':{'type':'worker_started'}},{'event':{'type':'worker_finished','outcome':'done: fake'}}]})
        if p in ('/api/v1/reports/count','/api/v1/messages/count'): return self.send({'count':0})
        if p=='/api/v1/reports': return self.send({'items':[{'id':'r1','task_id':'t1'}]})
        if p in ('/api/v1/projects','/api/v1/org','/api/v1/approvals'): return self.send({'items':[]})
        return self.send({})
    def do_POST(self):
        n=int(self.headers.get('Content-Length') or 0); self.rfile.read(n); return self.send({'id':'t1','status':'ready'})
ThreadingHTTPServer((host,int(port)),H).serve_forever()
PY
printf '#!/usr/bin/env bash\nexec python3 %q "$@"\n' "$root/fake-celeris.py" >"$rel/bin/celeris"
chmod +x "$rel/bin/celeris"
mkdir -p "$root/state/releases/bbbbbbbbbbbb/bin"
cp "$rel/manifest.json" "$root/state/releases/bbbbbbbbbbbb/manifest.json"
cp "$rel/gate.json" "$root/state/releases/bbbbbbbbbbbb/gate.json"
cp -r "$rel/script-bundle" "$root/state/releases/bbbbbbbbbbbb/script-bundle"
printf '#!/usr/bin/env bash\nexec python3 %q "$@"\n' "$root/fake-celeris.py" >"$root/state/releases/bbbbbbbbbbbb/bin/celeris"
chmod +x "$root/state/releases/bbbbbbbbbbbb/bin/celeris"
ln -s releases/bbbbbbbbbbbb "$root/state/current"
cat >"$root/bin/node" <<'SH'
#!/usr/bin/env bash
exec /usr/bin/node "$@"
SH
cat >"$root/bin/pnpm" <<'SH'
#!/usr/bin/env bash
exit 0
SH
chmod +x "$root/bin/node" "$root/bin/pnpm"

cat >"$root/web-app.js" <<'JS'
const http=require('http'); const [host,port]=process.env.CELERIS_WEB_BIND.split(':');
http.createServer((req,res)=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify({release:process.env.CELERIS_WEB_RELEASE}));}).listen(Number(port),host);
JS
mkdir -p "$rel/web/app/server" "$rel/web/app/node_modules"
cp "$root/web-app.js" "$rel/web/app/server/index.js"

run_verify() {
  CELERIS_STATE_DIR="$root/state" CELERIS_CONFIG_DIR="$root/config" CELERIS_CONFIG="$root/config/config.toml" \
    CELERIS_DB="$root/prod.sqlite3" SD_REPO="$root/no-repo" SD_PNPM_SHIM_DIR="$root/bin" \
    SD_STAGING_API_PORT="$api_port" SD_STAGING_OLD_API_PORT="$old_port" \
    SD_VERIFY_WEB_PROBE_PORT="$web_port" SD_WEB_NODE="$root/bin/node" SD_WEB_PROBE_TIMEOUT=30 \
    PATH="$root/bin:$PATH" bash "$here/verify.sh" aaaaaaaaaaaa >"$root/verify.out" 2>&1
}

# Successful startup must be recorded and clean up its temporary listener.
run_verify || fail "verify.sh failed despite successful web probe"
python3 - "$rel/verify.json" <<'PY' || fail "successful web probe was not recorded"
import json,sys
v=json.load(open(sys.argv[1])); c=next(c for c in v['checks'] if c['id']=='4d')
assert [c['id'] for c in v['checks']] == ['1','2','3','5','6','4d']
assert all(c['secs'] >= 0 for c in v['checks'])
assert all(v['durations'][k] >= 0 for k in ('lock_wait_s','prepare_s','n1_s','total_s'))
assert c['name']=='web-app-start' and c['ok'] is True and '/healthz 200' in c['detail'], c
PY

# Missing dependencies block verification.
rm -rf "$rel/web/app/node_modules"
if run_verify; then fail "verify succeeded with missing web dependencies"; fi
python3 - "$rel/verify.json" <<'PY' || fail "failed web probe was not recorded as a required failure"
import json,sys
v=json.load(open(sys.argv[1])); c=next(c for c in v['checks'] if c['id']=='4d')
assert v['ok'] is False and c['ok'] is False, (v['ok'],c)
PY

if ss -ltn "sport = :$web_port" 2>/dev/null | tail -n +2 | grep -q .; then fail "web probe left its listener running"; fi
echo "verify_web_app_start: ok"
