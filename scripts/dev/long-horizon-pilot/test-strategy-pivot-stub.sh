#!/usr/bin/env bash
# 人の代役（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））を規則 9b の経路に LLM 0 で通す（unit standin-e2e）。
# 使い方: bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out-dir>
#
# stub の C11 new（`long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1 --out <out-dir>`）を試験用の knob
# LONG_HORIZON_PILOT_STUB_PIVOT=1（driver の --stub-pivot、stub_harness の --pivot）で 1 試行流す:
#   (a) 試行 1 の Outcome の root（承認済みの戦略 v1 を参照する root）の stub は oracle の手を写さず、計測が落ちて review 不合格になる。
#   (b) 台本の CoS（driver の stub_cos_next_version。LLM 0）が規則 9b の CoS 入力（pc/review-failed/strategy-replan）の後に、CoS の
#       手順 strategy-review と同じ形の次の版の文書 task（parent = 不成功の root）を一時 daemon の API で起票し、その run（stub_harness の
#       write_strategy_next）が public の initial_strategy から strategy/<id>/v2.json（v1 の selected の候補に rejected_by・refute、
#       selected は別の候補）を書いて決定 strategy-approve-v2 を出す。人の代役（driver の serve_strategy_v2）が承認する。
#   試行 2 の root（v2 を参照する）の stub は今までどおり手を写して到達する。候補の名は stub_harness.py・driver.py に無い。
# raw の ops/<trial>.json で次を assert する: rules に pc/review-failed/strategy-replan と pc/review-failed/strategy-next があり
# pc/review-failed/retry が無い。試行 1 の root が failed で review の不合格の判定を持つ。ops に step strategy_v2（option approve）が
# 1 件あり、その直前の state の root が 1 本で、試行 2 の root（2 本目）が現れたのはその後。rules に pc/no-progress がある
# （no_progress: が出た）なら step no_progress_answer がある。end=achieved で goal_grader の o1 が reached。
# controller の規則・control-ts・crates・C11 の fixtures・評価器の prompt は変えない。実 LLM（--harness config）は流さない。
#
# 出力: <out-dir>/strategy-pivot-stub/launcher.log（launcher の stdout・stderr）と summary.json（assert に使った raw の要点）。
# exit: 0 = 合格、1 = 失敗（launcher の exit が 0 でない、または assert の失敗）、2 = 使い方の誤り。
set -euo pipefail

[ $# -eq 1 ] || { sed -n '3p' "$0" >&2; exit 2; }
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
mkdir -p "$1"
out="$(cd "$1" && pwd)"
rec="$out/strategy-pivot-stub"
rm -rf "${rec:?}"
mkdir -p "$rec"

started=$(date +%s)
set +e
LONG_HORIZON_PILOT_STUB_PIVOT=1 bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness stub --cases C11 --arms new \
    --seeds 1 --out "$out" >"$rec/launcher.log" 2>&1
rc=$?
set -e
wall=$(( $(date +%s) - started ))
echo "test-strategy-pivot-stub: launcher exit=$rc wall=${wall}s log=$rec/launcher.log"
sed -n 's/^long-horizon-pilot-llm: \(trial .*\)$/test-strategy-pivot-stub: \1/p' "$rec/launcher.log"
if [ "$rc" -ne 0 ]; then
    tail -40 "$rec/launcher.log" >&2
    echo "test-strategy-pivot-stub: FAIL: long-horizon-pilot-llm.sh exited $rc" >&2
    exit 1
fi

python3 -I - "$out" "$rec/summary.json" <<'PY'
import json, pathlib, sys
out, summary_file = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
recs = [json.loads(p.read_text()) for p in sorted((out / "ops").glob("*.json"))]
recs = [r for r in recs if (r.get("case"), r.get("arm"), r.get("seed")) == ("C11", "new", 1)]
if len(recs) != 1:
    sys.exit(f"test-strategy-pivot-stub: FAIL: expected 1 raw trial record for C11 new s1 in {out}/ops, got {len(recs)}")
trial = recs[0]
rules, ops = trial.get("rules") or [], trial.get("ops") or []
print(f"raw: trial={trial['trial']} end={trial['end']} phase={trial['phase']} root_statuses={trial['root_statuses']} "
      f"wall={trial.get('wall_secs')}")
print(f"raw: rules={rules}")
need("pc/review-failed/strategy-replan" in rules, "rules lack pc/review-failed/strategy-replan (rule 9b's CoS input)")
need("pc/review-failed/strategy-next" in rules, "rules lack pc/review-failed/strategy-next (the attempt 2 root from v2)")
need("pc/review-failed/retry" not in rules, "rules have pc/review-failed/retry (a same-version retry)")
# 試行 1 の root: failed で、review の不合格の判定を持つ（stub は手を写さず計測が落ちる）。試行 2 の root: done。
reviews = trial.get("reviews") or []
need(len(reviews) == 2, f"raw has {len(reviews)} roots (want 2: attempt 1 and attempt 2)")
need(trial["root_statuses"] == ["failed", "done"], f"root_statuses {trial['root_statuses']} (want ['failed', 'done'])")
if reviews:
    failed_verdicts = [v for v in reviews[0].get("verdicts") or [] if not v.get("pass")]
    need(len(failed_verdicts) >= 1, f"attempt 1 root {reviews[0]['root']} has no failing review verdict")
    for v in failed_verdicts[:2]:
        print(f"attempt 1 root {reviews[0]['root']} verdict: criterion={v.get('criterion')} pass=false reason={str(v.get('reason'))[:160]}")
# 代役の op（付記 2026-12-09（unit standin））と台本の CoS の op。
pick = lambda *steps: [o for o in ops if o.get("step") in steps]
for o in pick("stub_cos_v2", "strategy_v2", "strategy_v2_unanswered", "no_progress_answer", "no_progress_unanswered"):
    print(f"op: {json.dumps(o, ensure_ascii=False)}")
cos = pick("stub_cos_v2")
need(len(cos) == 1, f"raw has {len(cos)} stub_cos_v2 ops (want 1: the scripted CoS files one v2 task)")
v2 = pick("strategy_v2")
need(len(v2) == 1 and v2[0].get("option") == "approve", f"raw strategy_v2 ops {v2} (want 1 with option approve)")
need(not pick("strategy_v2_unanswered"), f"raw has strategy_v2_unanswered ops {pick('strategy_v2_unanswered')}")
if v2:
    moved = (v2[0].get("selected_from"), v2[0].get("selected_to"))
    need(moved[0] and moved[1] and moved[0] != moved[1], f"strategy_v2 selected_from/to {moved} must name two candidates")
    v1 = pick("strategy_v1")
    need(len(v1) == 1 and v1[0].get("selected") == [moved[0]],
         f"strategy_v2 selected_from {moved[0]} is not the v1 selected {v1[0].get('selected') if v1 else None}")
    # 試行 2 の root の起票より前: v2 の答えの直前の state の root は 1 本で、2 本目の root が現れた state はその後。
    states = [o for o in ops if o.get("step") == "state"]
    before = [o for o in states if o["at"] <= v2[0]["at"]]
    two = [o for o in states if len(o.get("roots") or []) >= 2]
    need(bool(before) and len(before[-1]["roots"]) == 1,
         f"the state before strategy_v2 (at {v2[0]['at']}) has roots {before[-1]['roots'] if before else None} (want 1)")
    need(bool(two) and two[0]["at"] > v2[0]["at"],
         f"the attempt 2 root appeared at {two[0]['at'] if two else None}, not after strategy_v2 at {v2[0]['at']}")
    if two:
        print(f"order: strategy_v2 at {v2[0]['at']}s < attempt 2 root seen at {two[0]['at']}s")
if "pc/no-progress" in rules:
    need(len(pick("no_progress_answer")) >= 1, "rules have pc/no-progress but raw has no no_progress_answer op")
need(trial["end"] == "achieved" and trial["phase"] == "achieved",
     f"the trial ended end={trial['end']} phase={trial['phase']} (want achieved)")
grader = ((trial.get("goal_grader") or {}).get("o1") or {})
need(grader.get("result") == "reached", f"the goal-grader result for o1 is {trial.get('goal_grader')} (want reached)")
print(f"raw: standin={json.dumps(trial.get('standin'), ensure_ascii=False)} goal_grader.o1.result={grader.get('result')}")
summary_file.write_text(json.dumps({
    "trial": trial["trial"], "end": trial["end"], "phase": trial["phase"], "wall_secs": trial.get("wall_secs"),
    "rules": rules, "root_statuses": trial["root_statuses"], "standin": trial.get("standin"),
    "ops": pick("strategy_v1", "stub_cos_v2", "strategy_v2", "strategy_v2_unanswered", "no_progress_answer",
                "no_progress_unanswered", "end"),
    "goal_grader_o1": grader.get("result"), "errors": errors}, ensure_ascii=False, indent=1) + "\n")
if errors:
    for e in errors:
        print(f"test-strategy-pivot-stub: FAIL: {e}", file=sys.stderr)
    sys.exit(1)
print("test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS v2 → strategy_v2 approve → strategy-next root 2; "
      "end=achieved, o1 reached)")
PY
