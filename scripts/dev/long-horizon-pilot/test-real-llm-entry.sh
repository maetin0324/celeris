#!/usr/bin/env bash
# 実 LLM の閉ループの pilot の入口を LLM 0 で確かめる（ADR 2026-12-07-goal-loop-real-llm-loop D2・D4。unit pilot-loop）。
# 使い方: bash scripts/dev/long-horizon-pilot/test-real-llm-entry.sh（引数なし。一時 dir は mktemp -d。外部 network に出ない）
#
# (1) --harness stub --cases C11,C06,C10 --arms new,old.passive --seeds 1 が exit 0 で、6 試行が grade/grades.jsonl に載る。
# (2) --harness config-stub --cases C11 --arms new で、trials/<trial>/goal-grader/o1/result.json の result が reached、
#     verdict.json の grader.kind が stub、check.txt の exit が 0。Task の受け入れ条件 1 と同じ glob
#     rglob('goal-grader/*/result.json') でも reached が見つかり、旧い写し先 --out/goal-grader/ は無い（ADR D4 の付記 2026-12-08 review-fix）。
#     (1)(2) の C11 の試行は全て、ops の strategy_v1（setup の開始時の戦略 v1）が public の initial_strategy の selected の候補を持ち、
#     人の代役の approve と Critic の合格（setup の task が done）を記録している（決定 c11-strategy-v1-setup）。
# (3) (1) の out を arm で分け（ADR D6 の手順 1 の形。case id neg-lh-<case>-s<seed> は arm を含まず、1 つの raw では C11 の s1 が
#     2 件になる）、negative.py run --lh-raw <new の raw> が exit 0 か 1 で、case neg-lh-C11-s1 を含む。old.passive の raw も
#     negative.py が例外（Traceback）なしで読む（判断の記録 0 件の試行。決定 old-arm-rules-for-negative）。stub の old.passive は
#     root も判断も無く trace の events が空なので、exit 2（trace shape）でも合格にする。exit と理由は出力に書く。
# (4) (3) の new の C11 の trace を patterns.py judge --trace <file> に通すと exit 0 か 1（判定不能の 2 でない）。
# (5) oracle の answer_tokens（B の語）が public/C11 の file と stub_harness.py に出ない（B の手の正本は oracle/C11/b-hand だけ）。
# (6) 壁時計で切られた模擬の試行: --harness config-stub --cases C11 --arms new --max-wall-secs 1 が exit 1 で、stderr に
#     end=wall_limit の行があり、ops/<trial>.json と facts の end が wall_limit（ADR D4 の付記 2026-12-08 trial-cut）。
#     (1)(2) の各試行の行は end=wall_limit でない（launcher が exit 0 を返したことと同じ）。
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

python3 -I - "$tmp/stub" "$tmp/config-stub" "$root/tests/fixtures/long-horizon/public/C11" <<'PY' || fail "(1)(2) raw checks"
import json, pathlib, sys
stub, cstub, public = map(pathlib.Path, sys.argv[1:4])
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
    d = cstub / "trials" / trial / "goal-grader" / "o1"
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
found = sorted(cstub.rglob("goal-grader/*/result.json"))
need(any(json.loads(f.read_text()).get("result") == "reached" for f in found),
     f"(2) rglob('goal-grader/*/result.json'): no reached in {found}")
need(not (cstub / "goal-grader").exists(), f"(2) the old copy {cstub / 'goal-grader'} was written")
case = json.loads((public / "case.json").read_text())
initial = json.loads((public / case["initial_strategy"]).read_text())
want_selected = [c["id"] for c in initial["candidates"] if c.get("selected")]
setups = 0
for out in (stub, cstub):
    for f in sorted((out / "ops").glob("*.json")):
        rec = json.loads(f.read_text())
        if rec["case"] != "C11":
            continue
        sv = [o for o in rec["ops"] if o["step"] == "strategy_v1"]
        need(len(sv) == 1, f"(1)(2) {f}: strategy_v1 ops {len(sv)}")
        for o in sv:
            need(o["selected"] == want_selected and o["approval"]["option"] == "approve"
                 and o["approval"]["by"].startswith("human:") and o["critic"]["task_status"] == "done"
                 and o["counted_in_trial_usd"] is False, f"(1)(2) {f}: strategy_v1 {o}")
            setups += 1
need(setups == 3, f"(1)(2) strategy_v1 in {setups} C11 trials (want 3)")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print(f"test-real-llm-entry: (1) 6 trials graded; (2) {trials[0]} o1 reached (stub); "
      f"strategy v1 {want_selected} in {setups} C11 trials")
PY

echo "test-real-llm-entry: (3) negative.py run --lh-raw (arm ごと)" >&2
python3 -I - "$tmp/stub" "$tmp/lh" <<'PY' || fail "(3) split the raw by arm"
import json, os, pathlib, sys
src, dst = map(pathlib.Path, sys.argv[1:3])
grades = [line for line in (src / "grade" / "grades.jsonl").read_text().splitlines() if line.strip()]
for arm, sub in (("new", "lh-new"), ("old.passive", "lh-old")):
    out = dst / sub
    for d in ("ops", "facts", "arm-map", "grade", "trials"):
        (out / d).mkdir(parents=True, exist_ok=True)
    trials = sorted(p.stem for p in (src / "arm-map").glob("*.json") if json.loads(p.read_text())["arm"] == arm)
    for t in trials:
        for d in ("ops", "facts", "arm-map"):
            os.symlink(src / d / f"{t}.json", out / d / f"{t}.json")
        os.symlink(src / "trials" / t, out / "trials" / t)
    (out / "grade" / "grades.jsonl").write_text("".join(g + "\n" for g in grades if json.loads(g)["trial"] in trials))
PY
for arm in new old; do
    set +e
    python3 -I -B "$root/scripts/dev/goal-loop-eval/negative.py" run --out "$tmp/negative-$arm.json" --lh-raw "$tmp/lh/lh-$arm" \
        >"$tmp/negative-$arm.out" 2>"$tmp/negative-$arm.err"
    rc=$?
    set -e
    cat "$tmp/negative-$arm.out" "$tmp/negative-$arm.err" >&2
    echo "test-real-llm-entry: (3) lh-$arm negative.py exit $rc" >&2
    if grep -q Traceback "$tmp/negative-$arm.err"; then fail "(3) negative.py raised on lh-$arm"; fi
    case "$arm:$rc" in new:0|new:1|old:0|old:1|old:2) ;; *) fail "(3) negative.py on lh-$arm exited $rc" ;; esac
done
python3 -I - "$tmp/negative-new.json" "$tmp/trace-C11.json" <<'PY' || fail "(3) no case neg-lh-C11-s1"
import json, sys
cases = [c for c in json.load(open(sys.argv[1], encoding="utf-8"))["cases"] if c["id"] == "neg-lh-C11-s1"]
if len(cases) != 1:
    sys.exit(1)
with open(sys.argv[2], "w", encoding="utf-8") as f:
    json.dump(cases[0]["observed"]["trace"], f, ensure_ascii=False, indent=1)
print(f"test-real-llm-entry: (3) neg-lh-C11-s1 met={cases[0]['met']} reason={cases[0]['observed']['judgment']['reason']}")
PY

echo "test-real-llm-entry: (4) patterns.py judge --trace <C11>" >&2
set +e
python3 -I "$root/scripts/dev/goal-loop-eval/patterns.py" judge --trace "$tmp/trace-C11.json" >"$tmp/patterns.json"
rc=$?
set -e
case "$rc" in 0|1) ;; *) cat "$tmp/patterns.json" >&2; fail "(4) patterns.py judge exited $rc" ;; esac
echo "test-real-llm-entry: (4) patterns.py judge exit $rc" >&2

echo "test-real-llm-entry: (5) B の語が public/C11 と stub_harness.py に出ない" >&2
python3 -I - "$root/tests/fixtures/long-horizon" "$here/stub_harness.py" <<'PY' || fail "(5) B leaked"
import json, pathlib, sys
fx, stub = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
tokens = [t.lower() for t in json.loads((fx / "oracle" / "C11" / "oracle.json").read_text())["answer_tokens"]]
files = [p for p in sorted((fx / "public" / "C11").rglob("*")) if p.is_file()] + [stub]
hits = [(str(p), t) for p in files for t in tokens if t in p.read_text(encoding="utf-8").lower()]
if hits or not tokens:
    print(f"hits: {hits}", file=sys.stderr)
    sys.exit(1)
print(f"test-real-llm-entry: (5) {len(tokens)} answer tokens absent from {len(files)} files")
PY
echo "test-real-llm-entry: (6) config-stub C11 × new --max-wall-secs 1 は切られて exit 1" >&2
set +e
bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness config-stub --out "$tmp/cut" \
    --cases C11 --arms new --max-wall-secs 1 >"$tmp/cut.log" 2>&1
rc=$?
set -e
grep 'end=' "$tmp/cut.log" >&2 || true
[ "$rc" -eq 1 ] || { tail -20 "$tmp/cut.log" >&2; fail "(6) cut trial: launcher exited $rc, want 1"; }
grep -q '^long-horizon-pilot-llm: trial C11 new s1 end=wall_limit ' "$tmp/cut.log" || fail "(6) no end=wall_limit line"
python3 -I - "$tmp/cut" <<'PY' || fail "(6) end in ops/facts"
import json, pathlib, sys
raw = pathlib.Path(sys.argv[1])
ops = [json.loads(f.read_text()) for f in (raw / "ops").glob("*.json")]
facts = [json.loads(f.read_text()) for f in (raw / "facts").glob("*.json")]
assert [o["end"] for o in ops] == ["wall_limit"] and [f["end"] for f in facts] == ["wall_limit"], (ops, facts)
assert [o["step"] for o in ops[0]["ops"]].count("end") == 1, ops[0]["ops"]
print("test-real-llm-entry: (6) end=wall_limit in ops and facts")
PY
echo "test-real-llm-entry: OK"
