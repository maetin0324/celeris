#!/usr/bin/env bash
# 人の代役（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））・台本の CoS（付記 2026-12-10（pivot-fix3）D4）・型に合わない v2 を書き直す書き手（付記 2026-12-11（pivot-fix4）D1〜D5）を規則 9b の経路に LLM 0 で通す。
# 使い方: [LONG_HORIZON_PILOT_STUB_PIVOT=1|free-question|returned-reasons] bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh <out-dir>
#
# stub の C11 new（`long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1 --out <out-dir>`）を試験用の knob
# LONG_HORIZON_PILOT_STUB_PIVOT=1（既定。driver の --stub-pivot、stub_harness の --pivot）で 1 試行流す。knob の値 free-question
# （driver の --stub-pivot=free-question、stub_harness の --free-question。付記 2026-12-15（pivot-fix7））では、(c) の書き手が
# strategy-approve-v2 の問いを実 LLM の 7 回目の試行 1 と同じ形の自由文（name の後が `、sha256:<hex>`）で出す。knob の値 returned-reasons
# （driver の --stub-pivot=returned-reasons、stub_harness の --returned-reasons。付記 2026-12-16（pivot-fix8）D1〜D3）では、(c) の書き手が
# 型としては読めるが 3 つの欄が欠けた v2 を出し、次の run が返された理由を読んで直す（下の (c')）。他は同じ:
#   (a) 試行 1 の Outcome の root（承認済みの戦略 v1 を参照する root）の stub は oracle の手を写さず、計測が落ちて review 不合格になる。
#   (b) 台本の CoS（stub_harness の --pivot の CoS の chat run。LLM 0）は、規則 9b の controller の依頼（pc/review-failed/strategy-replan）
#       を受けると、受信箱の root の失敗の件に答えずに、run credential の環境変数で /cos/operations に task.create を送る: 実 LLM の
#       試行 2 と同じ欠けた形（parent・project_id・repos なし、genre doc）→ 422 project_cos_task_needs_project、parent（不成功の root）と
#       project_id を足し genre doc のまま → 422 project_cos_task_unroutable、genre を外した正しい形 → 作成。driver はその記録を ops の
#       stub_cos_v2_rejected・stub_cos_v2 に写す（付記 2026-12-10（pivot-fix3）D4）。
#   (c) 作られた文書 task の最初の run（stub_harness の write_strategy_next）は、v1 の selected の候補の rejected_by を文字列にした型に
#       合わない strategy/<id>/v2.json を書いて決定 strategy-approve-v2 を出す。daemon はそれを決定にせず（rejected の決定も作らず）、
#       拒否の理由（欄の path・期待する型・正しい例）を書き手の次の run に返す（付記 pivot-fix4 D2・D4）。次の run は run の PATH で解決した
#       `celerisctl strategy check`（daemon の隣の同じ build。付記 pivot-fix8 D1）を流して exit 1 を見て、同じ版・同じ idempotency_key の正しい v2 に書き直し、exit 0 を確かめてから
#       strategy-approve-v2 を出す（D1）。driver はその記録を ops の stub_v2_type_rejected・stub_v2_check に写す。型に合わない版は key を
#       占めず（D3）、人の代役（driver の serve_strategy_v2）は正しい v2 を承認する。代役は rejected の決定に答えない（答える範囲は同じ）。
#       試行 2 の root（v2 を参照する）の stub は今までどおり手を写して到達する。
#   (c') returned-reasons: 1 回目の v2 は change_reason・source・反証の証拠の references が欠ける。検査に落ちて返されるが、型としては
#       読めて v1 に無い refute の証拠を持つので、返されている間に失敗した root（旧 root）の途中評価の trigger が立つ（8 回目の seed 2 の
#       止まりの形）。driver はその間に controller を 1 回起こし（stage_old_root_checkpoint）、その判断を op stub_old_root_checkpoint に写す。
#       書き手の次の run は、run の request の返した理由（prompt の節「前回の run が返された理由」の材料 context.previous_run.returned）を
#       読み（無い・3 欄のどれかが無ければ run を失敗にする）、その判断を待ってから、理由が名指した欄だけを埋めて (c) と同じ検査で直す。
#       途中評価が起きれば stub の reviewer は ask_human を書き、案件は blocked になって試行は end=blocked で終わる。
#   (d) end の直後に driver は案件を pause し、drain は end の時点で走る run を待つ（D5）。driver は daemon の停止の後に一時 DB を
#       読み取り専用で読み、end より後に始まった run を op runs_after_end に、作られた文書 task の形・run・決定・final review の判定・
#       idempotency の衝突の言及を op stub_cos_v2_task に書く（一時 DB は試行の後に消える。表と列は driver.py の runs_started_after・
#       created_task_facts・task_review_facts の docstring）。
#   候補の名は stub_harness.py・driver.py に無い。
# raw の ops/<trial>.json・facts/<trial>.json と grade/pilot-gate.json で次を assert する: rules に pc/review-failed/strategy-replan と
# pc/review-failed/strategy-next があり pc/review-failed/retry が無い。試行 1 の root が failed で review の不合格の判定を持つ。
# 台本の CoS: ops に stub_cos_v2_rejected が code project_cos_task_needs_project・project_cos_task_unroutable の順で 2 行（status 422、
# 欠けた形と genre doc の形）あり、その後に stub_cos_v2 が 1 行ある。stub_cos_v2 の root_item で、試行 1 の root の失敗の件が未回答
# （tasks.status が failed、reopen・諦める・retry・CoS の答えが無い）。stub_cos_v2_task で、作られた task が parent = 試行 1 の root・
# 案件の project_id・genre なしで、unroutable の blocked が 0 回、終わった run が 1 本以上あり、決定 strategy-approve-v2 を持つ。
# その決定に答えた step strategy_v2（option approve）が stub_cos_v2 の後に 1 件あり、その直前の state の root が 1 本で、試行 2 の
# root（2 本目）が現れたのはその後。rules に pc/no-progress がある（no_progress: が出た）なら step no_progress_answer がある。
# (i) v2 の 1 回目: stub_v2_type_rejected が 1 行（shape rejected_by_string、v2 の文書 task、返しの 1 行が 1 つで path
#     candidates[<i>].rejected_by・「期待」・「例」を含む、rejected の決定 0、後の run 1 本以上。returned-reasons では shape missing_fields で、
#     1 つの返しの違反が欠けた 3 欄の 3 件ちょうど）。stub_v2_check が 1 行（同じ task・版 2・同じ idempotency_key、rewrote = 返された版の
#     sha256、検査が before exit 1（path candidates[<i>].rejected_by。returned-reasons では欠けた 3 欄の全部）→ after exit 0（違反なし）、
#     2 回とも celerisctl が $CARGO_TARGET_DIR/debug/celerisctl と同じ file（PATH で解決した daemon と同じ build）、error なし）で、stub_v2_type_rejected の後・strategy_v2 の前。op rejected_unanswered が無い（代役は rejected に答えない）。
# (ii) strategy_v2 の sha256 が書き直した v2 の sha256 と同じで、文書 task の決定 strategy-approve-v2 が answered。strategy_idempotency_conflict
#     が文書 task の events・decisions（conflict_mentions）にも raw・facts の文にも無い。
# (iii) 文書 task（stub_cos_v2_task）の status が done で、final review の判定に strategy_critic の合格があり、『has two sha256』を含む判定が無い。
# (iv) root が 2 本（failed, done）で end=achieved、goal_grader の o1 が reached。
# (v) op runs_after_end が drain の後に 1 行あり、end より後に始まった案件の task の run（runs）と CoS の chat run（chat_runs）が 0、
#     started_at の読めない行も 0。op pause_after_end の status が 200。
# (vi) grade/pilot-gate.json の totals.gaps の usd_missing と run_usage_null が 0、facts の drain.timed_out が 0。raw に op usage_null_runs
#     （usage の無い終わった案件の run の行。付記 2026-12-12（pivot-fix5）D3）が無い。
# (vii) op open_decisions_at_end（付記 2026-12-15（pivot-fix7）D2。driver の finish が op end の直前に書く）が 1 行あり、op end より前で、
#     end が試行の end と同じ、decisions が配列（一時 DB が読めた。error なし）。中身は出力と summary.json に残す。
# (viii) 承認の要求の問いの形: 書き手の問い（stub_v2_type_rejected・stub_v2_check の question）は、既定では driver の APPROVAL_SUBJECT
#     （approval_question の形）に当たり、free-question では当たらず `<artifact>、sha256:<hex>` を含む。どちらでも、代役が答えた
#     strategy-approve-v2 の決定の問い（stub_cos_v2_task の decisions の question。一時 DB の決定の行）は APPROVAL_SUBJECT に当たり、
#     name・版 2・sha256 が書き直した v2 と同じ。returned-reasons の書き手の問いは既定と同じ形。free-question ではその問いは書き手の問いと違う（daemon が組み立てた。付記 pivot-fix7 D1）。
# (ix) op open_waits_at_end（付記 2026-12-16（pivot-fix8）D5）が 1 行あり、op end の直前で、end が試行の end と同じ、tasks と inbox が配列
#     （daemon の API が読めた。error なし）。
# (x) returned-reasons: 2 回目の run が読んだ返した理由（stub_v2_check の returned_reason）が op stub_v2_type_rejected の返しの 1 行の理由と
#     同じ文で、named が欠けた 3 欄を含む。op stub_old_root_checkpoint が 1 行で、stub_cos_v2 の後・stub_v2_check の前、root = 試行 1 の
#     root、sha256 = 返された版、refutes が 1 件以上、判断（scene_decision と同じ id）の規則が pc/review-failed/strategy-replan/waiting
#     （途中評価 pc/checkpoint/evaluate でない）、phase が blocked でない。既定・free-question ではこの op が無い。
# (xi) どの knob でも、rules に pc/checkpoint/ で始まる規則が無く、stub_cos_v2 から試行 2 の root が現れるまでの state の phase に blocked が
#     無い（その後の blocked は到達の記録の要求 pc/reach-record の正常な待ち）。
# 停止中の案件の CoS thread で人の発言以外の入力が保留されること（付記 pivot-fix5 D2）はこの流れでは確かめない: root の完了のまとめは
# end の前に積まれて claim され、end を跨いで生きる CoS の run が無いので、end の後に積まれる入力が無い（理由は記録
# agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix5/stub-e2e.md）。再現は Rust の after_end_chat_ の試験。
# controller の規則・control-ts・crates・C11 の fixtures・評価器の prompt は変えない。実 LLM（--harness config）は流さない。
#
# 試行の壁時計は --max-wall-secs 600（launcher の stub の既定は 300）。controller の判断の間隔（30 秒）と retry の backoff が重なり、
# host が混むと returned-reasons の試行は 270 秒ほどかかる。実 LLM の上限（case.json・承認の記録）には触れない。
#
# 出力: <out-dir>/strategy-pivot-stub/launcher.log（launcher の stdout・stderr）と summary.json（assert に使った raw の要点）。
# exit: 0 = 合格、1 = 失敗（launcher の exit が 0 でない、または assert の失敗）、2 = 使い方の誤り。
set -euo pipefail

[ $# -eq 1 ] || { sed -n '3p' "$0" >&2; exit 2; }
mode="${LONG_HORIZON_PILOT_STUB_PIVOT:-1}"
case "$mode" in
    1 | free-question | returned-reasons) ;;
    *) echo "test-strategy-pivot-stub: LONG_HORIZON_PILOT_STUB_PIVOT must be 1, free-question or returned-reasons" >&2; exit 2 ;;
esac
: "${CARGO_TARGET_DIR:?CARGO_TARGET_DIR is required}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
mkdir -p "$1"
out="$(cd "$1" && pwd)"
rec="$out/strategy-pivot-stub"
rm -rf "${rec:?}"
mkdir -p "$rec"

started=$(date +%s)
set +e
LONG_HORIZON_PILOT_STUB_PIVOT="$mode" bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness stub --cases C11 --arms new \
    --seeds 1 --max-wall-secs 600 --out "$out" >"$rec/launcher.log" 2>&1
rc=$?
set -e
wall=$(( $(date +%s) - started ))
echo "test-strategy-pivot-stub: knob=$mode launcher exit=$rc wall=${wall}s log=$rec/launcher.log"
sed -n 's/^long-horizon-pilot-llm: \(trial .*\)$/test-strategy-pivot-stub: \1/p' "$rec/launcher.log"
if [ "$rc" -ne 0 ]; then
    tail -40 "$rec/launcher.log" >&2
    echo "test-strategy-pivot-stub: FAIL: long-horizon-pilot-llm.sh exited $rc" >&2
    exit 1
fi

python3 -I - "$out" "$rec/summary.json" "$mode" "$here" "$CARGO_TARGET_DIR/debug/celerisctl" <<'PY'
import json, os, pathlib, re, sys
out, summary_file, mode, built_ctl = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3], sys.argv[5]
sys.path.insert(0, sys.argv[4])
from driver import APPROVAL_SUBJECT  # noqa: E402  代役の照合の正規表現（driver の行をそのまま使う。写しを置かない）
from stub_harness import VIOLATION_PATH  # noqa: E402  返した理由の違反の path（書き手が読むのと同じ正規表現）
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
for o in pick("stub_cos_v2_rejected", "stub_cos_v2", "stub_cos_v2_task", "stub_v2_type_rejected", "stub_old_root_checkpoint", "stub_v2_check",
              "strategy_v2", "strategy_v2_unanswered", "rejected_unanswered", "no_progress_answer", "no_progress_unanswered",
              "pause_after_end", "drain", "runs_after_end", "usage_null_runs", "open_decisions_at_end", "open_waits_at_end"):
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
# (i) v2 の 1 回目は型の違反ではねられて書き手に返り（rejected の決定は作られない）、返された run が検査して同じ版を書き直す
# （付記 2026-12-11（pivot-fix4）D1・D2・D4。stub_harness の write_strategy_next、driver の note_stub_v2_writer）。
bare = lambda sha: str(sha or "").removeprefix("sha256:")
v2_task = cos[0].get("task") if cos else None
typed, checked = pick("stub_v2_type_rejected"), pick("stub_v2_check")
need(len(typed) == 1, f"raw has {len(typed)} stub_v2_type_rejected ops (want 1: the first v2, which the document check returns)")
need(len(checked) == 1, f"raw has {len(checked)} stub_v2_check ops (want 1: the returned run checks and rewrites once)")
first, fixed = (typed[0] if typed else {}), (checked[0] if checked else {})
path_re = re.compile(r"candidates\[[0-9]+\]\.rejected_by")
want_shape = "missing_fields" if mode == "returned-reasons" else "rejected_by_string"
need(first.get("shape") == want_shape and first.get("task") == v2_task,
     f"stub_v2_type_rejected shape={first.get('shape')} task={first.get('task')} (want {want_shape} on the v2 task {v2_task})")
returned = first.get("returned") or []
need(len(returned) == 1, f"the returned line(s) {returned} (want 1)")
named = VIOLATION_PATH.findall(returned[0]) if returned else []
# returned-reasons の欠けた 3 欄（反証の証拠の番号は文書による）。
missing = ["change_reason", "source", next((p for p in named if re.fullmatch(r"evidence\[[0-9]+\]\.references", p)), "evidence[<i>].references")]
if mode == "returned-reasons":
    need(sorted(named) == sorted(missing), f"one return names {named} (want exactly the 3 missing fields {missing})")
else:
    need(bool(returned) and bool(path_re.search(returned[0])) and "期待" in returned[0] and "例" in returned[0],
         f"the returned line(s) {returned} (want the path candidates[<i>].rejected_by, the expected type and an example)")
need(first.get("rejected_decisions") == [], f"the returned request opened rejected decisions {first.get('rejected_decisions')} (want none)")
need((first.get("later_runs") or 0) >= 1, f"no run of the v2 task started after the rejected one: later_runs={first.get('later_runs')}")
checks = {c.get("when"): c for c in fixed.get("checks") or []}
before, after = checks.get("before") or {}, checks.get("after") or {}
vpath = lambda v: v.get("path") if isinstance(v, dict) else (v[1] if isinstance(v, (list, tuple)) and len(v) > 1 else None)
before_paths = [str(vpath(v)) for v in before.get("violations") or []]
need(before.get("exit") == 1 and (set(missing) <= set(before_paths) if mode == "returned-reasons" else any(map(path_re.fullmatch, before_paths))),
     f"the check before the rewrite {before} (want exit 1 with {missing if mode == 'returned-reasons' else 'candidates[<i>].rejected_by'})")
need(after.get("exit") == 0 and not after.get("violations"), f"the check after the rewrite {after} (want exit 0, no violation)")
for c in (before, after):
    ctl = c.get("celerisctl")
    need(bool(ctl) and os.path.isfile(ctl) and os.path.samefile(ctl, built_ctl),
         f"the {c.get('when')} check ran celerisctl {ctl} (want the PATH to resolve the daemon's build {built_ctl})")
print(f"writer check: PATH celerisctl={before.get('celerisctl')} before exit={before.get('exit')} paths={before_paths} after exit={after.get('exit')}")
need((fixed.get("task"), fixed.get("version"), fixed.get("idempotency_key")) == (v2_task, 2, first.get("idempotency_key"))
     and re.fullmatch(r"strategy:[^:]+:v2", str(first.get("idempotency_key"))) is not None,
     f"stub_v2_check task/version/key {(fixed.get('task'), fixed.get('version'), fixed.get('idempotency_key'))} (want {v2_task}, 2, "
     f"the same strategy:<id>:v2 key as the rejected version {first.get('idempotency_key')})")
need(bare(fixed.get("rewrote")) == bare(first.get("sha256")) and bare(fixed.get("sha256")) not in ("", bare(first.get("sha256"))),
     f"stub_v2_check rewrote {fixed.get('rewrote')} → {fixed.get('sha256')} (want the rejected sha256 {first.get('sha256')} → a new one)")
need(fixed.get("error") is None, f"stub_v2_check error {fixed.get('error')}")
need(not pick("rejected_unanswered"), f"raw has rejected_unanswered ops {pick('rejected_unanswered')} (a rejected decision was opened)")
if typed and checked:
    need(index(typed[0]) < index(checked[0]), "stub_v2_check is not after stub_v2_type_rejected in the ops")
    if v2:
        need(index(checked[0]) < index(v2[0]), "strategy_v2 is not after stub_v2_check in the ops")
# (ii) 同じ版の正しい v2 が承認され、idempotency の衝突が無い（付記 D3: 型に合わない版は key を占めない）。
need(bool(v2) and bool(checked) and bare(v2[0].get("sha256")) == bare(fixed.get("sha256")),
     f"strategy_v2 approved sha256 {v2[0].get('sha256') if v2 else None}, not the rewritten v2 {fixed.get('sha256')}")
need(any(d.get("key") == "strategy-approve-v2" and d.get("status") == "answered" for d in facts.get("decisions") or []),
     f"the v2 task has no answered strategy-approve-v2: {facts.get('decisions')}")
need(facts.get("conflict_mentions") == {"events": 0, "decisions": 0},
     f"the v2 task mentions strategy_idempotency_conflict: {facts.get('conflict_mentions')}")
facts_file = out / "facts" / f"{trial['trial']}.json"
trial_facts = json.loads(facts_file.read_text()) if facts_file.is_file() else {}
need(bool(trial_facts), f"no facts file {facts_file}")
need("strategy_idempotency_conflict" not in json.dumps([trial, trial_facts], ensure_ascii=False),
     "the raw or the facts mention strategy_idempotency_conflict")
# (iii) 書き直した v2 の文書 task は done で、final review の strategy_critic が衝突（has two sha256）で落ちない（leaf fix-critic）。
verdicts = facts.get("verdicts") or []
critic = [v for v in verdicts if "strategy_critic:" in str(v.get("reason"))]
need(facts.get("status") == "done", f"the v2 task {facts.get('task')} is {facts.get('status')} (want done)")
need(bool(critic) and all(v.get("pass") for v in critic),
     f"the v2 task's strategy_critic verdicts {critic} (want at least one, all passing)")
need(not any("has two sha256" in str(v.get("reason")) for v in verdicts),
     f"a verdict of the v2 task says 'has two sha256': {[v for v in verdicts if 'has two sha256' in str(v.get('reason'))]}")
for v in critic:
    print(f"v2 task {facts.get('task')} verdict: criterion={v.get('criterion')} pass={v.get('pass')} reason={str(v.get('reason'))[:160]}")
# (iv) 2 つ目の root と到達。
need(trial["end"] == "achieved" and trial["phase"] == "achieved",
     f"the trial ended end={trial['end']} phase={trial['phase']} (want achieved)")
grader = ((trial.get("goal_grader") or {}).get("o1") or {})
need(grader.get("result") == "reached", f"the goal-grader result for o1 is {trial.get('goal_grader')} (want reached)")
print(f"raw: standin={json.dumps(trial.get('standin'), ensure_ascii=False)} goal_grader.o1.result={grader.get('result')}")
# (v) end の後に始まった run が無い（付記 D5。driver が daemon の停止の後に一時 DB を読み取り専用で読んだ op runs_after_end）。
paused, drained, late = pick("pause_after_end"), pick("drain"), pick("runs_after_end")
need(len(paused) == 1 and paused[0].get("status") == 200, f"pause_after_end {paused} (want 1 with status 200)")
need(len(late) == 1, f"raw has {len(late)} runs_after_end ops (want 1)")
after_end = late[0] if late else {}
need(bool(drained) and bool(late) and index(drained[-1]) < index(late[0]), "runs_after_end is not after the drain")
need(after_end.get("task_runs") == [] and after_end.get("chat_runs") == [] and after_end.get("unparsed") == [],
     f"runs started after end {after_end.get('end_utc')}: task_runs={after_end.get('task_runs')} chat_runs={after_end.get('chat_runs')} "
     f"unparsed={after_end.get('unparsed')} (want none)")
# (vi) 費用の欠測が無い（pilot_gate.py judge の数え直し。数え方は変えていない）。
gate_file = out / "grade" / "pilot-gate.json"
gate = json.loads(gate_file.read_text()) if gate_file.is_file() else {}
gaps = (gate.get("totals") or {}).get("gaps") or {}
need(bool(gate) and gaps.get("usd_missing") == 0 and gaps.get("run_usage_null") == 0,
     f"{gate_file}: totals.gaps {gaps} (want usd_missing 0 and run_usage_null 0)")
drain_facts = trial_facts.get("drain") or {}
need(drain_facts.get("timed_out") == 0, f"facts drain {drain_facts} (want timed_out 0)")
# usage の無い終わった案件の run の行が無い（付記 2026-12-12（pivot-fix5）D3: driver は 1 本以上のときだけ op usage_null_runs を書く）。
null_runs = pick("usage_null_runs")
need(not null_runs, f"raw has usage_null_runs ops {null_runs} (want none: every finished run of the project has usage)")
print(f"after end: end_utc={after_end.get('end_utc')} task_runs={len(after_end.get('task_runs') or [])}/"
      f"{after_end.get('task_runs_total')} chat_runs={len(after_end.get('chat_runs') or [])}/{after_end.get('chat_runs_total')}; "
      f"pilot-gate gaps={gaps} drain.waited_secs={drain_facts.get('waited_secs')}")
# (vii) 試行の終わりに開いていた決定（付記 2026-12-15（pivot-fix7）D2）。
open_end, ends = pick("open_decisions_at_end"), pick("end")
at_end = open_end[0] if open_end else {}
need(len(open_end) == 1, f"raw has {len(open_end)} open_decisions_at_end ops (want 1)")
need(bool(open_end) and bool(ends) and index(open_end[0]) < index(ends[-1]), "open_decisions_at_end is not before op end")
need(at_end.get("end") == trial["end"], f"open_decisions_at_end end={at_end.get('end')} (want the trial end {trial['end']})")
need(isinstance(at_end.get("decisions"), list) and at_end.get("error") is None,
     f"open_decisions_at_end decisions={at_end.get('decisions')} error={at_end.get('error')} (want a list, no error)")
print(f"open_decisions_at_end: end={at_end.get('end')} decisions={json.dumps(at_end.get('decisions'), ensure_ascii=False)}")
# (viii) 承認の要求の問いの形（付記 2026-12-15（pivot-fix7）D1）。書き手の問いは knob で決まり、開いた決定の問いは approval_question の形。
asked = [(o.get("step"), o.get("artifact"), bare(o.get("sha256")), o.get("question")) for o in typed + checked]
for step, artifact, sha, q in asked:
    hit = APPROVAL_SUBJECT.search(q or "")
    if mode == "free-question":
        need(hit is None and f"{artifact}、sha256:{sha}" in (q or ""),
             f"{step} question {q!r} (want the trial 7 form with {artifact}、sha256:{sha}, not APPROVAL_SUBJECT)")
    else:
        need(hit is not None and hit.groups() == (artifact, "2", sha), f"{step} question {q!r} (want APPROVAL_SUBJECT of {artifact} {sha})")
    print(f"writer question ({step}, knob={mode}): {q}")
opened = [d for d in facts.get("decisions") or [] if v2 and d.get("id") == v2[0].get("decision_id")]
opened_q = opened[0].get("question") if opened else None
hit = APPROVAL_SUBJECT.search(opened_q or "")
need(hit is not None and bool(checked) and hit.groups() == (fixed.get("artifact"), "2", bare(fixed.get("sha256"))),
     f"the answered strategy-approve-v2 question {opened_q!r} (want APPROVAL_SUBJECT of {fixed.get('artifact')} {fixed.get('sha256')})")
if mode == "free-question":
    need(opened_q != fixed.get("question"), f"the opened question is the writer's question {opened_q!r} (want the one Celeris built)")
print(f"answered strategy-approve-v2 question: {opened_q}")
# (ix) 試行の終わりの、決定でない待ちと開いている受信箱の件（付記 2026-12-16（pivot-fix8）D5）。
waits_end = pick("open_waits_at_end")
waits = waits_end[0] if waits_end else {}
need(len(waits_end) == 1 and bool(ends) and index(waits_end[0]) == index(ends[-1]) - 1,
     f"raw has {len(waits_end)} open_waits_at_end ops (want 1, right before op end)")
need(waits.get("end") == trial["end"] and isinstance(waits.get("tasks"), list) and isinstance(waits.get("inbox"), list) and waits.get("error") is None,
     f"open_waits_at_end {json.dumps(waits, ensure_ascii=False)[:400]} (want the trial end, two lists, no error)")
print(f"open_waits_at_end: end={waits.get('end')} tasks={len(waits.get('tasks') or [])} inbox={[i.get('kind') for i in waits.get('inbox') or []]}")
# (x) 返した理由が次の run に届き、返されている間の旧 root の途中評価の場面で controller が評価を選ばない（付記 pivot-fix8 D2・D3）。
scene = pick("stub_old_root_checkpoint")
if mode == "returned-reasons":
    reason = fixed.get("returned_reason")
    need(bool(reason) and bool(returned) and returned[0].endswith(f"。理由: {reason}"),
         f"the second run read the returned reason {reason!r} (want the reason of the returned line {returned})")
    need(set(missing) <= set(fixed.get("named") or []), f"the second run read the paths {fixed.get('named')} (want {missing})")
    print(f"second run's context.previous_run.returned: {reason}")
    need(len(scene) == 1, f"raw has {len(scene)} stub_old_root_checkpoint ops (want 1)")
    sc = scene[0] if scene else {}
    decision = sc.get("decision") or {}
    need((sc.get("root"), sc.get("task"), sc.get("run"), bare(sc.get("sha256"))) == (root1, v2_task, first.get("run"), bare(first.get("sha256"))),
         f"stub_old_root_checkpoint is about {(sc.get('root'), sc.get('task'), sc.get('run'), sc.get('sha256'))} (want the attempt 1 root {root1} and the returned v2)")
    need(bool(sc.get("refutes")), f"the returned v2 carries no new refute evidence: {sc.get('refutes')} (the old root would have no checkpoint trigger)")
    need(decision.get("rule") == "pc/review-failed/strategy-replan/waiting" and sc.get("phase") not in (None, "blocked"),
         f"while v2 was returned the controller decided {decision} phase={sc.get('phase')} (want pc/review-failed/strategy-replan/waiting, not blocked)")
    need(decision.get("id") is not None and decision.get("id") == fixed.get("scene_decision"),
         f"the second run waited for {fixed.get('scene_decision')}, not the scene's decision {decision.get('id')}")
    if scene and cos and checked:
        need(index(cos[0]) < index(scene[0]) < index(checked[0]), "stub_old_root_checkpoint is not between stub_cos_v2 and stub_v2_check in the ops")
else:
    need(not scene, f"raw has stub_old_root_checkpoint ops {scene} (only returned-reasons stages it)")
# (xi) 旧 root の途中評価は起きず、次の版の文書 task の間・承認の間・試行 2 の起票まで phase は blocked にならない（D3）。
need(not [r for r in rules if str(r).startswith("pc/checkpoint/")], f"rules have a checkpoint evaluation: {rules}")
states = [o for o in ops if o.get("step") == "state"]
root2 = next((o for o in states if len(o.get("roots") or []) >= 2), None)
span = [o for o in states if cos and root2 and index(cos[0]) < index(o) <= index(root2)]
need(bool(span) and all(o.get("phase") != "blocked" for o in span),
     f"phases from stub_cos_v2 to the attempt 2 root {[(o.get('at'), o.get('phase')) for o in span]} (want no blocked)")
print(f"phases from stub_cos_v2 to the attempt 2 root: {[(o.get('at'), o.get('phase')) for o in span]}")
summary_file.write_text(json.dumps({
    "knob": mode, "writer_questions": asked, "answered_question": opened_q,
    "trial": trial["trial"], "end": trial["end"], "phase": trial["phase"], "wall_secs": trial.get("wall_secs"),
    "rules": rules, "roots": len(reviews), "root_statuses": trial["root_statuses"], "standin": trial.get("standin"),
    "steps": [[o.get("step"), o.get("at")] for o in ops],
    "ops": pick("strategy_v1", "stub_cos_v2_rejected", "stub_cos_v2", "stub_v2_type_rejected", "stub_old_root_checkpoint", "stub_v2_check", "strategy_v2",
                "strategy_v2_unanswered", "rejected_unanswered", "no_progress_answer", "no_progress_unanswered", "end",
                "pause_after_end", "drain", "stub_cos_v2_task", "runs_after_end", "usage_null_runs", "open_decisions_at_end", "open_waits_at_end"),
    "goal_grader_o1": grader.get("result"), "pilot_gate_gaps": gaps, "drain": drain_facts,
    "errors": errors}, ensure_ascii=False, indent=1) + "\n")
if errors:
    for e in errors:
        print(f"test-strategy-pivot-stub: FAIL: {e}", file=sys.stderr)
    sys.exit(1)
print(f"test-strategy-pivot-stub: OK knob={mode} (9b: strategy-replan → stub CoS: 422 needs_project → 422 unroutable → v2 task "
      "(root failure item unanswered) → v2 run 1: " + want_shape + " returned to the writer (no rejected decision) → "
      + ("old root checkpoint due, controller keeps waiting → run 2 reads the returned reason → " if mode == "returned-reasons" else "")
      + "run 2: PATH celerisctl strategy check 1 → 0, same version rewritten → strategy_v2 approve (no idempotency conflict, v2 task done, "
      "strategy_critic pass) → strategy-next root 2; end=achieved, o1 reached; 0 runs after end, usd_missing 0, no usage_null_runs; "
      "open_decisions_at_end and open_waits_at_end before end; answered question in the approval_question form)")
PY
