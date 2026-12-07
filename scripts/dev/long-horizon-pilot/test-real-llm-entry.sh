#!/usr/bin/env bash
# 実 LLM の閉ループの pilot の入口を LLM 0 で確かめる（ADR 2026-12-07-goal-loop-real-llm-loop D2・D4。unit pilot-loop）。
# 使い方: bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh（引数なし。一時 dir は mktemp -d。外部 network に出ない）
#
# (1) --harness stub --cases C11,C06,C10 --arms new,old.passive --seeds 1 が exit 0 で、6 試行が grade/grades.jsonl に載る。
# (2) --harness config-stub --cases C11 --arms new で、goal-grader/<trial>/o1/result.json の result が reached、
#     verdict.json の grader.kind が stub、check.txt の exit が 0。
# (3) negative.py run --lh-raw <(1) の out> が exit 0 か 1 で、case neg-lh-C11-s1 を含む。
# (4) (3) が作った C11 の trace を patterns.py judge --trace <file> に通すと exit 0 か 1（判定不能の 2 でない）。
# stub の結果は simulated で、実 LLM の有効性に数えない。
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
tmp="$(mktemp -d)"
cleanup() { chmod -R u+w "$tmp" 2>/dev/null || true; rm -rf "$tmp"; }
trap cleanup EXIT
fail() { echo "test-real-llm-entry: FAIL: $*" >&2; exit 1; }

echo "test-real-llm-entry: (1) stub C11,C06,C10 × new,old.passive × seed 1" >&2
bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness stub --out "$tmp/stub" \
    --cases C11,C06,C10 --arms new,old.passive --seeds 1 || fail "(1) stub run exited $?"

echo "test-real-llm-entry: (2) config-stub C11 × new" >&2
bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness config-stub --out "$tmp/config-stub" \
    --cases C11 --arms new --seeds 1 || fail "(2) config-stub run exited $?"

python3 -I - "$tmp/stub" "$tmp/config-stub" <<'PY' || fail "(1)(2) raw checks"
import json, pathlib, sys
stub, cstub = map(pathlib.Path, sys.argv[1:3])
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
grades = [json.loads(x) for x in (stub / "grade" / "grades.jsonl").read_text().splitlines() if x.strip()]
arms = {t.stem: json.loads(t.read_text()) for t in (stub / "arm-map").glob("*.json")}
want = {(c, a) for c in ("C11", "C06", "C10") for a in ("new", "old.passive")}
got = {(arms[g["trial"]]["case"], arms[g["trial"]]["arm"]) for g in grades if g["trial"] in arms}
need(len(grades) == 6 and got == want, f"(1) grades.jsonl: {len(grades)} rows, {sorted(got)}")
trials = [t.stem for t in (cstub / "arm-map").glob("*.json")]
need(len(trials) == 1, f"(2) config-stub trials: {trials}")
for trial in trials:
    d = cstub / "goal-grader" / trial / "o1"
    try:
        result = json.loads((d / "result.json").read_text())
        verdict = json.loads((d / "verdict.json").read_text())
        check = (d / "check.txt").read_text()
    except (OSError, ValueError) as e:
        errors.append(f"(2) {d}: {e}")
        continue
    need(result.get("result") == "reached", f"(2) result.json result: {result.get('result')}")
    need((verdict.get("grader") or {}).get("kind") == "stub", f"(2) verdict grader.kind: {verdict.get('grader')}")
    need("\nexit: 0\n" in check, f"(2) check.txt: {check[:300]}")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print(f"test-real-llm-entry: (1) 6 trials graded; (2) {trials[0]} o1 reached (stub)")
PY

echo "test-real-llm-entry: (3) negative.py run --lh-raw" >&2
set +e
python3 -I "$root/scripts/dev/goal-loop-eval/negative.py" run --out "$tmp/negative.json" --lh-raw "$tmp/stub"
rc=$?
set -e
case "$rc" in 0|1) ;; *) fail "(3) negative.py run exited $rc" ;; esac
python3 -I - "$tmp/negative.json" "$tmp/trace-C11.json" <<'PY' || fail "(3) no case neg-lh-C11-s1"
import json, sys
cases = [c for c in json.load(open(sys.argv[1], encoding="utf-8"))["cases"] if c["id"] == "neg-lh-C11-s1"]
if not cases:
    sys.exit(1)
with open(sys.argv[2], "w", encoding="utf-8") as f:
    json.dump(cases[0]["observed"]["trace"], f, ensure_ascii=False, indent=1)
print(f"test-real-llm-entry: (3) {len(cases)} case(s) neg-lh-C11-s1")
PY

echo "test-real-llm-entry: (4) patterns.py judge --trace <C11>" >&2
set +e
python3 -I "$root/scripts/dev/goal-loop-eval/patterns.py" judge --trace "$tmp/trace-C11.json" >"$tmp/patterns.json"
rc=$?
set -e
case "$rc" in 0|1) ;; *) cat "$tmp/patterns.json" >&2; fail "(4) patterns.py judge exited $rc" ;; esac
echo "test-real-llm-entry: OK"
