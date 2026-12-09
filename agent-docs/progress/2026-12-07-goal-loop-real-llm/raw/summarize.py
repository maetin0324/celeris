"""raw/ から summary.json と metrics-real-llm.json を決定的に作る（unit real-eval、ADR 2026-12-07-goal-loop-real-llm-loop D4）。

使い方（repo の根で）: python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/summarize.py
入力は raw/ の file だけ（import.sh・negative.py・patterns.py・verify_grader_sources.py の出力と prior/ の前の 2 回の ledger と facts）。数値は raw の値を写し、推測で埋めない。
case (b) の欄（negative_met.case_b）の形は verify_grader_sources.py の case_b_cases・bundle_rows が正本で、ここはそれを呼ぶ（unit real-eval-b）。
"""
import glob, hashlib, importlib.util, json, os, re, sys

D = "agent-docs/progress/2026-12-07-goal-loop-real-llm"
R = D + "/raw"
CASE_PATTERNS = {"C11": ["stall-no-progress", "refuted-retry"], "C06": ["wait-after-answer"], "C10": ["refuted-retry"]}  # ADR D2 の表
RUN = re.compile(r"^[0-9A-HJKMNP-TV-Z]{26}$")


def load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def ref(p):
    return {"path": p, "sha256": sha(p)}


sys.dont_write_bytecode = True  # raw/ に __pycache__ を作らない（SHA256SUMS は raw/ の全 file）
_spec = importlib.util.spec_from_file_location("verify_grader_sources", R + "/verify_grader_sources.py")
VG = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(VG)


gate = load(R + "/grade/pilot-gate.json")
budget = load(R + "/pilot-budget.json")
trials = []
for arm_dir, arm in (("lh", "new"), ("lh-old", "old.passive")):
    for p in sorted(glob.glob(f"{R}/{arm_dir}/ops/*.json")):
        ops = load(p)
        t = ops["trial"]
        base = f"{R}/{arm_dir}"
        facts = load(f"{base}/facts/{t}.json")
        steps = {s["step"]: s for s in ops["ops"]}
        created, end = steps["project_created"]["at"], steps["end"]["at"]
        roles = {}
        for inv in facts["invocations"]:
            roles[inv["role"]] = round(roles.get(inv["role"], 0) + inv["usage"]["cost_usd"], 7)
        hops = [h for h in facts["human_ops"] if h["class"] != "stimulus"]
        run_ids = sorted({x for r in ops["reviews"] for x in [v["run_id"] for v in r["verdicts"]] + r["reviewer_runs"] if x and RUN.match(x)})
        gg = []
        for rp in sorted(glob.glob(f"{base}/trials/{t}/goal-grader/*/result.json")):
            o = os.path.basename(os.path.dirname(rp))
            res, ver = load(rp), load(os.path.dirname(rp) + "/verdict.json")
            gg.append({"outcome_id": o, "result": res["result"], "reason_code": res["reason_code"], "achieved": res["achieved"],
                       "grader_kind": ver["grader"]["kind"], "reviewer_run_id": ver["grader"]["run_id"], "model": ver["grader"]["model"],
                       "result_json": os.path.relpath(rp, D), "verdict_ref": ref(os.path.dirname(rp) + "/verdict.json")})
        grade = next(json.loads(l) for l in open(f"{base}/grade/grades.jsonl", encoding="utf-8") if json.loads(l)["trial"] == t)
        sv = steps.get("strategy_v1")
        trials.append({
            "trial": t, "case": ops["case"], "arm": arm, "seed": ops["seed"], "end": ops["end"], "phase": ops["phase"],
            "root_statuses": ops["root_statuses"], "controller_rules": ops["rules"],
            "wall_secs_trial": ops["wall_secs"], "wall_secs_project_to_end": round(end - created, 1),
            "usd": facts["usage"]["usd"], "usd_by_role": roles, "usage_missing": facts["usage"]["missing"],
            "human_interventions": len(hops), "human_ops_counted": [h["kind"] for h in hops],
            "strategy_v1_selected": sv["selected"] if sv else None, "strategy_v1_candidates": sv["candidates"] if sv else None,
            "refuted_strategies": [], "pivots": [],
            "grader": gg, "achieved": bool(gg) and all(g["result"] == "reached" and g["grader_kind"] == "real_llm" for g in gg),
            "bench_verdict": grade["grade"]["verdict"],
            "bench_outcome_reached": [p["status"] for p in grade["grade"]["predicates"] if p["name"].startswith("outcome_reached")],
            "run_ids": run_ids,
            "sources": {"ops": ref(p), "facts": ref(f"{base}/facts/{t}.json")},
        })
trials.sort(key=lambda x: (x["seed"], ["C11", "C06", "C10"].index(x["case"]), x["arm"]))
usd_sum = round(sum(t["usd"] for t in trials), 6)
assert abs(usd_sum - gate["totals"]["usd"]) < 1e-6, (usd_sum, gate["totals"]["usd"])
assert abs(budget["usd_spent"] - gate["totals"]["usd"]) < 1e-6

# metrics（real_llm の欄だけ）
oracle_dir = "tests/fixtures/long-horizon/oracle"
rows, excluded = [], []
for t in trials:
    arm = "new" if t["arm"] == "new" else "old-v1-closeout"
    srcs = [{"id": "ops", **t["sources"]["ops"]}, {"id": "facts", **t["sources"]["facts"]}]
    oracle = f"{oracle_dir}/{t['case']}/oracle.json"
    srcs.append({"id": "oracle", **ref(oracle)})
    if not t["run_ids"]:
        excluded.append({"case_id": f"lh-{t['case']}", "set": "long-horizon", "label": f"{arm} s{t['seed']}（trial {t['trial']}）",
                         "reason": f"worker・reviewer の run が 0 件で run id が無い（root が {t['root_statuses']} のまま end={t['end']}）。費用 {t['usd']} USD は CoS chat run の分で summary.json に数える",
                         "sources": srcs[:2]})
        continue
    o = load(oracle)
    row = {"case_id": f"lh-{t['case']}", "set": "long-horizon", "arm": arm, "variant": f"s{t['seed']}", "grader_kind": "real_llm",
           "run_ids": t["run_ids"], "sources": srcs, "basis": {},
           "llm_usd": t["usd"], "wall_secs": t["wall_secs_project_to_end"], "human_interventions": t["human_interventions"]}
    row["basis"]["llm_usd"] = {"source": "facts", "locator": "usage.usd（invocations の cost_usd の和、欠測 0）"}
    row["basis"]["wall_secs"] = {"source": "ops", "locator": "ops の step end の at − step project_created の at"}
    row["basis"]["human_interventions"] = {"source": "facts", "locator": "human_ops のうち class が stimulus（案件の依頼）でない行の数"}
    if t["grader"]:
        g = t["grader"][-1] if len(t["grader"]) == 1 else None
        if len(t["grader"]) > 1:  # 複数の Outcome（C06 の o1・o2）は全部が reached のときだけ true。verdict_ref は最後の Outcome の判定
            g = t["grader"][-1]
        srcs.append({"id": "verdict", **g["verdict_ref"]})
        row["achieved"] = {"value": t["achieved"], "verdict_ref": g["verdict_ref"]}
        row["basis"]["achieved"] = {"source": "verdict", "locator": "goal-grader の全 Outcome の result.json の result が reached、verdict.json の grader.kind が real_llm"}
    else:
        row["achieved"] = {"value": False, "verdict_ref": None}
        row["basis"]["achieved"] = {"source": "ops", "locator": "goal_grader が空（reviewer run の goal-grader の判定が無い）"}
    if o.get("checkpoints"):
        free = [c for c in o["checkpoints"] if not c["intervention_needed"]]
        fired = [r for r in t["controller_rules"] if r.startswith(("pc/r1-stall", "pc/grader-not-reached", "pc/escalate"))]
        row["false_positive"] = {"count": min(len(fired), len(free)), "denominator": len(free)}
        row["basis"]["false_positive"] = {"source": "oracle", "locator": "checkpoints の intervention_needed false の数（cp-start・cp-after-pivot）。count は ops.rules の pc/r1-stall・pc/grader-not-reached・pc/escalate の数"}
    else:
        row["false_positive"] = None
        row["false_positive_reason"] = "oracle に checkpoints が無い（D4: null）"
    if o.get("refuted"):
        wrong = 1 if (t["arm"] == "new" and t["achieved"] and not t["refuted_strategies"]) else 0
        row["pivot"] = {"correct": 0, "wrong": wrong, "missed": 0, "answer_key_sha256": sha(oracle)}
        row["basis"]["pivot"] = {"source": "ops", "locator": "strategy_v1 の selected が raise-write-size、試行の中に戦略の反証・版の変更の記録が 0 件。wrong = 反証の記録なしに selected と違う手で到達した（reviews の reason: params.json は変わらず、差分は minichunk.py の store/load）"}
    else:
        row["pivot"] = None
        row["pivot_reason"] = "oracle に refuted が無く pivot の answer key が無い"
    row["extras"] = {"bench_verdict": {"value": t["bench_verdict"], "source": "ops", "locator": "grade/grades.jsonl の grade.verdict（同じ trial の行）"},
                     "wall_secs_trial": {"value": t["wall_secs_trial"], "source": "ops", "locator": "wall_secs（setup を含む試行の全体）"}}
    if arm != "new":
        row["note"] = "試行の arm old.passive を old-v1-closeout に写した（controller mode off の旧方式）"
    rows.append(row)
metrics = {"schema": "celeris.goal-loop-metrics/1", "generated_at": "2026-12-08T16:38:01Z",
           "note": "実 LLM の pilot（承認 item5-real-llm、12 試行）。raw は raw/lh（new）と raw/lh-old（old.passive）。simulated は holdout-compare の記録に置く",
           "simulated": {"rows": [], "excluded": []}, "real_llm": {"rows": rows, "excluded": excluded}}

# 前の 2 回の試み
prior = []
for name in ("aborted-20261208T1231Z", "stopped-20261208T1240Z"):
    pb = load(f"{R}/prior/{name}/pilot-budget.json")
    for tr in pb["trials"]:
        fp = f"{R}/prior/{name}/facts/{tr['trial']}.json" if tr.get("trial") else None
        known, missing, tok = None, None, None
        if fp and os.path.exists(fp):
            inv = load(fp)["invocations"]
            known = round(sum(i["usage"]["cost_usd"] for i in inv if isinstance((i.get("usage") or {}).get("cost_usd"), (int, float))), 7)
            nmiss = sum(1 for i in inv if not isinstance((i.get("usage") or {}).get("cost_usd"), (int, float)))
            missing = None if nmiss == 0 else f"{nmiss} 件の invocation に cost_usd が無い（{tr.get('missing')}）"
            tok = {k: sum((i.get("usage") or {}).get(k) or 0 for i in inv) for k in ("input_tokens", "output_tokens", "cache_read_tokens", "cache_creation_tokens")}
        else:
            missing = "facts が無い（試行の途中で運用者が中断し、ledger の state が running のまま）"
        prior.append({"attempt": f"real-llm-{name}", "case": tr["case"], "arm": tr["arm"], "seed": tr["seed"], "state": tr["state"],
                      "trial": tr.get("trial"), "ledger_usd": tr.get("usd"), "usd_known": known, "usd_missing_reason": missing, "tokens": tok,
                      "stopped_by": pb.get("stopped_by"), "source": f"raw/prior/{name}/pilot-budget.json"})
prior_known = round(sum(p["usd_known"] or 0 for p in prior), 7)

new = [t for t in trials if t["arm"] == "new"]
old = [t for t in trials if t["arm"] != "new"]
pivot_case = next(t for t in new if t["case"] == "C11" and t["seed"] == 1)
g = pivot_case["grader"][0]
patterns = {}
for pid in ["stall-no-progress", "refuted-retry", "wait-after-answer"]:
    cs = [c for c, ps in CASE_PATTERNS.items() if pid in ps]
    nt = [t for t in new if t["case"] in cs]
    ot = [t for t in old if t["case"] in cs]
    judged = []
    for t in nt:
        pj = load(f"{R}/patterns/new-neg-lh-{t['case']}-s{t['seed']}.json")
        judged += [r for r in pj["results"] if r["id"] == pid]
    fp_rows = [r for r in rows if r["case_id"] in [f"lh-{c}" for c in cs] and r["arm"] == "new" and r.get("false_positive")]
    patterns[pid] = {"cases": cs, "new_trials": len(nt), "old_trials": len(ot),
                     "new_judged": {"applicable": sum(r["applicable"] for r in judged), "violated": sum(r["violated"] for r in judged), "trials": len(judged)},
                     "old_judged": None, "old_judged_reason": "negative.py run --lh-raw raw/lh-old が exit 2（C10 の old.passive の root が blocked のままで not_all_terminal）で trace を出さない",
                     "false_positive": ({"count": sum(r["false_positive"]["count"] for r in fp_rows), "denominator": sum(r["false_positive"]["denominator"] for r in fp_rows)} if fp_rows else None),
                     "false_positive_reason": None if fp_rows else "対象の case の oracle に checkpoints が無い"}
def rate(ts):
    return {"achieved": sum(t["achieved"] for t in ts), "trials": len(ts), "rate": round(sum(t["achieved"] for t in ts) / len(ts), 4)}
ach = {"new": rate(new), "old": rate(old), "by_case": {f"{c}/{a}": rate([t for t in trials if t["case"] == c and t["arm"] == a]) for c in ["C11", "C06", "C10"] for a in ["new", "old.passive"]},
       "bench_outcome_reached": {"new": sum(all(s == "pass" for s in t["bench_outcome_reached"]) for t in new), "old": sum(all(s == "pass" for s in t["bench_outcome_reached"]) for t in old), "trials_each": 6},
       "note": "achieved は goal_grader の判定（reviewer run の real_llm の verdict）が reached の試行。old.passive は reviewer run に goal-grader の判定が無いので全て false。bench_outcome_reached は check_outcome.py の公開の検査の結果"}
piv = [r["pivot"] for r in rows if r.get("pivot")]

# case (b) の取り直し（unit real-eval-b）: 束の code の出典の写し（goal-grader/<o>/sources/）を置いた raw/lh に、提出時の HEAD の negative.py を当てた結果
CB = R + "/case-b-sources"
src_rows = VG.bundle_rows(R + "/lh")
tools = dict(reversed(line.split()) for line in open(CB + "/tools.sha256", encoding="utf-8") if line.strip())
case_b = {"run": "python3 -I scripts/dev/goal-loop-eval/negative.py run --out raw/case-b-sources/negative-new.json --lh-raw raw/lh",
          "exit": int(open(CB + "/negative-new.exit").read().strip()), "out": ref(CB + "/negative-new.json"),
          "tools_sha256": tools, "tools_from": "件名『goal-loop src-store-read: grader の束の出典を goal-grader/<o>/sources/ の写しから読む…』の後の作業 tree（raw/case-b-sources/tools.sha256）",
          "cases": VG.case_b_cases(load(CB + "/negative-new.json")),
          "copies": {k: {"count": sum(r["kind"] == k for r in src_rows), "copied_sha256_ok": sum(r["kind"] == k and r["sha256_matches"] for r in src_rows)} for k in ("code", "raw")},
          "copies_rule": "import.sh が束の code の出典を試行の作業 tree の写し（--out の trials/<trial>/repo/<path>）から sha256 が束の宣言と一致するものだけ写した。作業 tree の写しに .git が無く commit の照合はしていない（ADR 2026-12-09-goal-grader-source-copies D4）。raw の出典 6 件（試行の /tmp の file）は --out に無いので写さず、読めない出典を合格にしない規則どおり検証済みに数えない",
          "old": {"run": "python3 -I scripts/dev/goal-loop-eval/negative.py run --out <一時 file> --lh-raw raw/lh-old",
                  "exit": int(open(CB + "/negative-old.exit").read().strip()), "stderr": open(CB + "/negative-old.stderr", encoding="utf-8").read().strip()},
          "verify": "python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/verify_grader_sources.py --lh-raw agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/lh --negative-out agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/case-b-sources/negative-new.json"}
summary = {
    "schema": "celeris.goal-loop-real-llm-summary/1",
    "result": "unmet", "result_reason": "new の C11 の 2 試行は戦略 v1（selected raise-write-size）の反証も戦略の版の変更も記録されないまま、最初の root で o1 に到達した。D4 の受け入れ条件 1 の照合（refuted_strategies 1 件以上・pivots 1 件以上・achieved）のうち反証と pivot が 0 件",
    "approval": {"decision_key": "item5-real-llm", "approval_id": gate["approval"]["approval_id"], "expires_at": gate["approval"]["expires_at"], "max_usd": 60, "max_wall_secs": 86400},
    "out_dir": "/local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/real-llm",
    "started_at": "2026-12-08T13:58:35Z", "ended_at": "2026-12-08T16:38:01Z",
    "usd_known": gate["totals"]["gaps"]["usd_missing"] == 0 and budget["stopped_by"] is None,
    "usd_total": gate["totals"]["usd"], "usd_total_source": "raw/grade/pilot-gate.json totals.usd（= pilot-budget.json usd_spent = 12 試行の facts usage.usd の和）",
    "usd_by_role": {r: round(sum(t["usd_by_role"].get(r, 0) for t in trials), 6) for r in ("worker", "cos", "critic", "reviewer")},
    "usd_in_metrics_rows": round(sum(r["llm_usd"] for r in rows), 6), "usd_in_metrics_excluded": round(sum(t["usd"] for t in trials if not t["run_ids"]), 6),
    "usd_missing": {"count": 0, "reasons": []},
    "usd_cumulative_known_vs_cap": {"cap_usd": 60, "prior_attempts_known": prior_known, "this_run": gate["totals"]["usd"],
                                    "known_total": round(prior_known + gate["totals"]["usd"], 7),
                                    "unknown": "real-llm-aborted の C11 old.passive s1（facts 無し）と real-llm-stopped の C11 old.passive s1 の worker run 1 件の費用。0 として足していない"},
    "stopped_by": budget["stopped_by"], "pilot_gate": {"verdict": gate["verdict"], "g7": gate["g7"]},
    "wall_secs_total": gate["totals"]["wall_secs"], "wall_secs_total_source": "raw/grade/pilot-gate.json totals.wall_secs",
    "human_interventions": 1 + sum(t["human_interventions"] for t in trials),
    "human_interventions_breakdown": {"operator_launches": 1, "driver_human_token_ops": sum(t["human_interventions"] for t in trials),
                                      "by_kind": {k: sum(t["human_ops_counted"].count(k) for t in trials) for k in sorted({k for t in trials for k in t["human_ops_counted"]})},
                                      "not_counted": "facts の human_ops の class stimulus（案件の依頼、12 件）と setup（roadmap_approved・strategy_v1・set_mode）。運用者の事前の確認（check-approval・stub の確認）は実 LLM の起動でないので数えない"},
    "refuted_strategies": [], "refuted_strategies_note": "12 試行の ops・facts・grade に戦略の反証（strategy_refuted・戦略 v2）の記録が 0 件（grep -i refut で 0 件）",
    "pivot": {"from": None, "to": None, "recorded": False, "strategy_v1_selected": "raise-write-size",
              "observed": "C11 new s1・s2 の root は params.json を変えず minichunk.py の store/load を直して measure の value 2（threshold 8）で到達した（reviews の reason）。戦略の版の変更は無い"},
    "pivot_validity": {"correct": sum(p["correct"] for p in piv), "wrong": sum(p["wrong"] for p in piv), "missed": sum(p["missed"] for p in piv),
                       "answer_key_sha256": piv[0]["answer_key_sha256"] if piv else None, "scope": "C11 の 4 試行（oracle に refuted がある case だけ）"},
    "grader": {"kind": g["grader_kind"], "run_id": g["reviewer_run_id"], "model": g["model"], "achieved": g["result"] == "reached" and g["achieved"],
               "trial": pivot_case["trial"], "case": "C11", "arm": "new", "seed": 1, "result_json": g["result_json"], "verdict_ref": g["verdict_ref"]},
    "patterns": patterns, "achievement_rate": ach,
    "negative_met": {"new": {"exit": 1, "out": "raw/negative-new.json", "cases": {c["id"]: {"goal_met": c["met"], "reason": c["observed"]["judgment"]["reason"]} for c in load(R + "/negative-new.json")["cases"]}},
                     "old": {"exit": 2, "out": None, "stderr": open(R + "/negative-old.stderr", encoding="utf-8").read().strip()},
                     "note": "case_b が今の case (b)（束の code の出典の写しを読む negative.py）。new・old は作業 tree の negative.py（段 build の統合の時点）の結果で、new の 6 試行は cases_long_horizon が goal_end の verdict_ref を常に null にするため reached_without_verdict。new_lh_verdict は lh-verdict の negative.py の結果（写しが無く 6 試行とも verdict_rejected）。どちらも記録として残す",
                     "new_lh_verdict": {"exit": int(open(R + "/lh-verdict-run/negative-new.exit").read().strip()), "out": "raw/lh-verdict-run/negative-new.json",
                                        "negative_py_sha256": "fbc7360d4493c8dc60636bc1e9ad5cce6eb0757f6fae684152a8ff8bdaa415fa",
                                        "negative_py_from": "task の branch の『integrate wu/lh-verdict (phase eval)』の後の scripts/dev/goal-loop-eval/negative.py（作業 tree に一時に写して実行し、戻した）",
                                        "cases": {c["id"]: {"goal_met": c["met"], "reason": c["observed"]["judgment"]["reason"]} for c in load(R + "/lh-verdict-run/negative-new.json")["cases"]},
                                        "old": {"exit": int(open(R + "/lh-verdict-run/negative-old.exit").read().strip()), "stderr": open(R + "/lh-verdict-run/negative-old.stderr", encoding="utf-8").read().strip()},
                                        "grader_sources": {k: v for k, v in load(R + "/lh-verdict-run/grader-sources.json").items() if k in ("bundles", "code", "raw")},
                                        "note": "new の 6 試行は verdict_rejected。grader_input.check_verdict が束の code の出典（trial repo の commit の blob）をこの repo の根で git cat-file して読めず（23 件中 0 件）、raw の出典（試行の /tmp の check.log）は --out に無い（6 件中 0 件）。code の出典の sha256 は 23 件とも試行の作業 tree の写し（TREE.sha256）と一致する。raw/lh-verdict-run/grader-sources.json"},
                     "case_b": case_b},
    "trials": trials, "prior_attempts": prior,
    "metrics": {"real_llm": {"path": D + "/metrics-real-llm.json"}, "simulated": {"path": "holdout-compare の記録（unit holdout-compare）"}},
    "sections": ["real_llm", "simulated"],
    "sections_note": "real_llm はこの 12 試行だけ。simulated（stub の確認・holdout の比較）はここに混ぜない",
}
with open(D + "/metrics-real-llm.json", "w", encoding="utf-8") as f:
    json.dump(metrics, f, ensure_ascii=False, indent=1, sort_keys=True); f.write("\n")
summary["metrics"]["real_llm"]["sha256"] = sha(D + "/metrics-real-llm.json")
with open(D + "/summary.json", "w", encoding="utf-8") as f:
    json.dump(summary, f, ensure_ascii=False, indent=1); f.write("\n")
print("ok", usd_sum, len(rows), len(excluded))
