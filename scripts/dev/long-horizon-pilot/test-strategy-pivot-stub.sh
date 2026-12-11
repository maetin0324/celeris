#!/usr/bin/env bash
# 人の代役（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））と台本の CoS（付記 2026-12-10（pivot-fix3）D4）を規則 9b の経路に LLM 0 で通す。
# 使い方: bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out-dir>
#
# stub の C11 new（`long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1 --out <out-dir>`）を試験用の knob
# LONG_HORIZON_PILOT_STUB_PIVOT=1（driver の --stub-pivot、stub_harness の --pivot）で 1 試行流す（付記 2026-12-10（pivot-fix3）D4）:
#   (a) 試行 1 の Outcome の root（承認済みの戦略 v1 を参照する root）の stub は oracle の手を写さず、計測が落ちて review 不合格になる。
#   (b) 台本の CoS（stub_harness の --pivot の CoS の chat run。LLM 0）は、規則 9b の controller の依頼（pc/review-failed/strategy-replan）
#       を受けると、受信箱の root の失敗の件に答えずに、run credential の環境変数で /cos/operations に task.create を送る: 実 LLM の
#       試行 2 と同じ欠けた形（parent・project_id・repos なし、genre doc）→ 422 project_cos_task_needs_project、parent（不成功の root）と
#       project_id を足し genre doc のまま → 422 project_cos_task_unroutable、genre を外した正しい形 → 作成。driver はその記録を ops の
#       stub_cos_v2_rejected・stub_cos_v2 に写し、stub_cos_v2 には写す時点の root の失敗の件の状態（一時 DB を読み取り専用で読む
#       root_failed_item。表と列は driver.py の docstring）を、試行の終わり（drain の後）には作られた task の形・run・unroutable の
#       blocked・決定を op stub_cos_v2_task に書く（一時 DB は試行の後に消える）。
#   (c) 作られた文書 task の run（stub_harness の write_strategy_next）が public の initial_strategy から strategy/<id>/v2.json（v1 の
#       selected の候補に rejected_by・refute、selected は別の候補）を書いて決定 strategy-approve-v2 を出す。人の代役（driver の
#       serve_strategy_v2）が承認する。試行 2 の root（v2 を参照する）の stub は今までどおり手を写して到達する。
#   候補の名は stub_harness.py・driver.py に無い。
# raw の ops/<trial>.json で次を assert する: rules に pc/review-failed/strategy-replan と pc/review-failed/strategy-next があり
# pc/review-failed/retry が無い。試行 1 の root が failed で review の不合格の判定を持つ。
# (i) ops に stub_cos_v2_rejected が code project_cos_task_needs_project・project_cos_task_unroutable の順で 2 行（status 422、欠けた形と
# genre doc の形）あり、その後に stub_cos_v2 が 1 行ある。(ii) stub_cos_v2 の root_item で、試行 1 の root の失敗の件が未回答
# （tasks.status が failed、reopen・諦める・retry・CoS の答えが無い）。(iii) stub_cos_v2_task で、作られた task が parent = 試行 1 の
# root・案件の project_id・genre なしで、unroutable の blocked が 0 回、終わった run が 1 本以上あり、決定 strategy-approve-v2 を持つ。
# その決定に答えた step strategy_v2（option approve）が stub_cos_v2 の後に 1 件あり、その直前の state の root が 1 本で、試行 2 の
# root（2 本目）が現れたのはその後。rules に pc/no-progress がある（no_progress: が出た）なら step no_progress_answer がある。
# end=achieved で goal_grader の o1 が reached。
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
# 代役の op（付記 2026-12-09（unit standin））と台本の CoS の op（付記 2026-12-10（pivot-fix3）D4）。
pick = lambda *steps: [o for o in ops if o.get("step") in steps]
index = lambda o: next(i for i, x in enumerate(ops) if x is o)
for o in pick("stub_cos_v2_rejected", "stub_cos_v2", "stub_cos_v2_task", "strategy_v2", "strategy_v2_unanswered",
              "no_progress_answer", "no_progress_unanswered"):
    print(f"op: {json.dumps(o, ensure_ascii=False)}")
root1 = reviews[0]["root"] if reviews else None
# (i) 2 つの 422 の順と形、その後の作成。
rejected, cos = pick("stub_cos_v2_rejected"), pick("stub_cos_v2")
codes = [o.get("code") for o in rejected]
need(codes == ["project_cos_task_needs_project", "project_cos_task_unroutable"],
     f"raw stub_cos_v2_rejected codes {codes} (want project_cos_task_needs_project then project_cos_task_unroutable)")
need(all(o.get("status") == 422 and o.get("root") == root1 for o in rejected),
     f"raw stub_cos_v2_rejected {[(o.get('status'), o.get('root')) for o in rejected]} (want 422 for the attempt 1 root {root1})")
shapes = [o.get("shape") for o in rejected]
need(shapes == [{"parent": False, "project_id": False, "genre": "doc"}, {"parent": True, "project_id": True, "genre": "doc"}],
     f"raw stub_cos_v2_rejected shapes {shapes} (want the attempt 2 shape, then parent and project_id with genre doc)")
need(len(cos) == 1, f"raw has {len(cos)} stub_cos_v2 ops (want 1: the scripted CoS files one v2 task)")
if cos and rejected:
    need(index(cos[0]) > index(rejected[-1]) and cos[0]["at"] >= rejected[-1]["at"],
         f"stub_cos_v2 (at {cos[0]['at']}) is not after the last stub_cos_v2_rejected (at {rejected[-1]['at']})")
    keys = [o.get("key") for o in rejected + cos]
    need(len(set(keys)) == len(keys), f"the scripted CoS reused an idempotency_key: {keys}")
# (ii) v2 の文書 task を作った時点で、受信箱の root の失敗の件は未回答（一時 DB を読み取り専用で読んだ driver の記録）。
item = (cos[0].get("root_item") or {}) if cos else {}
need(bool(cos) and cos[0].get("root") == root1, f"stub_cos_v2 root {cos[0].get('root') if cos else None} is not the attempt 1 root {root1}")
need(item.get("unanswered") is True and item.get("task_status") == "failed",
     f"at stub_cos_v2 the failure item of root {root1} is {item} (want unanswered, task_status failed)")
# (iii) 作られた task は振り分けられて run され、unroutable の blocked にならず、その決定 strategy-approve-v2 に代役が答えた。
made = pick("stub_cos_v2_task")
facts = made[0] if made else {}
need(len(made) == 1 and bool(cos) and facts.get("task") == cos[0].get("task"),
     f"raw stub_cos_v2_task ops {made} (want 1 for the task {cos[0].get('task') if cos else None})")
need((facts.get("parent"), facts.get("project_id"), facts.get("genre")) == (root1, trial.get("project"), None),
     f"the v2 task has parent={facts.get('parent')} project_id={facts.get('project_id')} genre={facts.get('genre')} "
     f"(want parent {root1}, project_id {trial.get('project')}, no genre)")
need(facts.get("unroutable_blocks") == 0, f"the v2 task was blocked as unroutable {facts.get('unroutable_blocks')} times")
need(any(r.get("finished") for r in facts.get("runs") or []), f"the v2 task has no finished run: runs={facts.get('runs')}")
v2 = pick("strategy_v2")
need(len(v2) == 1 and v2[0].get("option") == "approve", f"raw strategy_v2 ops {v2} (want 1 with option approve)")
need(not pick("strategy_v2_unanswered"), f"raw has strategy_v2_unanswered ops {pick('strategy_v2_unanswered')}")
if v2:
    asks = [(d.get("id"), d.get("key")) for d in facts.get("decisions") or []]
    need((v2[0].get("decision_id"), "strategy-approve-v2") in asks,
         f"strategy_v2 answered {v2[0].get('decision_id')}, not a strategy-approve-v2 of the v2 task (decisions {asks})")
    need(bool(cos) and index(v2[0]) > index(cos[0]), "strategy_v2 is not after stub_cos_v2 in the ops")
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
    "rules": rules, "roots": len(reviews), "root_statuses": trial["root_statuses"], "standin": trial.get("standin"),
    "steps": [[o.get("step"), o.get("at")] for o in ops],
    "ops": pick("strategy_v1", "stub_cos_v2_rejected", "stub_cos_v2", "strategy_v2", "strategy_v2_unanswered",
                "no_progress_answer", "no_progress_unanswered", "end", "stub_cos_v2_task"),
    "goal_grader_o1": grader.get("result"), "errors": errors}, ensure_ascii=False, indent=1) + "\n")
if errors:
    for e in errors:
        print(f"test-strategy-pivot-stub: FAIL: {e}", file=sys.stderr)
    sys.exit(1)
print("test-strategy-pivot-stub: OK (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task "
      "(root failure item unanswered) → v2 run → strategy_v2 approve → strategy-next root 2; end=achieved, o1 reached)")
PY
