#!/bin/sh
# driver の git seed と stub の commit の試験（LLM・外部 network なし）。使い方: sh scripts/dev/long-horizon-pilot/test-git-seed.sh
# seed は driver が使う公開の repo-seed（C01）。stub は acceptance が名指す公開の手順
# （`python3 minichunk.py verify <case> <id>`）だけを実行して out/<id>.txt を commit する（台本の答えは読まない）。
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
mkdir "$tmp/art"
printf '{"task":{"kind":"coding","id":"t","acceptance":[{"text":"c-o1: `python3 minichunk.py verify C01 o1`"}]},"workspace":"%s","artifacts_dir":"%s"}' \
    "$tmp/repo" "$tmp/art" | python3 -I "$here/stub_harness.py" >/dev/null
git -C "$tmp/repo" ls-tree -r --name-only main | grep -qx out/o1.txt || { echo "FAIL: out/o1.txt is not on main"; exit 1; }
git -C "$tmp/repo" show main:out/o1.txt | grep -qx 'status: verified' || { echo "FAIL: out/o1.txt is not verified"; exit 1; }
[ -z "$(git -C "$tmp/repo" status --porcelain)" ] || { echo "FAIL: dirty tree"; exit 1; }
echo "test-git-seed: OK"
