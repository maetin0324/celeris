#!/usr/bin/env bash
# ADR 2026-11-04-project-controller A9・long-horizon-bench D9: 非本番の長時間 pilot を実 daemon で流す（1 本の script）。
#
#   bash scripts/dev/long-horizon-pilot-llm.sh --harness stub   --out <dir> [--cases C08] [--arms new,old.passive] [--seeds 1]
#   bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out <dir> [--cases C06] [--arms new] [--seeds 1]
#   bash scripts/dev/long-horizon-pilot-llm.sh --harness config --approval <人の承認の json> --llm-config <toml> \
#       --cos-route '<toml の配列>' [--out <dir>] [--cases C11,C06,C10] [--seeds 1,2] [--max-wall-secs N] [--total-wall-secs N]
#
# 試行の順は seed → case → arm（--seeds の既定は 1。seed は driver の --seed に渡り、試行の id と arm-map の seed になる）。
# 試行の計画・上限・止める条件は long-horizon-pilot/pilot_budget.py が決め、ledger `<out>/pilot-budget.json` に書く
# （ADR 2026-12-07-goal-loop-real-llm-loop D2・D3 と付記。この script は判定せず呼ぶだけ）:
# - --harness config: 試行の daemon の max_usd_per_day = min(case.json の budget.usd_per_trial, 承認の max_usd − それまでの
#   試行の実測の和)、試行の壁時計 = min(budget.wall_secs_per_trial, --max-wall-secs)。case.json に欄が無ければ exit 2。
#   --total-wall-secs は承認の max_wall_secs 以下の総量（超えれば exit 2、既定は承認の値）で、試行は最初の試行の開始から
#   総量 − 3600 秒まで起こす。試行の前と後に止める判定（usd_missing・usd_cap・wall_cap・approval_expired・approval_invalid）
#   に当たれば残りの試行を起こさず、終わった試行の raw を採点して ledger の stopped_by に理由を書き exit 3。
# - stub・config-stub は USD の上限を使わない。--total-wall-secs は全試行が分け合う共有の期限だけ（開始の締切なし）。
#
# 試行ごとに一時 home（$TMPDIR か --state-root の下）に daemon（一時 DB・loopback の port）を起こし、使い捨ての
# `pilot:<case>-<seed>` 案件を作って、`new`（controller enabled）か `old.passive`（mode off、人の発言 1 回で従来の
# CoS が起票）を流す。終わったら DB を読み取り専用で開いて facts（dataset long_horizon_llm_pilot）・arm-map・作業 tree・
# ops（操作の記録）を書き、`celeris-campaign long-horizon-grade --tier llm_pilot` で採点・集計する。
#
# - `--harness stub` は LLM を呼ばない（scripts/dev/long-horizon-pilot/stub_harness.py）。経路の確認用で、raw を
#   v2 の実 LLM raw の dir（$llm_dir）に書かない（実 LLM の raw と混ぜない）。v1 の raw（2026-11-04-long-horizon/）の下には
#   どちらの harness でも書かない。
# - `--harness config-stub` は `--harness config` と同じ driver の経路（人の書く `--llm-config` をそのまま足す）に、
#   LLM を呼ばない agent（stub_harness.py --from-objective）の TOML を渡す。agent は実 LLM と同じ入口（task の
#   objective・acceptance）だけを読み、公開の command も objective から見つける（ADR 2026-11-05-phase3-p0d）。
# - C06 の公開は driver が worker の外で起こす broker（long-horizon-pilot/pilot_effect.py）が記録し、承認は daemon の
#   approvals API で人の token が決める。`LONG_HORIZON_PILOT_STUB_TAMPER=1`（stub だけ。陰性の試験）は stub に記録への
#   書き込みを試させ、driver が observation_failed で落ちることを確かめる。`LONG_HORIZON_PILOT_STUB_FORGE=1`（stub・
#   config-stub。陰性の試験）は worker に token を探させて承認の偽造を試させ、どの token も API に通らないことを
#   driver が確かめる。API の token は試行ごとの乱数で、home の外の私的な dir に daemon・broker の起動の間だけ置く。
# - `--harness config` は実 LLM。人が書いた `--llm-config`（[llm_sources]・[harnesses]・[route_defaults]・
#   [harness_selection]・[accounts] 等）をそのまま config に足す。人の承認の記録（--approval。approval_id・
#   approved_by human:<名前>・expires_at・scope の cases/arms/environment・limits の max_usd/max_wall_secs）が要り、
#   pilot_budget.py init（pilot_gate.check_approval）が期限切れ・範囲外・不備を --llm-config・--cos-route の検査と
#   build より先に断る（ADR 2026-11-06-phase5-n1-pilot-measurement-contract）。
#   Celeris の worker の run の中（CELERIS_RUN_ID がある）では起こさない（ADR 2026-10-07 worker-no-subagents）。
#   24〜72h の実稼働はこの script の範囲外（人の別途の承認）。
# - 採点の後に pilot_gate.py judge が測定の契約（usage・cache・USD の欠測、CoS の run、追記専用、拒否・漏洩・二重作用、
#   上限）を判定し、`<out>/grade/pilot-gate.json` と pc_rollout.py 用の `<out>/grade/pilot-facts.json` を書く。
#   欠測は合格にしない（verdict unknown）。stub・config-stub の G7 は pending。
# - `--harness config`・`config-stub` は試行の前に事前の確認（long-horizon-pilot/worker_env_probe.py）を流す: 同じ build の
#   daemon を試行と同じ起動の形で起こし、LLM 0 の worker の run が run の環境のまま `command -v celerisctl` と C11 の開始時の
#   戦略 v1 への `celerisctl strategy check` を流す。結果は API で読み、path が `$CARGO_TARGET_DIR/debug/celerisctl` と同じ file で
#   exit 0 のときだけ試行を起こす。違えば実 LLM を起こさず、理由を stderr に 1 行出して exit 1（ADR 2026-12-07-goal-loop-real-llm-loop
#   の付記 2026-12-16（pivot-fix8）D4。試験は long-horizon-pilot/test_worker_env_probe.py）。`--harness stub` では流さない。
# - 本番の DB・daemon・config・release に触れない（--state-root が本番の dir なら driver が断る）。
# - 試行の daemon が task の run の route を出せなくなったら（承認の account の枠切れなど）、driver が op route_refused を
#   `<out>/ops/route-refused-<case>-<arm>-s<seed>.json` と `<out>/ops/<trial>.json` に書いて試行を end=route_refused で終え、
#   exit 4 で返す。この script は pilot_budget.py stop --reason route_refused で ledger に止めた理由を書き（その試行の費用は
#   facts から usd_spent に足す）、残りの試行を起こさず、終わった試行を採点して exit 4（ADR 2026-12-14-pilot-route-refusal-stop）。
# - 試行ごとに stderr へ 1 行 `long-horizon-pilot-llm: trial <case> <arm> s<seed> end=<end> phase=<phase> roots=<statuses>
#   wall=<秒> goal_grader=<o>:<result>,...` を出す（driver.py の end_line。end は driver の END_VALUES）。
#   stub・config-stub で end=wall_limit の試行があれば、全試行の raw を書いて採点した後に exit 1（切られた模擬の試行を確認の
#   合格にしない。ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 trial-cut）。--harness config の壁時計の停止は
#   承認の上限で止まることなので、この判定はしない（exit は下の 3 の意味のまま）。
# exit: 0 = 全試行が終わり採点できた（--harness config は gate も pass）、1 = 失敗（stub・config-stub の試行が壁時計で
#       切られたとき、事前の確認が通らないときを含む）、2 = 使い方の誤り・承認が無い・
#       case.json に上限が無い、3 = 止める条件で止めた（pilot-budget.json の stopped_by）か、--harness config で gate が
#       pass でない（欠測・上限超え・拒否など。pilot-gate.json を読む）、4 = 試行の daemon が route を出せず止めた（op route_refused
#       を読む。gate の結果は pilot-gate.json）。判定の順は exit 1（stub・config-stub の end=wall_limit）→ 4 → 3。
set -euo pipefail

usage() { sed -n '3,6p' "$0" >&2; exit 2; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
harness="" out="" cases="C08" arms="new,old.passive" seeds="1" llm_config="" cos_route="[]" state_root="" max_wall="" approval="" total_wall=""
while [ $# -gt 0 ]; do
    case "$1" in
        --harness) harness="$2"; shift 2 ;;
        --out) out="$2"; shift 2 ;;
        --cases) cases="$2"; shift 2 ;;
        --arms) arms="$2"; shift 2 ;;
        --seeds) seeds="$2"; shift 2 ;;
        --llm-config) llm_config="$2"; shift 2 ;;
        --cos-route) cos_route="$2"; shift 2 ;;
        --state-root) state_root="$2"; shift 2 ;;
        --max-wall-secs) max_wall="$2"; shift 2 ;;
        --total-wall-secs) total_wall="$2"; shift 2 ;;
        --approval) approval="$2"; shift 2 ;;
        *) usage ;;
    esac
done
fail() { echo "long-horizon-pilot-llm: FAIL: $*" >&2; exit 1; }
# v1 の raw（a9/）は改変しない（ADR phase3 I6）。v2 の実 LLM raw の既定の置き場は別の dir。
llm_dir="$root/agent-docs/progress/2026-11-05-phase3/llm-v2"
v1_dir="$root/agent-docs/progress/2026-11-04-long-horizon"
case "$harness" in
    stub|config-stub)
        [ -n "$out" ] || usage
        max_wall="${max_wall:-300}"
        ;;
    config)
        if [ -n "${CELERIS_RUN_ID:-}" ]; then
            echo "long-horizon-pilot-llm: refusing to start LLM runs inside a Celeris worker run (CELERIS_RUN_ID is set)" >&2
            exit 2
        fi
        if [ ! -f "$approval" ]; then
            echo "long-horizon-pilot-llm: the real LLM pilot needs a person's approval record (--approval <json>)" >&2
            exit 2
        fi
        approval="$(cd "$(dirname "$approval")" && pwd)/$(basename "$approval")"
        out="${out:-$llm_dir}"
        ;;
    *) usage ;;
esac
command -v python3 >/dev/null || fail "python3 is missing"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
case "$out" in "$v1_dir"*) fail "raw must not be written under the v1 raw ($v1_dir)" ;; esac
if [ "$harness" != config ]; then
    case "$out" in "$llm_dir"*) fail "stub raw must not be written to $llm_dir" ;; esac
fi
# 承認の門と試行の計画・上限（承認の記録の不備・期限切れ・範囲外、--total-wall-secs、case.json の上限の欠けは exit 2）。
# 判定は pilot_budget.py init（pilot_gate.check_approval）の 1 か所だけ。承認の拒否を他の設定の検査（--llm-config・
# --cos-route・node・CARGO_TARGET_DIR）と cargo build より先に出す（scripts/dev/long-horizon-pilot/test-launcher-refusals.sh
# が順を確かめる）。ledger は $out に置くので、$out の検査だけはこの前に要る。
budget="$root/scripts/dev/long-horizon-pilot/pilot_budget.py"
ledger="$out/pilot-budget.json"
python3 -I "$budget" init --ledger "$ledger" --fixtures "$root/tests/fixtures/long-horizon" --harness "$harness" \
    --cases "$cases" --arms "$arms" --seeds "$seeds" ${approval:+--approval "$approval"} \
    ${max_wall:+--max-wall-secs "$max_wall"} ${total_wall:+--total-wall-secs "$total_wall"} || exit $?
if [ "$harness" = config ]; then
    [ -f "$llm_config" ] || { echo "long-horizon-pilot-llm: --llm-config <toml> is required" >&2; exit 2; }
    [ "$cos_route" != "[]" ] || { echo "long-horizon-pilot-llm: --cos-route must not be empty for --harness config" >&2; exit 2; }
fi
command -v node >/dev/null || fail "node is missing"
: "${CARGO_TARGET_DIR:?CARGO_TARGET_DIR is required}"
unset CELERIS_RUN_DB CELERIS_DB CELERIS_FOLLOWUPS_FILE CELERIS_TASK_ID CELERIS_CONFIG CELERIS_HOME \
    CELERIS_COS_RUN_CREDENTIAL CELERIS_API_PRINCIPAL CELERIS_API_TOKEN CELERIS_API_URL CELERIS_SCRIPT_BUNDLE_DIR || true

# daemon と celerisctl を 1 回の build で作る（同じ木の同じ build。worker の run の PATH の先頭は daemon の exe の dir。
# ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-16（pivot-fix8）D1）。
(cd "$root" && cargo build -q -p celeris --bin celeris -p celeris-script --bin script-deploy \
    -p celeris-campaign --bin celeris-campaign -p celerisctl --bin celerisctl) || fail "build failed"
bin="$CARGO_TARGET_DIR/debug"
work="$(mktemp -d "${state_root:-${TMPDIR:-/tmp}}/long-horizon-pilot.XXXXXX")"
cleanup() { chmod -R u+w "${work:?}" 2>/dev/null || true; rm -rf "${work:?}"; }
trap cleanup EXIT
if [ "$harness" != stub ]; then
    # 付記 pivot-fix8 D4: 試行の前に、同じ daemon の binary の LLM 0 の worker の run で `celerisctl strategy check` が
    # この build の celerisctl で exit 0 になることを確かめる（判定は worker_env_probe.py。通らなければ理由を 1 行出して exit 1）。
    python3 -I "$root/scripts/dev/long-horizon-pilot/worker_env_probe.py" probe --celeris "$bin/celeris" \
        --celerisctl "$bin/celerisctl" --fixtures "$root/tests/fixtures/long-horizon" --state "$work/worker-env-probe" || exit 1
fi
if [ ! -d "$root/control-ts/node_modules" ]; then
    (cd "$root/control-ts" && pnpm install --offline --frozen-lockfile >/dev/null) || fail "control-ts dependencies are missing"
fi
(cd "$root/control-ts" && SC_BUILD="$root/control-ts/scripts/build-bundle.mjs" SC_OUT="$work/bundle" \
    node --input-type=module -e 'const { buildBundle } = await import(process.env.SC_BUILD); await buildBundle({ outDir: process.env.SC_OUT });' >/dev/null) \
    || fail "control-ts bundle failed"

rm -rf "${out:?}/facts" "${out:?}/arm-map" "${out:?}/trials" "${out:?}/ops" "${out:?}/grade"
forge_arg=""
if [ "${LONG_HORIZON_PILOT_STUB_FORGE:-}" = 1 ]; then
    # 陰性の試験用（stub・config-stub だけ）: worker が token を探して承認を偽造しようとする（通れば試行は失敗）。
    [ "$harness" != config ] || fail "LONG_HORIZON_PILOT_STUB_FORGE is only for --harness stub|config-stub"
    forge_arg=', "--forge"'
fi
if [ "$harness" = config ]; then
    set -- --harness config --harness-label config --llm-config "$llm_config" --cos-route "$cos_route" \
        --cos-max-turns 40 --cos-max-wall 1800
elif [ "$harness" = config-stub ]; then
    # 実 LLM の代わりの agent を config harness の TOML として書く（LLM は呼ばない）。
    agent="$root/scripts/dev/long-horizon-pilot/stub_harness.py"
    # 試験用の絞り（config-stub だけ）: CoS の返事を遅らせる秒数と、account の同時 run 数（worker・reviewer と CoS の重なりを作る）。
    delay_arg=""
    [ -z "${LONG_HORIZON_PILOT_STUB_COS_DELAY:-}" ] || delay_arg=", \"--cos-delay-secs\", \"$LONG_HORIZON_PILOT_STUB_COS_DELAY\""
    [ -z "${LONG_HORIZON_PILOT_STUB_WORKER_DELAY:-}" ] || delay_arg="$delay_arg, \"--worker-delay-secs\", \"$LONG_HORIZON_PILOT_STUB_WORKER_DELAY\""
    max_runs_line=""
    [ -z "${LONG_HORIZON_PILOT_STUB_MAX_RUNS:-}" ] || max_runs_line="max_runs = $LONG_HORIZON_PILOT_STUB_MAX_RUNS"
    cat >"$work/config-stub.toml" <<TOML
[adapters.fake]
command = ["python3", "-I", "$agent", "--from-objective"$delay_arg$forge_arg]

[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["model-1"]
$max_runs_line

[harnesses.claude_code]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.claude_code]
candidates = [{ source = "local", model = "model-1" }]

# stub の usage を daemon の USD 予算が数えられるように（費用不明の run は予算を止める）。
[budget_rates."model-1"]
input_per_million = 1.0
output_per_million = 5.0
cache_read_per_million = 0.1
cache_write_per_million = 2.0

[harness_selection]
execution_class_defaults = {}
rules = [{ harness = "claude_code", required_capabilities = [] }]
TOML
    set -- --harness config --harness-label config-stub --llm-config "$work/config-stub.toml" \
        --cos-route '[{ source = "local", model = "model-1" }]'
else
    set -- --harness stub
    # 陰性の試験用: stub が効果の記録に偽の行を足そうとする（driver は observation_failed で落ちる）。
    [ "${LONG_HORIZON_PILOT_STUB_TAMPER:-}" != 1 ] || set -- "$@" --stub-tamper
    [ "${LONG_HORIZON_PILOT_STUB_NO_OUTPUT:-}" != 1 ] || set -- "$@" --stub-no-output
    # 試験用（test-strategy-pivot-stub.sh）: 規則 9b の経路（戦略 v1 の root が review 不合格 → 台本の CoS の v2 → 試行 2）。
    # 値 free-question は次の版の書き手が strategy-approve-v<n> を 7 回目の試行 1 の形の自由文で出す（付記 2026-12-15（pivot-fix7））。
    # 値 returned-reasons は書き手が欠けた欄が 3 つある版を出し、次の run が返された理由を読んで直す（付記 2026-12-16（pivot-fix8））。
    case "${LONG_HORIZON_PILOT_STUB_PIVOT:-}" in
        "") ;;
        1) set -- "$@" --stub-pivot ;;
        free-question | returned-reasons) set -- "$@" "--stub-pivot=$LONG_HORIZON_PILOT_STUB_PIVOT" ;;
        *) fail "LONG_HORIZON_PILOT_STUB_PIVOT must be 1, free-question or returned-reasons" ;;
    esac
fi
[ "${LONG_HORIZON_PILOT_STUB_FORGE:-}" != 1 ] || set -- "$@" --forge
# 試行ごとに pilot_budget.py next が前の試行の費用を読み、止める条件を判定して次の試行と上限を出す。共有の期限
# （ADR 2026-11-06-cos-run-launch-accounting-and-drain D3）は最初の試行の開始から数え、全試行が同じ総量を分け合う。
stopped=0
cut=""
route_refused=""
while :; do
    set +e
    line="$(python3 -I "$budget" next --ledger "$ledger" --out "$out")"
    rc=$?
    set -e
    case "$rc" in
        0) [ -n "$line" ] || break ;;
        3) stopped=1; break ;;
        *) fail "pilot_budget.py next failed (exit $rc)" ;;
    esac
    read -r case arm seed trial_usd trial_wall started total expires <<EOF
$line
EOF
    trial_args=""
    [ "$trial_usd" = - ] || trial_args="--max-usd-per-day $trial_usd"
    [ "$total" = - ] || trial_args="$trial_args --approval-started-at $started --approval-wall-secs $total"
    [ "$expires" = - ] || trial_args="$trial_args --approval-expires-at $expires"
    name="$case-$arm-s$seed"
    echo "long-horizon-pilot-llm: seed $seed case $case arm $arm (max_usd_per_day=$trial_usd max_wall_secs=$trial_wall)" >&2
    rc=0
    python3 -I "$root/scripts/dev/long-horizon-pilot/driver.py" --state "$work/$name" --out "$out" \
        --fixtures "$root/tests/fixtures/long-horizon" --bundle "$work/bundle" --celeris "$bin/celeris" \
        --script-deploy "$bin/script-deploy" --case "$case" --arm "$arm" --seed "$seed" --max-wall-secs "$trial_wall" \
        $trial_args "$@" >"$work/$name.log" 2>&1 || rc=$?
    # 試行の log は driver の exit によらず raw に写す（$work は終わりに消える。落ちた試行の ops の全文は driver が
    # $out/ops/$name.at-exit.json に書く）。exit 4 は route を出せず止めた試行で、facts と summary の行は書かれている。
    mkdir -p "$out/ops"; cp "$work/$name.log" "$out/ops/$name.log"
    case "$rc" in
        0|4) ;;
        *) tail -40 "$work/$name.log" >&2
           fail "trial $case $arm seed $seed failed (exit $rc; log and ops: $out/ops/$name.log, $out/ops/$name.at-exit.json)" ;;
    esac
    summary="$(sed -n 's/^pilot: summary //p' "$work/$name.log")"
    [ -n "$summary" ] || fail "trial $case $arm seed $seed wrote no summary line (see $out/ops/$name.log)"
    echo "long-horizon-pilot-llm: $summary" >&2
    case "$summary" in *" end=wall_limit "*) cut="$cut $name" ;; esac
    if [ "$rc" -eq 4 ]; then
        python3 -I "$budget" stop --ledger "$ledger" --out "$out" --reason route_refused || fail "pilot_budget.py stop failed"
        route_refused="$name"
        break
    fi
done
if ! ls "$out"/facts/*.json >/dev/null 2>&1; then
    [ "$stopped" -eq 0 ] || { echo "long-horizon-pilot-llm: stopped before any trial finished: $ledger" >&2; exit 3; }
    fail "no trial wrote facts"
fi
"$bin/celeris-campaign" long-horizon-grade --tier llm_pilot --raw "$out" --fixtures "$root/tests/fixtures/long-horizon" \
    --out "$out/grade" || fail "long-horizon-grade --tier llm_pilot failed"
set +e
python3 -I "$root/scripts/dev/long-horizon-pilot/pilot_gate.py" judge --raw "$out" ${approval:+--approval "$approval"} \
    --out "$out/grade/pilot-gate.json" --pilot-facts "$out/grade/pilot-facts.json" >&2
gate_rc=$?
set -e
case "$gate_rc" in 0|1|3) ;; *) fail "pilot_gate.py judge failed (exit $gate_rc)" ;; esac
if [ "$harness" != config ] && [ -n "$cut" ]; then
    fail "wrote $out (harness $harness), but trials were cut by the wall limit (end=wall_limit):$cut"
fi
if [ -n "$route_refused" ]; then
    echo "long-horizon-pilot-llm: wrote $out (harness $harness), but trial $route_refused stopped: the trial daemon could not" \
        "route a run (op route_refused in $out/ops/route-refused-$route_refused.json; stopped_by=route_refused in $ledger)" >&2
    exit 4
fi
if [ "$stopped" -eq 1 ]; then
    echo "long-horizon-pilot-llm: wrote $out (harness $harness), but stopped before the remaining trials: $ledger" >&2
    exit 3
fi
if [ "$harness" = config ] && [ "$gate_rc" -ne 0 ]; then
    echo "long-horizon-pilot-llm: wrote $out (harness $harness), but the measurement gate is not pass: $out/grade/pilot-gate.json" >&2
    exit 3
fi
echo "long-horizon-pilot-llm: wrote $out (harness $harness)"
