#!/usr/bin/env bash
# Phase SD-2（ADR-0041 §8）: release.sh の `cargo-test` 段は `scripts/dev/test-parallel.sh`
# （`cargo nextest run --workspace` + `cargo test --doc --workspace`）を回し、
#   (1) 通れば gate.json の `cargo_test` に runner / バイナリ数（nextest + doc-test）/ 合格・失敗・無視 / 並列数と、
#       合格・無視の内訳（nextest_passed・nextest_skipped・doc_passed・doc_ignored）が入る。nextest の Summary 行に
#       `(1 slow)` のような括弧の注記が付いても nextest の通過数を数える（ADR 2026-11-20-release-record-summary-log D1）
#   (2) nextest のテストが 1 つでも落ちたら gate が `cargo-test` で落ち、リリースを作らず、`.build/<sha12>/gate.json`
#       の `cargo_test.failed` に数が残る（後の段は回らない）
#   (3) doc-test が落ちても同じく落ちる
#   (2b) scripts/selfdeploy/tests/ の試験（cargo の試験 celeris::selfdeploy_scripts。ADR 2026-12-16-selfdeploy-tests-run-from-cargo D1）
#       が落ちても (2) と同じく gate が cargo-test で落ち、gate.json の段に exit と秒、`.build/<sha12>/.gate-cargo-test.log` に
#       落ちた script の名前が残る
#   (4) nextest が exit 0 でも Starting / Summary の行が無い（＝全部走った証拠が無い）なら落ちる
#   (5) cargo-nextest が無ければ、作業ツリーを作る前に入れ方を示して落ちる
#   (6) `SD_GATE_TEST_RUNNER=cargo-test` なら従来の `cargo test --workspace` を回し、runner = cargo-test
# 偽の cargo / pnpm / node / celerisctl を使い、本番のパス・ネットワークには触れない（一時ディレクトリだけ）。
set -euo pipefail
# 理由: worker の環境は本番の CELERIS_LOGS_DIR を継ぎ、継いだままだと台本が偽の要約の行を本番の release-records.jsonl に足す。
unset CELERIS_BACKUPS_DIR CELERIS_LOGS_DIR

here="$(cd "$(dirname "$0")/.." && pwd)"
root="$(mktemp -d)"
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/bin" "$root/config" "$root/state/releases"
: >"$root/config/config.toml"

fail() {
  echo "FAIL: $*" >&2
  [ -f "$root/release.out" ] && tail -n 40 "$root/release.out" >&2
  exit 1
}

# 偽の cargo / pnpm / node / celerisctl、偽の木（$repo）と new_commit は共有の fixture が用意する。偽の cargo の nextest の
# Summary 行は注記付き（`7 passed (1 slow), 2 skipped`・失敗は `6 passed (1 slow, 1 leaky), 1 failed, 2 skipped`）で、
# FAKE_* の env の意味も fixture の冒頭にある。
. "$here/tests/fixtures/release-gate-tree.sh"

run_release() {
  : >"$root/cargo.log"
  CELERIS_STATE_DIR="$root/state" CELERIS_CONFIG_DIR="$root/config" CELERIS_CONFIG="$root/config/config.toml" \
    SD_REPO="$repo" SD_CELERISCTL="$root/bin/celerisctl" SD_PNPM_SHIM_DIR="$root/bin" \
    CARGO_LOG="$root/cargo.log" FAKE_SCRATCH="$root/scratch" SD_RELEASE_PRUNE=0 \
    PATH="$root/bin:$PATH" bash "$here/release.sh" "$1" >"$root/release.out" 2>&1
}

# `gate_is <gate.json> <python expr over g>`
gate_is() {
  python3 - "$1" "$2" <<'PY'
import json, sys
g = json.load(open(sys.argv[1], encoding="utf-8"))
steps = {s["step"]: s for s in g["steps"]}
sys.exit(0 if eval(sys.argv[2], {"g": g, "steps": steps}) else 1)
PY
}

# ---- 1. 通る: counts と並列数 ----
c="$(new_commit)"
c12="${c:0:12}"
CELERIS_TEST_JOBS=3 run_release "$c" || fail "release with passing tests failed"
g="$root/state/releases/$c12/gate.json"
gate_is "$g" "g['ok'] and steps['cargo-test']['exit'] == 0" || fail "cargo-test step did not pass"
# `passed` 8 = nextest_passed 7（注記 `(1 slow)` の付いた行から数える）+ doc_passed 1、`ignored` 2 = nextest_skipped 2 + doc_ignored 0。
gate_is "$g" "{k: g['cargo_test'][k] for k in ('runner', 'binaries', 'nextest_binaries', 'doc_binaries', 'passed', 'failed', 'ignored', 'nextest_passed', 'nextest_skipped', 'doc_passed', 'doc_ignored', 'jobs')} == {'runner': 'nextest', 'binaries': 3, 'nextest_binaries': 2, 'doc_binaries': 1, 'passed': 8, 'failed': 0, 'ignored': 2, 'nextest_passed': 7, 'nextest_skipped': 2, 'doc_passed': 1, 'doc_ignored': 0, 'jobs': 3}" \
  || fail "cargo_test summary is wrong: $(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["cargo_test"])' "$g")"
grep -q -- '^nextest run --workspace --no-fail-fast .*--test-threads 3' "$root/cargo.log" || fail "nextest did not get --test-threads 3: $(cat "$root/cargo.log")"
grep -qx 'test --doc --workspace --color never' "$root/cargo.log" || fail "doc-tests did not run"
if grep -qx 'test --workspace' "$root/cargo.log"; then fail "plain cargo test --workspace ran with the nextest runner"; fi
# ADR 2026-11-08-health-enforcement-loop D1.4: 作った release に検査器と CHECKER_TREE が入る（中身の照合は repo_health_bundle.sh）。
rh="$root/state/releases/$c12/repo-health"
[ -f "$rh/scripts/dev/repo-health/repo_health.py" ] && [ -f "$rh/scripts/dev/source-size-report.py" ] \
  || fail "release lacks the bundled repo-health checker under $rh"
[ "$(cut -d' ' -f1 "$rh/CHECKER_TREE" | tr '\n' ' ')" = "repo-health source-size-report " ] \
  || fail "release repo-health/CHECKER_TREE is wrong: $(cat "$rh/CHECKER_TREE" 2>&1)"

# ---- 2. nextest のテストが落ちる → gate が cargo-test で落ち、リリースは無く、失敗数が残る ----
c="$(new_commit)"
c12="${c:0:12}"
if FAKE_NEXTEST_FAIL=1 run_release "$c"; then fail "release succeeded although a test failed"; fi
[ ! -e "$root/state/releases/$c12" ] || fail "a release was created although a test failed"
g="$root/state/releases/.build/$c12/gate.json"
[ -f "$g" ] || fail "no gate.json for the failed gate"
gate_is "$g" "not g['ok'] and g['failed_step'] == 'cargo-test' and steps['cargo-test']['exit'] != 0" || fail "gate did not fail at cargo-test"
# 失敗の Summary 行も注記付き（`6 passed (1 slow, 1 leaky), 1 failed, 2 skipped`）。`passed` 7 = nextest 6 + doc-test 1。
gate_is "$g" "{k: g['cargo_test'][k] for k in ('passed', 'failed', 'ignored', 'nextest_passed', 'nextest_skipped', 'doc_passed', 'doc_ignored', 'nextest_exit')} == {'passed': 7, 'failed': 1, 'ignored': 2, 'nextest_passed': 6, 'nextest_skipped': 2, 'doc_passed': 1, 'doc_ignored': 0, 'nextest_exit': 100}" \
  || fail "failed count not recorded: $(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["cargo_test"])' "$g")"
gate_is "$g" "'cargo-clippy' not in steps" || fail "a step after cargo-test ran"
# doc-test は nextest が落ちても回す（全部の失敗を 1 回で出す）。
grep -qx 'test --doc --workspace --color never' "$root/cargo.log" || fail "doc-tests were not run after a nextest failure"

# ---- 2b. selfdeploy の script の試験が落ちる → gate が cargo-test で落ち、段の記録と落ちた script の名前が残る ----
c="$(new_commit)"
c12="${c:0:12}"
if FAKE_NEXTEST_FAIL=1 FAKE_NEXTEST_FAIL_NAME='celeris::selfdeploy_scripts promote_live_abort' run_release "$c"; then
  fail "release succeeded although a selfdeploy script test failed"
fi
[ ! -e "$root/state/releases/$c12" ] || fail "a release was created although a selfdeploy script test failed"
g="$root/state/releases/.build/$c12/gate.json"
gate_is "$g" "not g['ok'] and g['failed_step'] == 'cargo-test' and steps['cargo-test']['exit'] == 100 and steps['cargo-test']['secs'] >= 0 and not steps['cargo-test']['skipped'] and g['cargo_test']['failed'] == 1" \
  || fail "selfdeploy script failure was not recorded in gate.json: $(cat "$g")"
grep -qx 'test-parallel: failed: celeris::selfdeploy_scripts promote_live_abort' "$root/state/releases/.build/$c12/.gate-cargo-test.log" \
  || fail "the failed selfdeploy script is not named in .gate-cargo-test.log"

# ---- 3. doc-test が落ちる → 落ちる ----
c="$(new_commit)"
c12="${c:0:12}"
if FAKE_DOC_FAIL=1 run_release "$c"; then fail "release succeeded although a doc-test failed"; fi
g="$root/state/releases/.build/$c12/gate.json"
gate_is "$g" "not g['ok'] and g['failed_step'] == 'cargo-test' and g['cargo_test']['failed'] == 1" || fail "doc-test failure did not fail the gate"

# ---- 4. nextest が exit 0 でも集計の行が無い → 落ちる ----
c="$(new_commit)"
c12="${c:0:12}"
if FAKE_NEXTEST_NOSUMMARY=1 run_release "$c"; then fail "release succeeded without proof that every binary ran"; fi
g="$root/state/releases/.build/$c12/gate.json"
gate_is "$g" "not g['ok'] and g['failed_step'] == 'cargo-test' and g['cargo_test']['summary_parsed'] is False" \
  || fail "missing nextest summary did not fail the gate"

# ---- 5. cargo-nextest が無い → 作業ツリーを作る前に入れ方を示して落ちる ----
c="$(new_commit)"
rm -rf "$root/state/releases/.build/tree"
if FAKE_NO_NEXTEST=1 run_release "$c"; then fail "release succeeded without cargo-nextest"; fi
grep -q 'cargo install cargo-nextest --locked --version 0.9.146' "$root/release.out" || fail "missing install instructions"
[ ! -e "$root/state/releases/.build/tree" ] || fail "build tree was created before the nextest check"

# ---- 6. SD_GATE_TEST_RUNNER=cargo-test → 従来の cargo test --workspace ----
# この runner は nextest を回さず、release.sh の cargo_test_summary_json が `cargo test` の `test result:` 行を数える
# （test-parallel.sh を通らない）。nextest と doc-test を分けて数えないので nextest_passed などの内訳の欄を持たない。
# dict の完全一致はそのまま残し、内訳の欄が無い形を固定する（ADR 2026-11-20-release-record-summary-log D1）。
FAKE_NO_NEXTEST=1 SD_GATE_TEST_RUNNER=cargo-test run_release "$c" || fail "release with the cargo-test runner failed"
c12="${c:0:12}"
g="$root/state/releases/$c12/gate.json"
gate_is "$g" "g['cargo_test'] == {'runner': 'cargo-test', 'binaries': 2, 'passed': 5, 'failed': 0, 'ignored': 1}" \
  || fail "legacy cargo_test summary is wrong"
grep -qx 'test --workspace' "$root/cargo.log" || fail "cargo test --workspace did not run"

# ---- 7. リリースに同梱した release.sh（scripts/ に平らに置かれ、dev/ が無い）からでも runner が見つかる ----
# 配送の prepare.sh は `current/scripts/release.sh` を起こす。以前は `current/dev/test-parallel.sh` を探して落ちていた。
bundled="$root/state/releases/$c12/scripts"
[ -f "$bundled/release.sh" ] && [ ! -e "$bundled/../dev" ] || fail "unexpected bundled layout under $bundled"
c="$(new_commit)"
c12="${c:0:12}"
: >"$root/cargo.log"
CELERIS_STATE_DIR="$root/state" CELERIS_CONFIG_DIR="$root/config" CELERIS_CONFIG="$root/config/config.toml" \
  SD_REPO="$repo" SD_CELERISCTL="$root/bin/celerisctl" SD_PNPM_SHIM_DIR="$root/bin" \
  CARGO_LOG="$root/cargo.log" FAKE_SCRATCH="$root/scratch" SD_RELEASE_PRUNE=0 \
  PATH="$root/bin:$PATH" bash "$bundled/release.sh" "$c" >"$root/release.out" 2>&1 \
  || fail "release from the bundled release.sh failed"
gate_is "$root/state/releases/$c12/gate.json" "g['ok'] and g['cargo_test']['runner'] == 'nextest'" \
  || fail "bundled release.sh did not run the nextest runner"

echo "release_parallel_test_gate: ok"
