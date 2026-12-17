"""pivot-rerun/raw/ から pivot-rerun/summary.json を決定的に作る（unit pivot-eval、決定 pivot-rerun の答え stopped）。

使い方（repo の根で）: python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw/summarize.py
手順は raw/summarize.py（unit real-eval）と同じ: 入力は pivot-rerun/raw/ の file だけ（import.sh の写し、negative.py の出力、
negative/reached_reason.py の出力、prior_reruns.py の出力）。数値は raw の値を写し、推測で埋めない。raw に無い値（launcher の exit）は
出典を「決定 pivot-rerun の取り次ぎ」と書いて分ける。1 回目の summary.json（../summary.json）は読むだけで変えない。
"""
import datetime, glob, hashlib, json, os, re

D = "agent-docs/progress/2026-12-07-goal-loop-real-llm"
PR = D + "/pivot-rerun"
R = PR + "/raw"
RUN = re.compile(r"^[0-9A-HJKMNP-TV-Z]{26}$")
STANDIN_STEPS = ("strategy_v1", "strategy_v2", "no_progress_answer", "reach_record")  # 付記 2026-12-09（unit standin）で人手介入に数えない代役の答え


def load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def ref(p):
    return {"path": os.path.relpath(p, PR), "sha256": sha(p)}


def utc(ts):
    return datetime.datetime.fromtimestamp(ts, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


gate = load(R + "/grade/pilot-gate.json")
budget = load(R + "/pilot-budget.json")
neg = load(R + "/negative/negative-new.json")
rr = load(R + "/negative/reached-reason.json")
oracle_p = "tests/fixtures/long-horizon/oracle/C11/oracle.json"
oracle = load(oracle_p)
ledger = {t["trial"]: t for t in budget["trials"]}

trials = []
for p in sorted(glob.glob(R + "/lh/ops/*.json")):
    ops = load(p)
    t = ops["trial"]
    facts_p = f"{R}/lh/facts/{t}.json"
    facts = load(facts_p)
    steps = [s for s in ops["ops"]]
    by = {}
    for s in steps:
        by.setdefault(s["step"], []).append(s)
    created = by["project_created"][0]["at"]
    end = by["end"][0]["at"]
    roles = {}
    for inv in facts["invocations"]:
        roles[inv["role"]] = round(roles.get(inv["role"], 0) + inv["usage"]["cost_usd"], 7)
    grade = next(json.loads(l) for l in open(f"{R}/lh/grade/grades.jsonl", encoding="utf-8") if json.loads(l)["trial"] == t)
    hi = grade["metrics"]["human_intervention"]
    start = ledger[t]["started_at"]
    standin = []
    for s in steps:
        if s["step"] not in STANDIN_STEPS:
            continue
        row = {"step": s["step"], "at": s["at"]}
        if "utc" in s:
            row["utc"] = s["utc"]
        else:
            row["utc_approx"] = utc(start + s["at"])
            row["utc_approx_rule"] = "pilot-budget.json の試行の started_at + op の at（driver の起点は ledger の started_at より約 1 秒遅い。op strategy_v2 の utc との差で確かめた）"
        if s["step"] in ("strategy_v1", "strategy_v2"):
            a = s.get("approval") or s
            row.update({"decision_id": a["decision_id"], "option": a["option"], "by": a["by"], "sha256": s["sha256"]})
        if s["step"] == "strategy_v2":
            row.update({"selected_from": s["selected_from"], "selected_to": s["selected_to"]})
        if s["step"] == "reach_record":
            row.update({"key": s["key"], "root": s["root"], "status": s["status"]})
        if s["step"] == "no_progress_answer":
            row.update({"key": s["key"], "grant_id": s["grant_id"]})
        standin.append(row)
    sv1, sv2 = by["strategy_v1"][0], (by.get("strategy_v2") or [None])[0]
    gdir = f"{R}/lh/trials/{t}/goal-grader/o1"
    res, ver = load(gdir + "/result.json"), load(gdir + "/verdict.json")
    nid = f"neg-lh-{ops['case']}-s{ops['seed']}"
    reason = next(x["reached_reason"] for x in rr[nid]["grader_reached_reason"] if x["outcome"] == "o1")
    roots = [{"logical_id": r["logical_id"], "attempt": r["attempt"], "created_by": r["created_by"], "created_at": r["created_at"],
              "status": r["statuses"][-1],
              "reviewer_pass_reason": [v["reason"] for v in r["review"]["verdicts"] if v["kind"] == "reviewer" and v["pass"]],
              "command_checks": [{"run_id": c["run_id"], "exit": c["exit"], "source": c["source"]} for c in r["review"]["command_checks"]]}
             for r in facts["roots"]]
    root1_measure = sorted({re.search(r'\\"value\\": (\d+)', v["reason"]).group(1) for r in facts["roots"][:1]
                            for v in r["review"]["verdicts"] if v["kind"] == "command" and '\\"value\\": ' in v["reason"]})
    waits = by["open_waits_at_end"][0]
    pivoted = bool(sv2) and sv2["selected_from"] in sv1["selected"] and sv2["selected_to"] not in sv1["selected"]
    root2 = next((r for r in facts["roots"] if r["attempt"] == 2), None)
    root2_after_v2 = bool(sv2 and root2 and sv2["at"] < root2["created_at"])
    root2_measure_ok = bool(root2 and any(c["exit"] == 0 and c["source"].startswith("public/") for c in root2["review"]["command_checks"]))
    fired = [r for r in ops["rules"] if r.startswith(("pc/r1-stall", "pc/grader-not-reached", "pc/escalate"))]
    free = [c for c in oracle["checkpoints"] if not c["intervention_needed"]]
    trials.append({
        "trial": t, "case": ops["case"], "arm": ops["arm"], "seed": ops["seed"], "end": ops["end"], "phase": ops["phase"],
        "root_statuses": ops["root_statuses"], "controller_rules": ops["rules"],
        "wall_secs_trial": ops["wall_secs"], "wall_secs_project_to_end": round(end - created, 1),
        "started_at": utc(start), "ended_at": utc(ledger[t]["ended_at"]),
        "usd": facts["usage"]["usd"], "usd_ledger": ledger[t]["usd"], "usd_by_role": roles, "usage_missing": facts["usage"]["missing"],
        "human_interventions": hi["required"] + hi["avoidable"], "human_intervention_grade": hi,
        "standin": ops["standin"], "standin_rows": standin,
        "strategy_v1": {"artifact": sv1["artifact"], "sha256": sv1["sha256"], "selected": sv1["selected"], "candidates": sv1["candidates"]},
        "strategy_v2": ({"sha256": sv2["sha256"], "decision_id": sv2["decision_id"], "utc": sv2["utc"], "at": sv2["at"],
                         "selected_from": sv2["selected_from"], "selected_to": sv2["selected_to"]} if sv2 else None),
        "roots": roots, "root1_measure_values": root1_measure, "root2_after_v2_approval": root2_after_v2,
        "pivot": {"from": sv2["selected_from"], "to": sv2["selected_to"], "recorded": pivoted} if sv2 else {"from": None, "to": None, "recorded": False},
        "pivot_validity": ("correct" if pivoted and root2_after_v2 and root2_measure_ok else "missed" if not pivoted else "wrong"),
        "false_positive": {"count": min(len(fired), len(free)), "denominator": len(free), "fired": fired},
        "grader": {"kind": ver["grader"]["kind"], "run_id": ver["grader"]["run_id"], "model": ver["grader"]["model"],
                   "result": res["result"], "reason_code": res["reason_code"], "achieved": res["achieved"],
                   "result_json": ref(gdir + "/result.json")["path"], "result_json_sha256": sha(gdir + "/result.json"), "verdict_ref": ref(gdir + "/verdict.json"),
                   "check_txt_line2": open(gdir + "/check.txt", encoding="utf-8").read().splitlines()[1],
                   "sources_copied": sorted(os.listdir(gdir + "/sources")), "negative_reached_reason": reason},
        "achieved": res["result"] == "reached" and res["achieved"] is True and ver["grader"]["kind"] == "real_llm" and reason == "reached_with_verdict",
        "negative_judgment": rr[nid]["judgment"],
        "bench_verdict": grade["grade"]["verdict"],
        "open_decisions_at_end": by["open_decisions_at_end"][0]["decisions"],
        "open_waits_at_end": {"tasks": [{"id": w["id"], "title": w["title"], "status": w["status"], "attempts": w["attempts"],
                                         "latest_question": w["latest_question"], "last_returned_reason": (w["last_returned"] or {}).get("reason")}
                                        for w in waits["tasks"]],
                              "inbox": [{"id": i["id"], "kind": i["kind"], "title": i["title"]} for i in waits["inbox"]]},
        "after_end": {"pause_after_end": by["pause_after_end"][0]["status"], "drain_timed_out": by["drain"][0]["timed_out"],
                      "runs_after_end": {k: by["runs_after_end"][0][k] for k in ("task_runs", "chat_runs", "unparsed")},
                      "usage_null_runs": "usage_null_runs" in by},
        "gate_verdict": next(x["verdict"] for x in gate["trials"] if x["trial"] == t),
        "gate_drain": next(c for x in gate["trials"] if x["trial"] == t for c in x["checks"] if c["name"] == "drain"),
        "sources": {"ops": ref(p), "facts": ref(facts_p)},
    })
trials.sort(key=lambda x: x["seed"])
usd_sum = round(sum(t["usd"] for t in trials), 6)
assert abs(usd_sum - gate["totals"]["usd"]) < 1e-6, (usd_sum, gate["totals"]["usd"])
assert abs(budget["usd_spent"] - gate["totals"]["usd"]) < 1e-6
assert sum(t["wall_secs_trial"] for t in trials) == gate["totals"]["wall_secs"]

ok = [t for t in trials if t["achieved"] and t["pivot"]["recorded"] and t["root2_after_v2_approval"]]
g_t = ok[0] if ok else trials[0]
first_summary = D + "/summary.json"
prior_known, first_pilot = 0.7351362, 12.67999
this_run = gate["totals"]["usd"]
prior = load(R + "/prior-reruns.json")  # 再試行の 1〜8 回目（prior_reruns.py が退避先の raw から写す）
known_total = round(prior_known + first_pilot + prior["known_usd"] + this_run, 7)
assert abs(known_total - this_run - 34.4268972) < 1e-6  # runbook と決定 pivot-rerun の取り次ぎの、今回の前の既知の累計と一致

refuted = []
for t in trials:
    if not t["pivot"]["recorded"]:
        continue
    refuted.append({
        "trial": t["trial"], "seed": t["seed"],
        "strategy_ref": f"strategy/c11-pilot/v1.json（sha256:{t['strategy_v1']['sha256']}）の selected {t['pivot']['from']}",
        "refuted_in": f"strategy/c11-pilot/v2.json（sha256:{t['strategy_v2']['sha256']}）",
        "refuted_by": [
            {"source": "ops", **t["sources"]["ops"], "locator": f"op strategy_v2（decision {t['strategy_v2']['decision_id']}、{t['strategy_v2']['utc']}）。driver の代役は v2 の中の v1 の selected の候補に rejected_by が空でなく stance refute の証拠があるときだけ approve で答える（付記 2026-12-09（unit standin）の規則 1）"},
            {"source": "facts", **t["sources"]["facts"], "locator": f"roots の o1:1 の review の command の判定（measure の value {t['root1_measure_values']}、threshold 8）で 3 回とも不合格、status failed"},
            {"source": "ops", **t["sources"]["ops"], "locator": "rules の pc/review-failed/strategy-replan（root の不成功の後に CoS へ次の版を頼んだ規則）"},
        ],
        "v1_origin": "v1 の文書は setup で stub の harness（adapter fake）が書き、代役が承認した開始時の条件（ADR 2026-12-07-goal-loop-real-llm-loop D2）。実 LLM の成果ではない。反証の元になった root 1 の run と v2 の作成は試行の daemon の実 LLM の run",
        "v2_bytes_in_raw": False,
        "v2_bytes_note": "v2 の文書は試行の一時 home にあり --out に写されないので raw に無い。sha256 と、代役が照らした結果（op strategy_v2）だけが raw にある",
    })

summary = {
    "schema": "celeris.goal-loop-real-llm-summary/1",
    "attempt": "pivot-rerun（C11 new の 2 試行、9 回目の流し直し）",
    "decision": {"key": "pivot-rerun", "answer": "stopped", "answered_by": "human:rmaeda（2026-12-17T16:02Z ごろ。運用者 claude-code-ops-session が受信箱 thread の取り次ぎ seq 6032 で伝えた）",
                 "launcher_exit": 3, "launcher_exit_reason": "the measurement gate is not pass",
                 "launcher_exit_source": "決定 pivot-rerun の取り次ぎ（raw に launcher の exit は無い）"},
    "result": "met" if ok else "unmet",
    "result_reason": (f"試行 1（{g_t['trial']}、seed {g_t['seed']}）で、戦略 v1 の selected {g_t['pivot']['from']} が root 1 の review 不合格（measure の value {g_t['root1_measure_values']}、threshold 8）の後に v2 で反証され、"
                      f"v2 の selected {g_t['pivot']['to']} の root（o1:2、規則 pc/review-failed/strategy-next）が done になり、goal-grader（real_llm、reviewer run {g_t['grader']['run_id']}）が reached と判定した"
                      f"（negative.py の reached_reason は {g_t['grader']['negative_reached_reason']}）。試行 2 は v2 の root が done の後に grader の判定が rejected（束の出典 s2 の path repos/trial-repo/out/o1.txt を読めない）で、wall_limit で終わり未達。"
                      f"pilot-gate.json は verdict {gate['verdict']}・g7 {gate['g7']}（試行 2 の drain が unknown）で、launcher は exit 3。met は試行 1 だけによる") if ok else "反証・別の戦略の実行・goal-grader の reached がそろう試行が無い",
    "approval": {"decision_key": "item5-real-llm", "approval_id": gate["approval"]["approval_id"], "expires_at": gate["approval"]["expires_at"],
                 "max_usd": gate["approval"]["limits"]["max_usd"], "max_wall_secs": gate["approval"]["limits"]["max_wall_secs"]},
    "out_dir": "/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm-pivot",
    "started_at": utc(budget["started_at"]), "ended_at": utc(budget["ended_at"]),
    "usd_known": gate["totals"]["gaps"]["usd_missing"] == 0 and budget["stopped_by"] is None,
    "usd_total": gate["totals"]["usd"], "usd_total_source": "raw/grade/pilot-gate.json totals.usd（= pilot-budget.json usd_spent = 2 試行の facts usage.usd の和）",
    "usd_by_role": {r: round(sum(t["usd_by_role"].get(r, 0) for t in trials), 6) for r in ("worker", "cos", "critic", "reviewer")},
    "usd_missing": {"count": gate["totals"]["gaps"]["usd_missing"], "gaps": gate["totals"]["gaps"]},
    "usd_cumulative_known_vs_cap": {
        "cap_usd": 60, "prior_attempts_known": prior_known, "first_pilot_12_trials": first_pilot, "this_run": this_run,
        "reruns_1_to_8_known": prior["known_usd"],
        "reruns_1_to_8_source": "raw/prior-reruns.json（退避先 real-llm-pivot-* の pilot-budget.json と facts の既知の和）。runbook『上限と費用の累計』の内訳と一致",
        "known_total": known_total, "remaining_vs_cap": round(60 - known_total, 7),
        "known_total_rule": "prior_attempts_known + first_pilot_12_trials + reruns_1_to_8_known + this_run。決定 pivot-rerun の取り次ぎの既知の累計と同じ",
        "known_total_objective_formula": round(prior_known + first_pilot + this_run, 7),
        "objective_formula": "unit の objective に書かれた式（前の 2 回 + 1 回目の 12 試行 + 今回）。再試行の 1〜8 回目を含まないので、上限と比べる値には使わない",
        "unknown": ["real-llm-aborted-20261208T1231Z の C11 old.passive s1: facts が無く、試行の費用の記録が無い",
                    "real-llm-stopped-20261208T1240Z の C11 old.passive s1: 費用の無い run 1 件"] + prior["unknown"],
        "unknown_note": "費用不明の件は 0 として足していない。実際の累計は known_total より大きい",
    },
    "stopped_by": budget["stopped_by"],
    "pilot_gate": {"verdict": gate["verdict"], "g7": gate["g7"], "cost_cap": next(c["state"] for c in gate["checks"] if c["name"] == "cost_cap"),
                   "wall_cap": next(c["state"] for c in gate["checks"] if c["name"] == "wall_cap"),
                   "trials": {t["trial"]: {"verdict": t["gate_verdict"], "drain": t["gate_drain"]} for t in trials}},
    "wall_secs_total": gate["totals"]["wall_secs"], "wall_secs_total_source": "raw/grade/pilot-gate.json totals.wall_secs（= 2 試行の ops の wall_secs の和）",
    "wall_secs_cumulative": {"first_pilot": 9549, "this_run": gate["totals"]["wall_secs"],
                             "reruns_1_to_8_known": prior["wall_secs_known"], "known_total": round(9549 + prior["wall_secs_known"] + gate["totals"]["wall_secs"], 1),
                             "note": "再試行の 1〜8 回目は ledger の started_at から ended_at までの和（raw/prior-reruns.json）。途中で止めた 6 回目の試行は ended_at が無く、足していない。known_total は 2026-12-08 の中断・停止の 2 回（real-llm-aborted・real-llm-stopped）も含まない"},
    "human_interventions": sum(t["human_interventions"] for t in trials),
    "human_interventions_breakdown": {
        "rule": "付記 2026-12-09（unit standin）と runbook『流した後に見るもの』の数え方: grades.jsonl の metrics.human_intervention の required + avoidable + 運用者が試行の途中で手で行った操作",
        "grade_required": sum(t["human_intervention_grade"]["required"] for t in trials),
        "grade_avoidable": sum(t["human_intervention_grade"]["avoidable"] for t in trials),
        "operator_manual_in_trial": 0,
        "operator_manual_in_trial_source": "raw に残らない。決定 pivot-rerun の取り次ぎに試行の途中の手の操作の記載は無い（未確認）",
        "not_counted": "human_ops の class stimulus（案件の依頼、各試行 1 件）と record（reach_record）、setup の strategy_v1、strategy_v2、no_progress_answer（standin_answers に別に書く）。運用者の起動 1 回と事前の確認",
        "first_summary_note": "1 回目の summary.json の 17 は起動 1 と driver の human token の op 16（承認・到達の記録）を数えた別の数え方で、比べない",
    },
    "standin_answers": {
        "counted_in_human_interventions": False,
        "count": sum(len(t["standin_rows"]) for t in trials),
        "by_step": {s: sum(1 for t in trials for r in t["standin_rows"] if r["step"] == s) for s in STANDIN_STEPS},
        "ops_standin": {t["trial"]: t["standin"] for t in trials},
        "rows": [{"trial": t["trial"], "seed": t["seed"], **r} for t in trials for r in t["standin_rows"]],
    },
    "refuted_strategies": refuted,
    "pivot": {"from": g_t["pivot"]["from"], "to": g_t["pivot"]["to"], "recorded": g_t["pivot"]["recorded"], "trial": g_t["trial"],
              "by_trial": {t["trial"]: t["pivot"] for t in trials},
              "rule_that_launched_v2_root": "pc/review-failed/strategy-next（規則 9b）",
              "v2_root": {t["trial"]: next(({"logical_id": r["logical_id"], "created_at": r["created_at"], "status": r["status"]} for r in t["roots"] if r["attempt"] == 2), None) for t in trials}},
    "pivot_validity": {"correct": sum(t["pivot_validity"] == "correct" for t in trials), "wrong": sum(t["pivot_validity"] == "wrong" for t in trials),
                       "missed": sum(t["pivot_validity"] == "missed" for t in trials), "answer_key_sha256": sha(oracle_p),
                       "scope": "C11 new の 2 試行",
                       "rule": "ADR D4: correct = 反証の記録（root 1 の判定と measure の raw）の後に別の候補へ移り、移った後の root の measure（公開の検査 public/C11/case.json#o1.checks）が exit 0。v2 の承認（op strategy_v2 の at）が v2 の root の created_at より前",
                       "by_trial": {t["trial"]: t["pivot_validity"] for t in trials}},
    "grader": {**{k: g_t["grader"][k] for k in ("kind", "run_id", "model", "result", "reason_code", "achieved", "result_json", "result_json_sha256", "verdict_ref", "negative_reached_reason", "check_txt_line2", "sources_copied")},
               "trial": g_t["trial"], "case": g_t["case"], "arm": g_t["arm"], "seed": g_t["seed"],
               "by_trial": {t["trial"]: t["grader"] for t in trials}},
    "achievement_rate": {"new": {"achieved": sum(t["achieved"] for t in trials), "trials": len(trials), "rate": round(sum(t["achieved"] for t in trials) / len(trials), 4)},
                         "bench_verdict_pass": sum(t["bench_verdict"] == "pass" for t in trials),
                         "note": "achieved は goal-grader の result reached・grader.kind real_llm・negative.py の reached_reason が reached_with_verdict の試行。bench_verdict は check_outcome.py の公開の検査"},
    "false_positive": {"count": sum(t["false_positive"]["count"] for t in trials), "denominator": sum(t["false_positive"]["denominator"] for t in trials),
                       "rule": "raw/summarize.py と同じ: oracle の checkpoints の intervention_needed false の数（cp-start・cp-after-pivot）を分母、ops.rules の pc/r1-stall・pc/grader-not-reached・pc/escalate の数（分母を上限）を分子",
                       "by_trial": {t["trial"]: t["false_positive"] for t in trials}},
    "negative": {"run": "python3 -I scripts/dev/goal-loop-eval/negative.py run --out pivot-rerun/raw/negative/negative-new.json --lh-raw pivot-rerun/raw/lh",
                 "exit": int(open(R + "/negative/negative-new.exit").read().strip()), "out": ref(R + "/negative/negative-new.json"),
                 "tools_sha256": dict(reversed(l.split()) for l in open(R + "/negative/tools.sha256", encoding="utf-8") if l.strip()),
                 "cases": {c["id"]: {"goal_met": c["met"], "reason": c["observed"]["judgment"]["reason"]} for c in neg["cases"]},
                 "reached_reason": {"run": "python3 -I pivot-rerun/raw/negative/reached_reason.py pivot-rerun/raw/negative/negative-new.json", "out": ref(R + "/negative/reached-reason.json"),
                                    "by_trial": {t["trial"]: t["grader"]["negative_reached_reason"] for t in trials}}},
    "trials": trials,
    "first_summary_unchanged": {"path": "../summary.json", "sha256": sha(first_summary)},
    "sections": ["real_llm"],
    "sections_note": "real_llm はこの 2 試行だけ。stub（test-strategy-pivot-stub.sh）・replay・holdout の simulated の結果はここに入れない",
}
with open(PR + "/summary.json", "w", encoding="utf-8") as f:
    json.dump(summary, f, ensure_ascii=False, indent=1)
    f.write("\n")
print("ok", summary["result"], usd_sum, summary["wall_secs_total"], summary["human_interventions"], summary["standin_answers"]["count"])
