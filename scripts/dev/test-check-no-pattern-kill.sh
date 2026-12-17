#!/bin/sh
# scripts/dev/check-no-pattern-kill.sh の自己試験。POSIX sh。$TMPDIR に一時の git repo を作り、写した lint をその中で走らせる。
#
#   sh scripts/dev/test-check-no-pattern-kill.sh
#
# 守る不変条件: lint は pkill の pattern 形（-f・名前・signal と名前）と killall を、scripts/・crates/・web/ の
# *.sh・*.py（未追跡を含む）で見つけて exit 1 にし、pkill -P・kill <pid>・コメントと、範囲の外（tools/・*.txt）を通す。
# 実在の tree には禁止の形が無いので、tree に当てるだけの検査では検出の側（exit 1）を確かめられない。
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
work=$(mktemp -d "${TMPDIR:-/tmp}/test-check-no-pattern-kill.XXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM
fail() { echo "test-check-no-pattern-kill: FAIL: $*" >&2; exit 1; }

cd "$work"
git init -q .
mkdir -p scripts/dev crates/x/tests web/server tools
cp "$here/check-no-pattern-kill.sh" scripts/dev/check-no-pattern-kill.sh

# 落ちる形（1 file に 1 つ）。
printf '#!/bin/sh\npkill -f daemon_soak\n' >scripts/bad-pkill-f.sh
printf '#!/bin/sh\nsleep 1\npkill -TERM celeris || true\n' >scripts/bad-pkill-name.sh
printf 'import subprocess\nsubprocess.run(["killall", "sleep"])\n' >crates/x/tests/bad_killall.py
printf 'import subprocess\nsubprocess.run(["pkill", "-f", "x"])\n' >web/server/bad_list.py
printf 'kill "$pid"; pkill -f x; pkill -P "$$"\n' >scripts/bad-mixed.sh
# 通る形。
cat >scripts/good.sh <<'EOF'
#!/bin/sh
# pkill -f daemon_soak は使わない（コメント）
    # killall もコメントなら通る
pkill -P "$dog" 2>/dev/null || true
pkill -TERM -P $$
pkill --parent "$pid"
kill "$pid"
kill -TERM -- "-$pgid"
echo test-check-no-pattern-kill
EOF
cat >crates/x/good.py <<'EOF'
import os, signal, subprocess
# pkill -f x
os.kill(pid, signal.SIGTERM)
subprocess.run(["pkill", "-P", str(os.getpid())])
EOF
# 範囲の外（tools/ の下、*.txt）は見ない。
printf 'pkill -f x\n' >tools/outside.sh
printf 'pkill -f x\n' >scripts/notes.txt
git add -A
# 未追跡（.gitignore されていない）も見る。
printf 'killall -9 node\n' >scripts/untracked.sh

rc=0
out=$(sh scripts/dev/check-no-pattern-kill.sh 2>/dev/null) || rc=$?
[ "$rc" -eq 1 ] || fail "禁止の形があるのに exit $rc（期待 1）: $out"
for want in scripts/bad-pkill-f.sh:2: scripts/bad-pkill-name.sh:3: crates/x/tests/bad_killall.py:2: \
  web/server/bad_list.py:2: scripts/bad-mixed.sh:1: scripts/untracked.sh:1:; do
  printf '%s\n' "$out" | grep -q -F "$want" || fail "$want が出ない: $out"
done
n=$(printf '%s\n' "$out" | grep -c .)
[ "$n" -eq 6 ] || fail "出た行が 6 でなく $n: $out"

# 禁止の形を消すと通る（index に残って作業ツリーに無い file は見ない）。
rm scripts/bad-pkill-f.sh scripts/bad-pkill-name.sh crates/x/tests/bad_killall.py web/server/bad_list.py \
  scripts/bad-mixed.sh scripts/untracked.sh
rc=0
out=$(sh scripts/dev/check-no-pattern-kill.sh 2>&1) || rc=$?
[ "$rc" -eq 0 ] || fail "許す形だけなのに exit $rc: $out"

echo "test-check-no-pattern-kill: OK"
