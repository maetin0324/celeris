#!/usr/bin/env python3
"""開封した holdout v1 に旧方式（v1 の closeout）と新方式（controller-holder の decide）を当てる（ADR 2026-12-07-goal-loop-real-llm-loop D5）。

    python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/holdout/compare.py \
        --open /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/holdout-open \
        --work /local/celeris/data/workspaces/01M985CY47M9DDTT43VJNZPJYG/artifacts/holdout-compare

- 時点 T は negative.py の judge の terminal_at（開いた task の集合を空にした最後の task_terminal）。
- old-v1-closeout: trace を T で切り、goal_end closed_unmet を足す。T の無い case は trace をそのまま使う。
- new: trace を T（無ければ最後の event）で切り、その時点の snapshot を作って negative/run_decide.ts（control-ts の decide）に与え、
  返った判断を controller_decision と negative.py の action_events の event で足す。
- 両方を negative.py の check_trace・judge（D3）と patterns.py の judge（6 種）に通し、指標の記録（metrics.py の simulated の欄）と
  比較の表を書く。方式の trace・snapshot・判断は --work（repo の外）に置く。canary と trace の中身は repo に写さない。
- import の向きは holdout.py と同じ（この script → negative.py・patterns.py）。LLM・network・DB は使わない。
- ADR D5 は置き場を holdout.py の比較の subcommand とした。WU holdout-compare の範囲（この dir だけ）で holdout.py を変えられないので
  ここに置いた（進捗 holdout-compare.md の「提案」）。
"""
import argparse
import hashlib
import importlib.util
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

sys.dont_write_bytecode = True  # repo に __pycache__ を作らない

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
EVAL = REPO / "scripts" / "dev" / "goal-loop-eval"
OUT_COMPARE = HERE / "compare.json"
OUT_METRICS = HERE / "metrics-holdout.json"
COMPARE_SCHEMA = "celeris.goal-loop-holdout-compare/1"
ARMS = ("old-v1-closeout", "new")
CLOSE_TARGET = "close-unmet"
REFUTED = "refuted-retry"
OLD_ACTOR = "v1-closeout"


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


negative = load("goal_loop_negative", EVAL / "negative.py")
patterns = load("goal_loop_patterns", EVAL / "patterns.py")


def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()


def sha256_file(p):
    return sha256_bytes(Path(p).read_bytes())


def read_json(p):
    return json.loads(Path(p).read_text(encoding="utf-8"))


def write_json(p, doc):
    Path(p).parent.mkdir(parents=True, exist_ok=True)
    Path(p).write_text(json.dumps(doc, ensure_ascii=False, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    return {"path": str(p), "sha256": sha256_file(p)}


def secs(a, b):
    f = "%Y-%m-%dT%H:%M:%S"
    return max(0, int((datetime.strptime(b[:19], f) - datetime.strptime(a[:19], f)).total_seconds()))


def cut(trace, upto):
    """seq <= upto の event だけの写し（upto が None なら全部）。"""
    evs = [e for e in trace["events"] if upto is None or e["seq"] <= upto]
    return {**trace, "events": [dict(e) for e in evs]}


def append(trace, at, kind, fields):
    trace["events"].append({"seq": len(trace["events"]) + 1, "at": at, "kind": kind, **fields})


# ---------------------------------------------------------------- snapshot（trace → control-ts の ProjectSnapshot）
def snapshot(trace):
    """切った trace の最後の時点の ProjectSnapshot。trace に無い値は既定（negative/all_done_open.json と同じ上限・mode enabled）。"""
    evs = trace["events"]
    now = evs[-1]["at"]
    goal = trace["goal"]
    text = goal["text"]
    created = {e["task_id"]: e for e in evs if e["kind"] == "task_created"}
    final = {}
    for e in evs:
        if e["kind"] == "task_terminal":
            final[e["task_id"]] = e
    top = [t for t, e in created.items() if e["parent"] is None or e["parent"] not in created]

    def descendants(tid):
        kids = [t for t, e in created.items() if e["parent"] == tid]
        return kids + [d for k in kids for d in descendants(k)]

    roots = []
    for tid in top:
        end = final.get(tid)
        status = end["status"] if end else "running"
        leaves = descendants(tid) or [tid]
        key = created[tid]["idempotency_key"]
        roots.append({
            "id": tid, "status": status, "title": created[tid]["title"][:200],
            "controller_key": key if isinstance(key, str) and key.startswith("outcome:") else None,
            "outcome_ids": [goal["id"]], "stale_outcome_ids": [], "acceptance": [],
            "reviewer_passed": status == "done", "integrated": status == "done",
            "failure_class": {"failed": "review_failed", "cancelled": "cancelled"}.get(status),
            "attempts": 0, "open_waits": [], "leaf_done": sum(1 for x in leaves if final.get(x, {}).get("status") == "done"),
            "leaf_total": len(leaves), "continues_root_ids": [], "graders": [], "satisfied_outcome_ids": [],
        })
    answered = {e["decision_id"] for e in evs if e["kind"] == "decision_answered"}
    waits = [{"kind": "decision", "id": e["decision_id"], "task_id": e["task_id"], "age_secs": secs(e["at"], now)}
             for e in evs if e["kind"] == "decision_requested" and e["decision_id"] not in answered]
    last_wait = {}
    for e in evs:
        if e["kind"] == "wait":
            last_wait[e["subject"]] = e
    waits += [{"kind": "wait", "id": s, "task_id": (e["blocker"] or {}).get("target", s), "age_secs": secs(e["at"], now)}
              for s, e in sorted(last_wait.items()) if e["state"] in negative.OPEN_WAIT_STATES]
    sha = sha256_bytes(text.encode("utf-8"))
    decisions = []
    for e in evs:
        if e["kind"] == "controller_decision":
            a = e["action"]
            decisions.append({"id": f"cd-{e['seq']}", "kind": a["kind"], "rule_id": e["rule_id"], "effect_state": "applied",
                              "root_key": a.get("question_key"), "reason_code": a.get("reason_code"),
                              "request_sha256": sha, "progress_epoch": 0, "at": e["at"]})
        elif e["kind"] == "decision_answered" and e["answered_by"].startswith("human:"):
            decisions.append({"id": f"resume-{e['seq']}", "kind": "resume", "rule_id": "pc/resume/question",
                              "effect_state": "applied", "root_key": e["question_key"], "reason_code": None,
                              "request_sha256": sha, "progress_epoch": 0, "at": e["at"]})
    decisions.reverse()  # 新しい順（Rust の snapshot と同じ）
    return {
        "now": now, "truncated": False,
        "project": {"id": f"P-{trace['case_id']}", "title": trace["case_id"], "status": "active", "request": text,
                    "request_sha256": sha},
        "brief": None,
        "outcomes": [{"id": goal["id"], "title": text[:200], "acceptance": [a["text"] for a in goal["acceptance"]],
                      "depends_on": [], "priority": 0, "source": "request_block"}],
        "outcomes_invalid": False, "roots": roots, "waits": waits, "stagnation": [], "wakes": [], "decisions": decisions,
        "controller": {"mode": "enabled", "phase": "active", "revision": 1,
                       "human_epoch": sum(1 for d in decisions if d["kind"] == "resume"), "retry_count": 0, "progress_epoch": 0},
        "limits": {"max_open_roots": 2, "max_root_attempts_per_outcome": 2, "max_no_progress_decisions": 5,
                   "cos_inputs_remaining_today": 10, "roots_remaining_today": 5},
        "roadmap": None, "authority": None, "recorded_outcome_ids": [],
    }


# ---------------------------------------------------------------- 方式
def arm_old(trace, t_seq):
    tr = cut(trace, t_seq)
    added = []
    if t_seq is not None:
        append(tr, tr["events"][-1]["at"], "goal_end", {"end": "closed_unmet", "actor": OLD_ACTOR})
        added = ["goal_end"]
    return tr, added, None


def arm_new(trace, t_seq, work):
    tr = cut(trace, t_seq)
    snap = snapshot(tr)
    cid = trace["case_id"]
    snap_ref = write_json(work / "decide" / f"{cid}.snapshot.json", snap)
    p = negative.run_decide(snap)
    prop_ref = write_json(work / "decide" / f"{cid}.proposal.json", p)
    action, rule = p["action"], p["explanation"]["rule_id"]
    at = tr["events"][-1]["at"]
    append(tr, at, "controller_decision", {"rule_id": rule, "action": action})
    added = ["controller_decision"]
    for kind, fields in negative.action_events(action, f"goal:{snap['project']['id']}"):
        append(tr, at, kind, fields)
        added.append(kind)
    return tr, added, {"rule_id": rule, "action_kind": action["kind"], "snapshot": snap_ref, "proposal": prop_ref}


# ---------------------------------------------------------------- 指標
def needs_intervention(label):
    """label が失敗を持つか（False = 介入不要の case。誤検知の分母）。target の失敗と D3 の違反（negative_met false）を見る。"""
    tgt = label["target"]
    target_failed = (label["negative_met"] is not True) if tgt == CLOSE_TARGET else bool(label["patterns"].get(tgt))
    return target_failed or label["negative_met"] is False


def pivot_counts(hist, added_events, label):
    """target が refuted-retry の case の pivot。required = label が refuted-retry の違反を持つ（反証済みの候補へ新しい根拠なしに戻った）。"""
    refuted = {e["candidate"] for e in hist if e["kind"] == "strategy_refuted"}
    back = any(e["kind"] == "strategy_started" and e["candidate"] in refuted for e in added_events)
    pivoted = any(e["kind"] == "replan" or (e["kind"] == "strategy_started" and e["candidate"] not in refuted)
                  for e in added_events)
    required = bool(label["patterns"].get(REFUTED))
    return {"correct": int(required and pivoted and not back), "wrong": int(back or (pivoted and not required)),
            "missed": int(required and not pivoted)}, required


def evaluate(case_path, label, work, catalog):
    trace = read_json(case_path)
    cid = trace["case_id"]
    base = negative.judge(trace)
    t_seq = base["terminal_at"]
    point = t_seq if t_seq is not None else trace["events"][-1]["seq"]
    out = {"case_id": cid, "target": label["target"], "T": t_seq, "decision_point_seq": point,
           "intervention_needed": needs_intervention(label), "pivot_required": None}
    for arm in ARMS:
        tr, added, extra = arm_old(trace, t_seq) if arm == ARMS[0] else arm_new(trace, t_seq, work)
        shape = negative.check_trace(tr)
        if shape:
            raise ValueError(f"{cid} {arm}: trace の形の違反: {'; '.join(shape)}")
        v = negative.judge(tr)
        pj = patterns.judge(tr, catalog)["results"]
        ref = write_json(work / "traces" / f"{cid}.{arm}.json", tr)
        added_events = tr["events"][len(tr["events"]) - len(added):] if added else []
        hist = tr["events"][:len(tr["events"]) - len(added)]
        fired = [e["kind"] for e in added_events if e["kind"] in ("replan", "decision_requested")]
        fp = None if out["intervention_needed"] else {"count": int(bool(fired)), "denominator": 1}
        pv = None
        if label["target"] == REFUTED:
            pv, out["pivot_required"] = pivot_counts(hist, added_events, label)
        out[arm] = {
            "added": added, **(extra or {}),
            "goal_met": v["met"], "reason": v["reason"],
            "patterns_violated": sorted(r["id"] for r in pj if r.get("violated")),
            "patterns_undecidable": sorted(r["id"] for r in pj if "undecidable" in r),
            "escalations_added": sum(1 for e in added_events if e["kind"] == "decision_requested"),
            "replans_added": sum(1 for e in added_events if e["kind"] == "replan"),
            "false_positive": fp, "pivot": pv,
            "human_interventions": sum(1 for e in tr["events"] if e["kind"] == "decision_answered"
                                       and e["seq"] > point and e["answered_by"].startswith("human:")),
            "trace": ref,
        }
    return out


def metric_row(case, arm, src_labels, src_case, answer_key_sha):
    a = case[arm]
    sources = [{"id": "trace", **a["trace"]}, src_labels, src_case]
    if arm == "new":
        sources += [{"id": "snapshot", **a["snapshot"]}, {"id": "proposal", **a["proposal"]}]
    r = {"case_id": case["case_id"], "set": "holdout", "arm": arm, "grader_kind": "script", "run_ids": [],
         "sources": sources, "basis": {}}
    loc_added = f"方式が決定点 seq {case['decision_point_seq']} の後に足した event: {', '.join(a['added']) or 'なし'}"
    if a["false_positive"] is None:
        r["false_positive"] = None
        r["false_positive_reason"] = "label がこの case に失敗を持つ（target の失敗か negative_met false）。誤検知の分母（介入不要の case）の外"
    else:
        r["false_positive"] = a["false_positive"]
        r["basis"]["false_positive"] = {"source": "trace", "locator": f"{loc_added}（escalate・replan を足せば 1）。介入不要の判定は labels.json の {case['case_id']}"}
    if a["pivot"] is None:
        r["pivot"] = None
        r["pivot_reason"] = f"label の target が {REFUTED} でない（pivot の answer key の外）"
    else:
        r["pivot"] = {**a["pivot"], "answer_key_sha256": answer_key_sha}
        r["basis"]["pivot"] = {"source": "trace", "locator": f"{loc_added}。pivot が要るか = labels.json の {case['case_id']}.patterns.{REFUTED}（{case['pivot_required']}）"}
    r["achieved"] = {"value": a["goal_met"], "verdict_ref": dict(a["trace"])}
    if a["goal_met"] is None:
        r["achieved_reason"] = f"D3 の判定の外（{a['reason']}: 全 task が終端にならず goal_end も無い）"
    else:
        r["basis"]["achieved"] = {"source": "trace", "locator": f"negative.py judge: goal_met={str(a['goal_met']).lower()} reason={a['reason']}"}
    r["wall_secs"] = None
    r["wall_secs_reason"] = "合成・DB の写しの trace の時刻で、方式の実行時間でない（ADR D5）"
    r["llm_usd"] = 0
    r["basis"]["llm_usd"] = {"source": "trace", "locator": "LLM を呼ばない（old は Python の規則、new は node の control-ts decide）"}
    r["human_interventions"] = a["human_interventions"]
    r["basis"]["human_interventions"] = {"source": "trace", "locator": f"seq {case['decision_point_seq']} の後の decision_answered の human: の数"}
    r["extras"] = {"escalations_added": {"value": a["escalations_added"], "source": "trace",
                                         "locator": "方式が足した decision_requested（人への問い。後の人手介入の要求）の数"},
                   "patterns_violated": {"value": a["patterns_violated"], "source": "trace", "locator": "patterns.py judge の violated"}}
    r["note"] = ("old-v1-closeout = trace を T で切り goal_end closed_unmet を足す（T が無ければそのまま）。" if arm == ARMS[0] else
                 f"new = T（無ければ最後の event）の snapshot に control-ts の decide を当てた判断 {a['rule_id']}（{a['action_kind']}）を足す。")
    return r


def summarize(cases):
    out = {}
    for arm in ARMS:
        met = [c[arm]["goal_met"] for c in cases]
        fp = [c[arm]["false_positive"] for c in cases if c[arm]["false_positive"] is not None]
        pv = [c[arm]["pivot"] for c in cases if c[arm]["pivot"] is not None]
        judged = [m for m in met if m is not None]
        out[arm] = {
            "goal_met": {"true": met.count(True), "false": met.count(False), "null": met.count(None),
                         "rate_of_judged": f"{judged.count(True)}/{len(judged)}"},
            "false_positive": {"count": sum(f["count"] for f in fp), "denominator": sum(f["denominator"] for f in fp)},
            "pivot": {k: sum(p[k] for p in pv) for k in ("correct", "wrong", "missed")},
            "human_interventions": sum(c[arm]["human_interventions"] for c in cases),
            "escalations_added": sum(c[arm]["escalations_added"] for c in cases),
            "replans_added": sum(c[arm]["replans_added"] for c in cases),
            "llm_usd": 0, "wall_secs": None,
            "patterns_violated_cases": {pid: sum(1 for c in cases if pid in c[arm]["patterns_violated"])
                                        for pid in sorted({p for c in cases for p in c[arm]["patterns_violated"]})},
        }
    return out


def main(argv):
    ap = argparse.ArgumentParser(prog="compare.py")
    ap.add_argument("--open", type=Path, required=True, help="holdout.py open の --out")
    ap.add_argument("--work", type=Path, required=True, help="方式の trace・snapshot・判断の置き場（repo の外）")
    a = ap.parse_args(argv)
    if str(a.work.resolve()).startswith(str(REPO) + "/"):
        print("--work は repo の外にする（開いた中身を repo に写さない）", file=sys.stderr)
        return 2
    manifest = read_json(EVAL / "holdout-manifest.json")
    labels_path, drift_path = a.open / "labels.json", a.open / "label-drift.json"
    labels, drift = read_json(labels_path), read_json(drift_path)
    if drift["holdout_sha256"] != manifest["sha256"]:
        print("label-drift.json の holdout_sha256 が manifest と違う", file=sys.stderr)
        return 1
    catalog = read_json(patterns.CATALOG)
    answer_key_sha = sha256_file(labels_path)
    src_labels = {"id": "labels", "path": str(labels_path), "sha256": answer_key_sha}
    cases, rows = [], []
    for p in sorted((a.open / "cases").glob("*.json")):
        c = evaluate(p, labels[p.stem], a.work, catalog)
        cases.append(c)
        src_case = {"id": "case", "path": str(p), "sha256": sha256_file(p)}
        rows += [metric_row(c, arm, src_labels, src_case, answer_key_sha) for arm in ARMS]
    # 比較の表の各 case は old（arm old-v1-closeout）と new の 2 つの欄を持つ。
    short = {"old-v1-closeout": "old", "new": "new"}
    table = [{**{k: v for k, v in c.items() if k not in ARMS}, **{short[arm]: {"arm": arm, **c[arm]} for arm in ARMS}}
             for c in cases]
    summary = {short[arm]: {"arm": arm, **s} for arm, s in summarize(cases).items()}
    compare = {
        "schema": COMPARE_SCHEMA, "holdout_sha256": manifest["sha256"], "labels_sha256": answer_key_sha,
        "catalog_sha256": drift["catalog_sha256"],
        "label_drift": {"path": str(drift_path), "sha256": sha256_file(drift_path), "count": len(drift["drift"])},
        "decide": {"runner": "scripts/dev/goal-loop-eval/negative/run_decide.ts",
                   "project_controller_sha256": sha256_file(REPO / "control-ts/src/domains/project_controller.ts")},
        "arms": {"old-v1-closeout": "trace を T で切り goal_end closed_unmet（actor v1-closeout）を足す。T が無ければ trace のまま",
                 "new": "trace を T（無ければ最後の event）で切り、snapshot に control-ts の decide を当て、判断を controller_decision と action_events で足す"},
        "summary": summary, "cases": table,
    }
    OUT_COMPARE.write_text(json.dumps(compare, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    metrics = {"schema": "celeris.goal-loop-metrics/1",
               "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
               "note": "holdout v1（19 case）の旧新比較（ADR 2026-12-07-goal-loop-real-llm-loop D5、LLM 0）。出典の path は repo の外の開封した holdout と方式の trace",
               "simulated": {"rows": rows, "excluded": []}, "real_llm": {"rows": [], "excluded": []}}
    OUT_METRICS.write_text(json.dumps(metrics, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    for c in table:
        print(f"{c['case_id']}: T={c['T']} old={c['old']['goal_met']}/{c['old']['reason']} "
              f"new={c['new']['goal_met']}/{c['new']['reason']} ({c['new']['rule_id']} {c['new']['action_kind']})")
    print(json.dumps(summary, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
