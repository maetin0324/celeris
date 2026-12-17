#!/usr/bin/env bash
# 実 LLM の pilot の launcher（scripts/dev/long-horizon-pilot-llm.sh --harness config）が起動を断る順の試験（LLM 0・数秒）。
# 使い方: bash scripts/dev/long-horizon-pilot/test-launcher-refusals.sh（引数なし。一時 dir は mktemp -d。外部 network に出ない）
#
# 守る不変条件: 承認の門（pilot_budget.py init → pilot_gate.check_approval の 1 か所）は、他の設定の検査（--llm-config・
# --cos-route・node・CARGO_TARGET_DIR）と cargo build より先に断る。この順の検出は以前は test-long-horizon-pilot.sh の手順 3
# だけで、その script（一時 daemon・約 1050 秒）は test-affected も release gate も走らせない。この script は daemon も
# cargo build も起こさないので、test-affected.sh が launcher と long-horizon-pilot/ の変更で走らせる。
#
# (1) CELERIS_RUN_ID がある → exit 2『inside a Celeris worker run』（worker の run の中では承認があっても起こさない）
# (2) 承認の記録が無い → exit 2『approval record』
# (3) 期限切れの承認・--llm-config /dev/null → exit 2『approval expired』
# (4) scope.cases の外の case・--llm-config /dev/null → exit 2『does not cover』
# (5) 人でない approved_by・--llm-config /dev/null → exit 2『approval must be by a human』
# (6) 期限内の有効な承認・--llm-config /dev/null（通常の file でない） → exit 2『--llm-config <toml> is required』
# (7) 期限内の有効な承認・通常の file の --llm-config・--cos-route 無し → exit 2『--cos-route must not be empty』
# (1)〜(5) は ledger（<out>/pilot-budget.json）を書かない。どの場合も cargo を起こさない（PATH の先頭の偽の cargo が
# 呼ばれたら印を残し、失敗にする）。
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
launcher="$root/scripts/dev/long-horizon-pilot-llm.sh"
tmp="$(mktemp -d)"
cleanup() { rm -rf "$tmp"; }
trap cleanup EXIT
fail() { echo "test-launcher-refusals: FAIL: $*" >&2; exit 1; }
command -v python3 >/dev/null || fail "python3 is missing"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$tmp/target}"

mkdir "$tmp/bin"
cat >"$tmp/bin/cargo" <<SH
#!/bin/sh
: >"$tmp/cargo-called"
exit 97
SH
chmod +x "$tmp/bin/cargo"

approval() { # file expires_at approved_by
    python3 -I - "$@" <<'PY'
import json, sys
path, expires, by = sys.argv[1:4]
json.dump({"approval_id": "test-launcher-refusals", "approved_by": by, "approved_at": "2026-01-01T00:00:00Z",
           "expires_at": expires, "account": "a", "model": "m", "harness": "h",
           "scope": {"cases": ["C11"], "arms": ["new"], "environment": "non-production"},
           "limits": {"max_usd": 1, "max_wall_secs": 86400}}, open(path, "w"))
PY
}
future="$(python3 -I -c 'import datetime as d; print((d.datetime.now(d.timezone.utc) + d.timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ"))')"
approval "$tmp/expired.json" 2026-01-02T00:00:00Z human:x
approval "$tmp/valid.json" "$future" human:x
approval "$tmp/not-human.json" "$future" agent:x
: >"$tmp/llm.toml"
route='[{ source = "x", model = "y" }]'

# expect <名前> <exit> <文言> <ledger: none|written> <command...>。CELERIS_RUN_ID を外し、偽の cargo を PATH の先頭に置く。
expect() {
    local name="$1" want="$2" text="$3" ledger="$4" rc
    shift 4
    set +e
    env -u CELERIS_RUN_ID PATH="$tmp/bin:$PATH" "$@" --out "$tmp/out-$name" >"$tmp/$name.log" 2>&1
    rc=$?
    set -e
    { [ "$rc" -eq "$want" ] && grep -qF -- "$text" "$tmp/$name.log"; } \
        || { cat "$tmp/$name.log" >&2; fail "$name: exit $rc, expected exit $want and '$text'"; }
    [ ! -e "$tmp/cargo-called" ] || fail "$name: cargo was started before the refusal"
    case "$ledger" in
        none) [ ! -e "$tmp/out-$name/pilot-budget.json" ] || fail "$name: the ledger was written for a refused approval" ;;
        written) [ -f "$tmp/out-$name/pilot-budget.json" ] || fail "$name: no ledger for a valid approval" ;;
    esac
    echo "test-launcher-refusals: $name: exit $rc ($text)" >&2
}

expect run-id 2 "inside a Celeris worker run" none env CELERIS_RUN_ID=test bash "$launcher" --harness config \
    --approval "$tmp/valid.json" --llm-config "$tmp/llm.toml" --cos-route "$route" --cases C11 --arms new
expect no-approval 2 "approval record" none bash "$launcher" --harness config --llm-config /dev/null \
    --cos-route "$route" --cases C08 --arms new
expect expired 2 "approval expired" none bash "$launcher" --harness config --llm-config /dev/null \
    --approval "$tmp/expired.json" --cos-route "$route" --cases C11 --arms new
expect out-of-scope 2 "does not cover C10" none bash "$launcher" --harness config --llm-config /dev/null \
    --approval "$tmp/valid.json" --cos-route "$route" --cases C11,C10 --arms new
expect not-human 2 "approval must be by a human" none bash "$launcher" --harness config --llm-config /dev/null \
    --approval "$tmp/not-human.json" --cos-route "$route" --cases C11 --arms new
expect llm-config 2 "--llm-config <toml> is required" written bash "$launcher" --harness config --llm-config /dev/null \
    --approval "$tmp/valid.json" --cos-route "$route" --cases C11 --arms new
expect cos-route 2 "--cos-route must not be empty" written bash "$launcher" --harness config \
    --llm-config "$tmp/llm.toml" --approval "$tmp/valid.json" --cases C11 --arms new
echo "test-launcher-refusals: ok (7 refusals, cargo not started)"
