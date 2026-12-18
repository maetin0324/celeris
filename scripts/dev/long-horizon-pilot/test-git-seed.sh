#!/bin/sh
# driver の git seed と stub の commit の試験（LLM・外部 network なし）。使い方: sh scripts/dev/long-horizon-pilot/test-git-seed.sh
# seed は driver が使う公開の repo-seed（C01）。stub は acceptance が名指す公開の手順
# （`python3 minichunk.py verify <case> <id>`）だけを実行して out/<id>.txt を commit する（台本の答えは読まない）。
# seed の base には driver の repo の repo health の検査器（profiles/ を除く）と source-size-report.py が入り、
# stub の commit を base = 初回 commit・head = main で評価して合格する（一時 daemon は同梱の検査器を持たないので、
# base に検査器が無いと root が checker_missing で blocked になる）。
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
seed="$here/../../../tests/fixtures/long-horizon/public/C01/repo-seed"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/lh-git-seed.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
python3 -I -c "
import importlib.util, sys
spec = importlib.util.spec_from_file_location('driver', '$here/driver.py')
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
m.make_git_seed('$seed', '$tmp/repo')"
[ "$(git -C "$tmp/repo" rev-parse --abbrev-ref HEAD)" = main ] || { echo "FAIL: branch is not main"; exit 1; }
git -C "$tmp/repo" ls-files --error-unmatch README.md >/dev/null
git -C "$tmp/repo" ls-files --error-unmatch minichunk.py >/dev/null
base="$(git -C "$tmp/repo" rev-list --max-parents=0 main)"
# (a) base の検査器: daemon の判定（task_core の base_checker）は base の repo_health.py の有無を見る。
for f in scripts/dev/repo-health/repo_health.py scripts/dev/source-size-report.py; do
    git -C "$tmp/repo" cat-file -e "$base:$f" 2>/dev/null || { echo "FAIL: $f is not in the seed base"; exit 1; }
done
# agent-platform の profile を写すと seed が agent-platform の policy で評価される（arch-map・既存検査が error）。
[ -z "$(git -C "$tmp/repo" ls-tree --name-only "$base" -- scripts/dev/repo-health/profiles)" ] \
    || { echo "FAIL: scripts/dev/repo-health/profiles is in the seed base"; exit 1; }
mkdir "$tmp/art"
printf '{"task":{"kind":"coding","id":"t","acceptance":[{"text":"c-o1: `python3 minichunk.py verify C01 o1`"}]},"workspace":"%s","artifacts_dir":"%s"}' \
    "$tmp/repo" "$tmp/art" | python3 -I "$here/stub_harness.py" >/dev/null
git -C "$tmp/repo" ls-tree -r --name-only main | grep -qx out/o1.txt || { echo "FAIL: out/o1.txt is not on main"; exit 1; }
git -C "$tmp/repo" show main:out/o1.txt | grep -qx 'status: verified' || { echo "FAIL: out/o1.txt is not verified"; exit 1; }
[ -z "$(git -C "$tmp/repo" status --porcelain)" ] || { echo "FAIL: dirty tree"; exit 1; }
# (b) stub の commit の health: daemon と同じく base の検査器を git archive で一時 dir に出し、同じ引数で起こす
# （crates/task-dispatch/src/health_review/gate.rs の run_report: --repo --base --head --policy-version 1 --out）。
mkdir "$tmp/checker"
git -C "$tmp/repo" archive --format=tar "$base" -- scripts/dev/repo-health scripts/dev/source-size-report.py \
    | tar -xf - -C "$tmp/checker"
rc=0
python3 -I "$tmp/checker/scripts/dev/repo-health/repo_health.py" --repo "$tmp/repo" --base "$base" --head main \
    --policy-version 1 --out "$tmp/health.json" >"$tmp/health.log" 2>&1 || rc=$?
[ "$rc" -eq 0 ] || { cat "$tmp/health.log"; echo "FAIL: repo_health.py exit $rc on the stub commit"; exit 1; }
python3 -I -c "
import json, sys
r = json.load(open(sys.argv[1]))
assert r['summary']['verdict'] == 'pass', r['summary']
assert r['summary']['exit_code'] == 0, r['summary']
assert r['policy']['source'] == 'builtin', r['policy']
" "$tmp/health.json" || { cat "$tmp/health.log"; echo "FAIL: the health report is not a pass"; exit 1; }
[ -z "$(git -C "$tmp/repo" status --porcelain)" ] || { echo "FAIL: dirty tree after repo_health.py"; exit 1; }
echo "test-git-seed: OK"
