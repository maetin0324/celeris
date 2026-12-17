#!/bin/sh
# 試験の後片付けと長時間の計測で、名前・pattern で process を止める書き方を禁じる lint。POSIX sh（dash で動く）。
#
#   sh scripts/dev/check-no-pattern-kill.sh
#
# git ls-files（追跡と、.gitignore されていない未追跡）の scripts/・crates/・web/ の *.sh・*.py のうち、コメント
# （最初の空白でない文字が #）でない行に killall か、pkill の -P（--parent）以外の形があれば「path:行: 内容」を出して
# exit 1。無ければ exit 0。pkill -P <自分の子の親 PID> は自分が起動した process の子だけに届くので許す（signal の指定
# -TERM・-9 などを -P の前に置いてよい）。止めるときは自分が起動した PID（`kill "$pid"`、pid file と /proc の開始時刻の
# 照合）を使う。この script と自己試験（scripts/dev/test-check-no-pattern-kill.sh）は禁止の形を例として書くので除く。
#
# 理由: 2026-11-06 の 24 時間 soak は、別 task の worker が後片付けに打った `pkill -f daemon_soak` で 9.6 時間で切れた
# （agent-docs/progress/2026-11-06-phase5/n2.md）。規則は agent-docs/guides/testing.md、worker の道具の方針は
# ADR 2026-12-06-worker-no-pattern-kill。
set -eu

cd "$(git rev-parse --show-toplevel)"
self=scripts/dev/check-no-pattern-kill.sh
self_test=scripts/dev/test-check-no-pattern-kill.sh
found=$(mktemp "${TMPDIR:-/tmp}/check-no-pattern-kill.XXXXXX")
trap 'rm -f "$found"' EXIT HUP INT TERM

git ls-files --cached --others --exclude-standard -- \
  'scripts/*.sh' 'scripts/*.py' 'crates/*.sh' 'crates/*.py' 'web/*.sh' 'web/*.py' |
  sort -u |
  while IFS= read -r f; do
    case "$f" in "$self" | "$self_test") continue ;; esac
    # index にあって作業ツリーで消した file は見ない。
    [ -f "$f" ] && printf '%s\0' "$f"
  done |
  xargs -0 -r awk '
    /^[ \t]*#/ { next }
    {
      # 前後に空白を足し、語の境界を「英数字と _ 以外」で書く（mawk に \b が無い）。
      s = " " $0 " "
      # 許す形（pkill [-SIGNAL…] -P|--parent）を消してから、残った pkill・killall を数える。区切りは空白と、
      # python の list の引数（"pkill", "-P"）の引用符・カンマ。
      gsub(/[^A-Za-z0-9_]pkill([ \t"\047,]+-([A-Z][A-Z]+|[0-9]+))*[ \t"\047,]+-(P|-parent)[^A-Za-z0-9_]/, " ", s)
      if (s ~ /[^A-Za-z0-9_](pkill|killall)[^A-Za-z0-9_]/) print FILENAME ":" FNR ": " $0
    }' >"$found"

if [ -s "$found" ]; then
  cat "$found"
  echo "check-no-pattern-kill: 名前・pattern で止める pkill・killall がある（自分が起動した PID だけを止める。agent-docs/guides/testing.md）" >&2
  exit 1
fi
echo "check-no-pattern-kill: ok"
