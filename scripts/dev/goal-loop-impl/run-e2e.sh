#!/usr/bin/env bash
# ADR 2026-12-06-goal-loop-controller-holder D7: 本物の tick を通す E2E（LLM 0・非本番）の走らせ方。
#
# control-ts の buildBundle で本物の TS bundle を $TMPDIR に作り、CELERIS_SCRIPT_BUNDLE_DIR と
# CELERIS_SCRIPT_REQUIRE_BUNDLE=1 で、task-dispatch の試験のうち名前が <filter>（nextest の test() の正規表現）に
# 当たるものを流す。試験は GOAL_LOOP_IMPL_E2E_RAW_DIR（= <raw_dir>）に raw（e2e.jsonl）を書く。bundle が無い・
# 当たる試験が 0 件・SKIP の記録がある・試験が落ちたときは exit 1（黙って通らない）。試験が traces/*.json（子 3 の
# D2 の trace）を書いたときは negative.py check-trace と patterns.py judge（6 種）に通し、違反があれば exit 1。
#
# 一時 DB と $TMPDIR だけを使い、本番の DB・config・daemon に触れない。
# 使い方: bash scripts/dev/goal-loop-impl/run-e2e.sh <raw_dir> <filter>
#   例: bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/e2e-a" 'goal_loop_impl_e2e_a_'
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi
set -euo pipefail

fail() { echo "run-e2e: FAIL: $*" >&2; exit 1; }
[ $# -eq 2 ] || { echo "usage: $0 <raw_dir> <filter>" >&2; exit 2; }
raw="$1"
filter="$2"
[ -n "$filter" ] || fail "filter is empty"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$root"
command -v cargo >/dev/null || fail "cargo is missing"
cargo nextest --version >/dev/null 2>&1 || fail "cargo-nextest is missing"
command -v node >/dev/null || fail "node is missing"
command -v python3 >/dev/null || fail "python3 is missing"
[ -n "${CARGO_TARGET_DIR:-}" ] || fail "CARGO_TARGET_DIR is required"
unset CELERIS_RUN_DB CELERIS_DB CELERIS_FOLLOWUPS_FILE CELERIS_RUN_ID CELERIS_TASK_ID CELERIS_CONFIG CELERIS_HOME \
    CELERIS_COS_RUN_CREDENTIAL CELERIS_API_PRINCIPAL CELERIS_API_TOKEN CELERIS_API_URL CELERIS_SCRIPT_BUNDLE_DIR || true

mkdir -p "$raw"
raw="$(cd "$raw" && pwd)"
case "$raw" in
    /local/celeris/data/db*|/local/celeris/state*) fail "<raw_dir> must not be under the production state" ;;
esac
rm -f "$raw/e2e.jsonl" "$raw/nextest.log" "$raw/skip.log" "$raw/bundle_sha256.txt" "$raw/trace-check.log"
rm -rf "$raw/traces"

if [ ! -d control-ts/node_modules ]; then
    (cd control-ts && pnpm install --offline --frozen-lockfile >/dev/null) || fail "control-ts dependencies are missing"
fi
work="$(mktemp -d "${TMPDIR:-/tmp}/goal-loop-impl-e2e.XXXXXX")"
trap 'rm -rf "$work"' EXIT
bundle="$work/bundle"
(cd control-ts && SC_BUILD="$root/control-ts/scripts/build-bundle.mjs" SC_OUT="$bundle" \
    node --input-type=module -e 'const { buildBundle } = await import(process.env.SC_BUILD); await buildBundle({ outDir: process.env.SC_OUT });' >/dev/null) \
    || fail "control-ts bundle failed"
[ -s "$bundle/manifest.json" ] || fail "bundle has no manifest.json"
sha256sum "$bundle"/* | sed "s#$bundle/##" >"$raw/bundle_sha256.txt"

date -u +%Y-%m-%dT%H:%M:%SZ >"$raw/started_at.txt"
set +e
GOAL_LOOP_IMPL_E2E_RAW_DIR="$raw" CELERIS_SCRIPT_BUNDLE_DIR="$bundle" CELERIS_SCRIPT_REQUIRE_BUNDLE=1 \
    CELERIS_SCRIPT_SKIP_LOG="$raw/skip.log" \
    cargo nextest run --no-fail-fast -p task-dispatch --lib -E "test(/$filter/)" >"$raw/nextest.log" 2>&1
rc=$?
set -e
date -u +%Y-%m-%dT%H:%M:%SZ >"$raw/finished_at.txt"
tail -n 3 "$raw/nextest.log"
[ "$rc" -eq 0 ] || fail "nextest exited $rc (see $raw/nextest.log)"
[ ! -s "$raw/skip.log" ] || fail "bundle SKIP recorded: $(cat "$raw/skip.log")"
passed="$(grep -E 'Summary \[' "$raw/nextest.log" | tail -n 1 | sed -nE 's/.* ([0-9]+) tests? run: ([0-9]+) passed.*/\2/p')"
[ -n "$passed" ] && [ "$passed" -gt 0 ] || fail "no test matched '$filter'"
[ -s "$raw/e2e.jsonl" ] || fail "the tests wrote no raw ($raw/e2e.jsonl)"
# 試験が子 3 の D2 の trace（traces/*.json）を書いたときは、negative.py check-trace（D2 の形と D3 の goal_met）と
# patterns.py judge（6 種）にも通す。形の違反・goal_met が true でない・パターンの違反が 1 件でもあれば exit 1。
ntrace=0
if [ -d "$raw/traces" ]; then
    eval_dir="$root/scripts/dev/goal-loop-eval"
    for t in "$raw"/traces/*.json; do
        [ -e "$t" ] || continue
        ntrace=$((ntrace + 1))
        out="$(python3 -I "$eval_dir/negative.py" check-trace "$t" 2>&1)" || fail "negative.py check-trace: $out"
        echo "${out//$raw\//}" >>"$raw/trace-check.log"
        case "$out" in *"goal_met=true"*) ;; *) fail "goal_met is not true: $out" ;; esac
        pat="$(python3 -I "$eval_dir/patterns.py" judge --trace "$t" 2>&1)" || fail "patterns.py judge $t: $pat"
        viol="$(printf '%s' "$pat" | python3 -I -c 'import json,sys; v=json.load(sys.stdin); print(sum(1 for r in v["results"] if r["violated"]), len(v["results"]))')"
        echo "${t#"$raw"/}: patterns violated/rules = ${viol/ //}" >>"$raw/trace-check.log"
    done
    [ "$ntrace" -gt 0 ] || fail "traces/ has no trace"
fi
echo "run-e2e: $passed passed, $ntrace traces checked, raw in $raw"
