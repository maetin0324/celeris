#!/usr/bin/env bash
# scripts/selfdeploy/rollback.sh [--restore-db] — ADR-0040 D2 の「戻す」。**人だけが実行する**（D5）。
#
#   `previous` を昇格し直す。旧バイナリの SCHEMA_VERSION が DB の版数より低い（= `SchemaTooNew` で
#   起動できない）ときは拒否し、`--restore-db` を付けたときだけ `backups/` の直近の昇格前コピーを
#   DB に書き戻して停止 → 起動する。**書き戻しは昇格以降の仕事を失う**。人が選ぶ。
set -euo pipefail

SD_PROG=rollback
# shellcheck source=lib.sh
SD_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SD_DIR/lib.sh"

usage() {
  cat >&2 <<'EOF'
usage: rollback.sh [--restore-db]

  必須環境変数: SD_ACTOR（<kind> または <kind>:<id>。kind は human / script / cos_project / cos_general / external_operator / mcp_client / unknown）、SD_REASON、SD_POLICY_REF。
  関係する参照: SD_TASK_REFS / SD_DECISION_REFS（JSON 文字列配列、既定 []）。

  引数なし  : previous を昇格し直す（promote.sh previous と同じ。スキーマが進んでいたら拒否）
  --restore-db: DB を backups/ の直近の `*-pre-*.sqlite3` に書き戻してから停止 → 起動で戻す。
                昇格の後に進んだ仕事は失われる。
EOF
  exit 2
}

RESTORE_DB=false
while [ $# -gt 0 ]; do
  case "$1" in
    --restore-db) RESTORE_DB=true; shift ;;
    -h | --help) usage ;;
    *) usage ;;
  esac
done

. "$SD_DIR/audit.sh"
sd_audit validate
sd_require_json_tool
TS="$(sd_stamp)"
mkdir -p "$SD_BACKUPS" "$SD_LOGS"
SD_LOG_FILE="$SD_LOGS/promote-$TS.log"

PREV="$(sd_previous_sha)"
CUR="$(sd_current_sha)"
[ -n "$PREV" ] || sd_die "no \`previous\` release to roll back to ($SD_PREVIOUS)"
PREV_DIR="$(sd_release_dir "$PREV")"
[ -x "$PREV_DIR/bin/celeris" ] || sd_die "missing $PREV_DIR/bin/celeris"
PREV_SCHEMA="$(sd_json_get "$PREV_DIR/manifest.json" schema_version)" \
  || sd_die "$PREV_DIR/manifest.json has no schema_version"

# DB の版数: 動いている celeris の health を優先し、駄目なら sqlite3 で直接読む（read-only）。
DB_SCHEMA=""
if [ "$(sd_http_status "$SD_PROD_API/api/v1/health")" = 200 ]; then
  tmp="$(mktemp)"
  sd_http_get "$SD_PROD_API/api/v1/health" >"$tmp" || true
  DB_SCHEMA="$(sd_json_get "$tmp" schema_version 2>/dev/null || echo "")"
  rm -f "$tmp"
fi
if [ -z "$DB_SCHEMA" ]; then
  DB_SCHEMA="$(sd_db_schema_version)" || sd_die "cannot read the schema version of $SD_DB"
fi

sd_log "rollback: current=${CUR:-<none>} -> previous=$PREV (previous SCHEMA_VERSION=$PREV_SCHEMA, DB schema_version=$DB_SCHEMA)"

if [ "$PREV_SCHEMA" -ge "$DB_SCHEMA" ] && [ "$RESTORE_DB" != true ]; then
  sd_log "the previous binary can read the current DB; promoting $PREV"
  export SD_OPERATION=rollback
  exec "$SD_DIR/promote.sh" "$PREV"
fi

if [ "$RESTORE_DB" != true ]; then
  sd_die "the previous binary knows schema $PREV_SCHEMA but the DB is at $DB_SCHEMA (SchemaTooNew). Re-run with --restore-db to write back the newest backups/*-pre-*.sqlite3 (work done since the promotion will be lost)."
fi

# ---- --restore-db: 停止 → 書き戻し → 起動 ---------------------------------

SRC=""
for f in $(ls -1t "$SD_BACKUPS"/*-pre-*.sqlite3 2>/dev/null || true); do
  case "$(basename "$f")" in *-pre-rollback.sqlite3) continue ;; esac
  SRC="$f"
  break
done
[ -n "$SRC" ] || sd_die "no $SD_BACKUPS/*-pre-*.sqlite3 to restore from"
sd_log "will restore the DB from $SRC ($(du -h "$SRC" | cut -f1))"

AUDIT_FILE="$(sd_audit begin "$PREV_DIR" rollback "$CUR" "$PREV" restore-db)"
PROMOTING_WRITTEN=false
AUDIT_FINISHED=false
clear_promoting_on_exit() {
  local ec=$?
  if [ "$PROMOTING_WRITTEN" = true ]; then sd_clear_promoting "$PREV" || true; fi
  if [ "$AUDIT_FINISHED" != true ]; then sd_audit finish "$AUDIT_FILE" "$ec"; fi
}
trap clear_promoting_on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

PRE_ROLLBACK="$SD_BACKUPS/$TS-pre-rollback.sqlite3"
# 壊れた DB から戻すときも止めない（--keep-damaged。ADR 2026-12-15-promote-backup-read-snapshot D4）。
sd_backup_db "$PRE_ROLLBACK" --keep-damaged \
  || sd_die "the backup of the current DB failed; nothing was stopped or restored"

stop_unit_or_pid() {
  local sha="$1" pid argv i matched skip
  if [ -n "$sha" ] && systemctl --user is-active --quiet "celeris@$sha"; then
    sd_log "systemctl --user stop celeris@$sha"
    systemctl --user stop "celeris@$sha" || sd_die "failed to stop celeris@$sha"
    return 0
  fi
  for pid in /proc/[0-9]*; do
    pid="${pid#/proc/}"
    if [ "$pid" = "$$" ]; then continue; fi
    if [ ! -r "/proc/$pid/cmdline" ]; then continue; fi
    argv=()
    mapfile -d '' -t argv <"/proc/$pid/cmdline" 2>/dev/null || continue
    if [ "${#argv[@]}" -lt 3 ]; then continue; fi
    if [ "$(basename -- "${argv[0]}")" != celeris ]; then continue; fi
    skip=false
    for i in "${argv[@]}"; do
      case "$i" in --mode | --db | --listen | --workspace-root | --token-file) skip=true ;; esac
    done
    if [ "$skip" = true ]; then continue; fi
    matched=false
    for i in $(seq 0 $((${#argv[@]} - 2))); do
      if [ "${argv[$i]}" = "--config" ] && [ "${argv[$((i + 1))]}" = "$SD_CONFIG" ]; then matched=true; fi
    done
    if [ "$matched" != true ]; then continue; fi
    sd_log "SIGTERM celeris pid=$pid"
    kill -TERM "$pid" || true
    local waited=0
    while kill -0 "$pid" 2>/dev/null && [ "$waited" -lt 30 ]; do
      sleep 1
      waited=$((waited + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then sd_die "celeris pid $pid did not exit"; fi
    return 0
  done
  sd_log "no running celeris found"
}

stop_unit_or_pid "$CUR"
sd_log "restoring $SRC over $SD_DB (and dropping -wal / -shm)"
cp -p "$SRC" "$SD_DB"
rm -f "$SD_DB-wal" "$SD_DB-shm"

# ADR-0040 付記 2026-10-02: `current` はまだ旧（$CUR）を指すので、start の直前に昇格中の印を置く
# （無ければ celeris@$PREV は未昇格として exit 4 で止まる）。`current` を付け替えた直後と EXIT で消す。
sd_write_promoting "$PREV" rollback.sh restore-db
PROMOTING_WRITTEN=true

sd_log "systemctl --user start celeris@$PREV"
systemctl --user start "celeris@$PREV" || sd_die "failed to start celeris@$PREV (the DB was restored from $SRC)"
if ! sd_wait_http_200 "$SD_PROD_API/api/v1/health" 60; then
  sd_die "celeris@$PREV did not become healthy within 60s (the DB was restored from $SRC; $PRE_ROLLBACK holds the DB as it was before this rollback)"
fi
tmp="$(mktemp)"
sd_http_get "$SD_PROD_API/api/v1/health" >"$tmp" || true
GOT="$(sd_json_get "$tmp" schema_version || echo '?')"
rm -f "$tmp"
sd_log "celeris@$PREV is healthy: schema_version=$GOT (previous SCHEMA_VERSION=$PREV_SCHEMA)"

systemctl --user enable "celeris@$PREV" || sd_log "warning: enable celeris@$PREV failed"
if [ -n "$CUR" ]; then
  systemctl --user disable "celeris@$CUR" || sd_log "warning: disable celeris@$CUR failed"
fi
bash "$(dirname "${BASH_SOURCE[0]}")/web-follow.sh" "$PREV" "$CUR" || sd_die "web rollback failed; daemon restored but links unchanged"
if [ -n "$CUR" ] && [ -d "$(sd_release_dir "$CUR")" ]; then
  sd_set_link "$SD_PREVIOUS" "$CUR"
fi
sd_set_link "$SD_CURRENT" "$PREV"
sd_clear_promoting "$PREV"
PROMOTING_WRITTEN=false
sd_log "rolled back to $PREV with a restored DB. Lost: everything after $SRC was taken."
# link を付け替えた時点で rollback は成功。audit と rolled_back.json を先に書き、後の credentiald の
# 失敗（exit 3）で EXIT trap が failed に書き換えないようにする。
sd_audit finish "$AUDIT_FILE" 0
AUDIT_FINISHED=true
# ADR 2026-11-11-cos-skill-sync D2: 戻した先の release の CoS の skill を KB に写す（失敗は exit 4）。
SKILLS_SYNCED=true
sd_sync_cos_skills "$PREV_DIR" || SKILLS_SYNCED=false
# credentiald は link の付け替え・印の片付けの後に切り替える（失敗しても rollback は取り消さない）。
if ! sd_credentiald_after_switch "$PREV_DIR" "$PREV" "$CUR"; then
  echo "rollback.sh: rolled back to $PREV, but the credentiald switch failed (see $PREV_DIR/credentiald_switch_failed.json)" >&2
  exit 3
fi
if [ "$SKILLS_SYNCED" != true ]; then
  echo "rollback.sh: rolled back to $PREV, but sync-skills.sh failed" >&2
  exit 4
fi
