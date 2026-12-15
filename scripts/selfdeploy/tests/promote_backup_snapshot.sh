#!/usr/bin/env bash
# scripts/selfdeploy/tests/promote_backup_snapshot.sh — ADR 2026-12-15-promote-backup-read-snapshot:
#
#   本番 2026-12-15 17:21Z: 昇格前の backup（`sqlite3 .backup`）が旧 daemon の書き込みのたびに最初からやり直し、45 分で
#   打ち切られて、途中の file を最終の名前 `<ts>-pre-<sha12>.sqlite3` で残した。
#
#   本物の promote.sh・rollback.sh・snapshot_db.py を一時 DB（WAL、600 行）で丸ごと走らせて確かめること:
#     A  live: 写しの途中で別の接続が WAL に commit する → 写しは最初に戻らず、書き込む前の 600 行で、integrity_check が ok。
#     B  live: 本番 DB が読めない → 昇格しない（新しい unit を起こさない）。最終の名前も途中の file も残らない。
#     C  live: 写しの integrity_check が ok でない → B と同じ。
#     D  live: 写しの途中で process group に SIGTERM（運用者の `timeout` と同じ）→ exit 143、B と同じ。
#     D2 live: 写しの途中で promote.sh だけに SIGTERM → 写しは終わりまで進み、昇格しないで exit 143。残る file は完全な backup。
#     E  停止→起動: C と同じ破損 → 新しい unit を起こさず、旧 unit を起こし直す。
#     F  rollback --restore-db: A と同じ書き込み → A と同じ写し。戻し元は途中の file（.partial）でなく完全な backup。
#     G  rollback --restore-db: いまの DB が C の破損 → 写しを残して rollback を続ける。
#     H  rollback --restore-db: いまの DB が読めない → daemon を止める前に止まる。写しは残らない。
#
#   書き込みと打ち切りの時点は、PYTHONPATH の sitecustomize.py が backup API の最初の progress の callback に差し込む
#   （本物の snapshot_db.py はそのまま走る）。時計・負荷・network に依らない。
#
# 本番には触れない: HOME・CELERIS_* は一時ディレクトリ、systemctl・curl・ss は偽物。
# 実行: bash scripts/selfdeploy/tests/promote_backup_snapshot.sh
set -euo pipefail

export SD_ACTOR='external_operator:test' SD_REASON='test' SD_POLICY_REF='test approval'
unset SD_OPERATION

HERE="$(cd "$(dirname "$0")" && pwd)"
FAIL=0
ok() { echo "ok: $*"; }
ng() { echo "FAIL: $*" >&2; FAIL=1; }
assert_eq() { if [ "$2" = "$3" ]; then ok "$1"; else ng "$1 (want=[$2] got=[$3])"; fi; }
assert_log() { if grep -qF -- "$2" "$CASE/out.log"; then ok "$1"; else ng "$1: log lacks [$2]"; fi; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
SD="$WORK/scripts"
FAKE_BIN="$WORK/fakebin"
mkdir -p "$SD" "$FAKE_BIN" "$WORK/hook"
cp "$HERE/.."/*.sh "$HERE/.."/*.py "$SD/"
printf '#!/bin/sh\nexit 0\n' >"$SD/web-follow.sh"
OLD=aaaaaaaaaaaa NEW=bbbbbbbbbbbb

# ---- 偽の道具 ------------------------------------------------------------------
cat >"$FAKE_BIN/systemctl" <<'EOF'
#!/bin/sh
echo "$*" >>"$FAKE_STATE/systemctl.log"
shift
case "$1" in
  start) touch "$FAKE_STATE/started-$2" ;;
  stop) rm -f "$FAKE_STATE/started-$2" ;;
  is-active) shift; [ "$1" != --quiet ] || shift; [ -e "$FAKE_STATE/started-$1" ] ;;
  show) echo 0 ;;
esac
EOF
cat >"$FAKE_BIN/curl" <<'EOF'
#!/usr/bin/env bash
out=/dev/null url="" body="" code=000
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift ;;
    -w | -m | -H | -X | --data-binary | --max-redirs) shift ;;
    -*) ;;
    *) url="$1" ;;
  esac
  shift
done
live=""
for sha in "$FAKE_NEW" "$FAKE_OLD"; do
  if [ -z "$live" ] && [ -e "$FAKE_STATE/started-celeris@$sha" ]; then live="$sha"; fi
done
case "$url" in
  *:7710/api/v1/health)
    if [ -n "$live" ]; then body="{\"release\":\"$live\",\"role\":\"active\",\"schema_version\":36}"; code=200; fi ;;
  *:7710/api/v1/releases)
    if [ -n "$live" ]; then body="{\"instances\":[{\"release\":\"$live\",\"role\":\"active\"}]}"; code=200; fi ;;
esac
printf '%s' "$body" >"$out"
printf '%s' "$code"
[ "$code" != 000 ]
EOF
printf '#!/bin/sh\necho header\n' >"$FAKE_BIN/ss"
chmod +x "$FAKE_BIN"/* "$SD/web-follow.sh"

# 写しの最初の step の後で $COPY_HOOK を行い、step ごとの残りの page 数を $FAKE_STATE/remaining に書く。
#   write  別の接続から 1 行消して commit する
#   hold   $FAKE_STATE/holding を作り、signal を待つ
#   term   promote.sh（$FAKE_STATE/promote.pid の pid）に SIGTERM を送って続ける
cat >"$WORK/hook/sitecustomize.py" <<'EOF'
import os
if os.environ.get("COPY_HOOK"):
    import signal, sqlite3
    state = os.environ["FAKE_STATE"]
    plain_connect = sqlite3.connect

    class Connection(sqlite3.Connection):
        def backup(self, target, *, progress=None, **kwargs):
            seen = []

            def hooked(status, remaining, total):
                with open(state + "/remaining", "a") as log:
                    log.write(f"{remaining}\n")
                if not seen:
                    seen.append(True)
                    if os.environ["COPY_HOOK"] == "write":
                        with plain_connect(os.environ["CELERIS_DB"]) as writer:
                            writer.execute("DELETE FROM data WHERE id = 0")
                        writer.close()
                    elif os.environ["COPY_HOOK"] == "term":
                        os.kill(int(open(state + "/promote.pid").read()), signal.SIGTERM)
                    else:
                        open(state + "/holding", "w").close()
                        signal.pause()
                if progress is not None:
                    progress(status, remaining, total)

            super().backup(target, progress=hooked, **kwargs)

    sqlite3.connect = lambda *args, **kwargs: plain_connect(*args, factory=Connection, **kwargs)
EOF

# ---- 一時の state --------------------------------------------------------------
make_db() { # make_db <path> <good|damaged|unreadable>
  python3 -I - "$1" "$2" <<'EOF'
import sqlite3, sys
path, kind = sys.argv[1:]
db = sqlite3.connect(path)
db.execute("PRAGMA journal_mode=WAL")
db.execute("CREATE TABLE schema_migrations (version INTEGER)")
db.execute("INSERT INTO schema_migrations VALUES (36)")
db.execute("CREATE TABLE data (id INTEGER PRIMARY KEY, value BLOB)")
db.executemany("INSERT INTO data VALUES (?, zeroblob(4096))", [(i,) for i in range(600)])
db.commit()
db.close()
with open(path, "r+b") as f:
    if kind == "damaged":      # 途中の page だけを壊す（header と schema は読める）
        f.seek(4096 * 300)
        f.write(b"\xff" * 4096 * 4)
    elif kind == "unreadable":
        f.write(b"not a database file")
EOF
}
describe() { # describe <db>: "<rows> <integrity_check>"（<db> 1 つの file だけを見る。-wal は読まない）
  python3 -I -c 'import sqlite3, sys
c = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro&immutable=1", uri=True)
print(c.execute("SELECT count(*) FROM data").fetchone()[0], c.execute("PRAGMA integrity_check").fetchone()[0])' "$1"
}
rows_with_wal() {
  python3 -I -c 'import sqlite3, sys
print(sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True).execute("SELECT count(*) FROM data").fetchone()[0])' "$1"
}

setup() { # setup <case> <live_ok> <db kind>
  CASE="$WORK/$1"
  mkdir -p "$CASE/home" "$CASE/fake"
  export HOME="$CASE/home" FAKE_STATE="$CASE/fake" FAKE_OLD="$OLD" FAKE_NEW="$NEW" SD_REPO="$CASE/no-repo"
  export CELERIS_CONFIG_DIR="$HOME/.config/celeris" CELERIS_STATE_DIR="$HOME/.local/celeris"
  export CELERIS_DB="$CELERIS_STATE_DIR/celeris.sqlite3"
  unset CELERIS_CONFIG SD_LOG_FILE CELERIS_BACKUPS_DIR CELERIS_LOGS_DIR COPY_HOOK
  BACKUPS="$CELERIS_STATE_DIR/backups"
  mkdir -p "$CELERIS_CONFIG_DIR" "$BACKUPS"
  printf 'db = "%s"\n' "$CELERIS_DB" >"$CELERIS_CONFIG_DIR/config.toml"
  make_db "$CELERIS_DB" "$3"
  local sha rel
  for sha in "$OLD" "$NEW"; do
    rel="$CELERIS_STATE_DIR/releases/$sha"
    mkdir -p "$rel/bin"
    printf '#!/bin/sh\nexit 0\n' >"$rel/bin/celeris"
    chmod +x "$rel/bin/celeris"
    printf '{"schema_version": 36}\n' >"$rel/manifest.json"
    printf '{"ok": true, "live_ok": %s}\n' "$2" >"$rel/verify.json"
  done
  ln -sfn "releases/$OLD" "$CELERIS_STATE_DIR/current"
  touch "$FAKE_STATE/started-celeris@$OLD"
  : >"$FAKE_STATE/systemctl.log"
}
run() { # run <script> [args...]
  RC=0
  PATH="$FAKE_BIN:$PATH" PYTHONPATH="$WORK/hook" SD_STOP_WAIT=1 SD_CREDENTIALD_SETTLE=0 \
    bash "$SD/$1" "${@:2}" >"$CASE/out.log" 2>&1 || RC=$?
}
end_case() { if [ "$FAIL" -ne 0 ]; then echo "---- $CASE/out.log" >&2; cat "$CASE/out.log" >&2; exit 1; fi; }

assert_never_restarted() {
  # 残りの page 数が step ごとに減り続け、一度も増えない・止まらないこと（やり直すと先頭の値に戻る）。
  assert_eq "$1: remaining pages only went down" "$(sort -rnu "$FAKE_STATE/remaining")" "$(cat "$FAKE_STATE/remaining")"
  [ "$(wc -l <"$FAKE_STATE/remaining")" -ge 3 ] && ok "$1: copied in several steps" || ng "$1: too few copy steps"
}
assert_no_copy_left() { assert_eq "$1: no final and no partial file" "" "$(find "$BACKUPS" -name '*-pre-*')"; }
assert_not_promoted() {
  [ "$RC" -ne 0 ] && ok "$1: promote.sh failed (exit $RC)" || ng "$1: promote.sh succeeded"
  assert_eq "$1: celeris@new never started" 0 "$(grep -c "start celeris@$NEW" "$FAKE_STATE/systemctl.log" || true)"
  assert_eq "$1: current unchanged" "releases/$OLD" "$(readlink "$CELERIS_STATE_DIR/current")"
  assert_eq "$1: the old celeris is running" yes "$([ -e "$FAKE_STATE/started-celeris@$OLD" ] && echo yes || echo no)"
  [ ! -e "$CELERIS_STATE_DIR/releases/$NEW/promoting.json" ] || ng "$1: promoting.json left"
  [ -f "$CELERIS_STATE_DIR/releases/$NEW/promote_failed.json" ] || ng "$1: no promote_failed.json"
}

# ---- A -------------------------------------------------------------------------
setup A true good
export COPY_HOOK=write
run promote.sh "$NEW"
assert_eq "A: promote.sh exit" 0 "$RC"
assert_log "A: took the live path" "promotion mode: live"
assert_never_restarted A
assert_eq "A: the backup holds the snapshot before the write" "600 ok" "$(describe "$BACKUPS"/*-pre-"$NEW".sqlite3)"
assert_eq "A: production has the write" 599 "$(rows_with_wal "$CELERIS_DB")"
assert_eq "A: only the final file" 1 "$(find "$BACKUPS" -name '*-pre-*' | wc -l)"
grep -Eq 'backup ok: copied in [0-9.]+s, integrity_check ok in [0-9.]+s \(' "$BACKUPS"/promote-*.log \
  && ok "A: the log has the times and integrity_check" || ng "A: no 'backup ok:' line with the times"
end_case

# ---- B・C ------------------------------------------------------------------------
setup B true unreadable
run promote.sh "$NEW"
assert_not_promoted B
assert_no_copy_left B
assert_log "B: the reason is logged" "file is not a database"
grep -q "file is not a database" "$CELERIS_STATE_DIR/releases/$NEW/promote_failed.json" || ng "B: promote_failed.json lacks the reason"
end_case

setup C true damaged
run promote.sh "$NEW"
assert_not_promoted C
assert_no_copy_left C
assert_log "C: the reason is logged" "integrity_check of the copy is not ok"
end_case

# ---- D -------------------------------------------------------------------------
setup D true good
export COPY_HOOK=hold
PATH="$FAKE_BIN:$PATH" PYTHONPATH="$WORK/hook" setsid bash "$SD/promote.sh" "$NEW" >"$CASE/out.log" 2>&1 &
pid=$!
for _ in $(seq 600); do
  if [ -e "$FAKE_STATE/holding" ] || ! kill -0 "$pid" 2>/dev/null; then break; fi
  sleep 0.1
done
assert_eq "D: stopped in the middle of the copy" yes "$([ -e "$FAKE_STATE/holding" ] && echo yes || echo no)"
assert_eq "D: the copy is under its temporary name" 0 "$(find "$BACKUPS" -name '*-pre-*.sqlite3' | wc -l)"
assert_eq "D: the temporary file exists while copying" 1 "$(find "$BACKUPS" -name '*-pre-*.sqlite3.partial' | wc -l)"
kill -TERM -- "-$pid"
RC=0
wait "$pid" || RC=$?
assert_eq "D: exit" 143 "$RC"
assert_not_promoted D
assert_no_copy_left D
end_case

setup D2 true good
export COPY_HOOK=term
RC=0
PATH="$FAKE_BIN:$PATH" PYTHONPATH="$WORK/hook" \
  bash -c 'echo $$ >"$FAKE_STATE/promote.pid"; exec bash "$@"' - "$SD/promote.sh" "$NEW" >"$CASE/out.log" 2>&1 || RC=$?
assert_eq "D2: exit" 143 "$RC"
assert_not_promoted D2
assert_eq "D2: what is left is a complete backup" "600 ok" "$(describe "$BACKUPS"/*-pre-"$NEW".sqlite3)"
assert_eq "D2: no partial file" "" "$(find "$BACKUPS" -name '*.partial*')"
end_case

# ---- E -------------------------------------------------------------------------
setup E false damaged
run promote.sh "$NEW"
assert_log "E: took the stop-start path" "promotion mode: stop-start"
assert_eq "E: the old unit was stopped, then started again" "stop start" \
  "$(sed -n "s/^--user \(stop\|start\) celeris@$OLD\$/\1/p" "$FAKE_STATE/systemctl.log" | xargs)"
assert_not_promoted E
assert_no_copy_left E
end_case

# ---- F〜H: rollback.sh --restore-db ------------------------------------------------
setup_rollback() {
  setup "$1" false "$2"
  ln -sfn "releases/$NEW" "$CELERIS_STATE_DIR/current"
  ln -sfn "releases/$OLD" "$CELERIS_STATE_DIR/previous"
  mv "$FAKE_STATE/started-celeris@$OLD" "$FAKE_STATE/started-celeris@$NEW"
  make_db "$BACKUPS/20261001-000000-pre-$NEW.sqlite3" good
  # SIGKILL された昇格が残した途中の file。完全な backup より新しい。
  echo unfinished >"$BACKUPS/20261002-000000-pre-$NEW.sqlite3.partial"
  touch -d 2026-10-01 "$BACKUPS/20261001-000000-pre-$NEW.sqlite3"
}
setup_rollback F good
export COPY_HOOK=write
run rollback.sh --restore-db
assert_eq "F: rollback.sh exit" 0 "$RC"
assert_never_restarted F
assert_eq "F: the pre-rollback copy holds the snapshot before the write" "600 ok" "$(describe "$BACKUPS"/*-pre-rollback.sqlite3)"
assert_log "F: restored the finished backup, not the partial" "will restore the DB from $BACKUPS/20261001-000000-pre-$NEW.sqlite3 "
end_case

setup_rollback G damaged
run rollback.sh --restore-db
assert_eq "G: rollback.sh exit" 0 "$RC"
assert_log "G: the damage is logged" "backup DAMAGED: "
assert_eq "G: the damaged DB is kept" 1 "$(find "$BACKUPS" -name '*-pre-rollback.sqlite3' | wc -l)"
assert_eq "G: the DB was restored" "600 ok" "$(describe "$CELERIS_DB")"
end_case

setup_rollback H unreadable
run rollback.sh --restore-db
[ "$RC" -ne 0 ] && ok "H: rollback.sh failed (exit $RC)" || ng "H: rollback.sh succeeded"
assert_eq "H: no pre-rollback file" "" "$(find "$BACKUPS" -name '*-pre-rollback*')"
assert_eq "H: nothing was stopped" 0 "$(grep -c '^--user stop' "$FAKE_STATE/systemctl.log" || true)"
end_case

echo "promote_backup_snapshot: all ok"
