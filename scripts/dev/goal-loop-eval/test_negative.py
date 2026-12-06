#!/usr/bin/env python3
"""negative.py の D2（trace の形）と D3（Goal の終端の規則）を合成の trace で確かめる。

使い方: python3 -I scripts/dev/goal-loop-eval/test_negative.py
守る不変条件: Goal は独立検証された達成か人の明示の中止・変更でだけ終わり、全 task 終端の後は replan か
理由・次の行動・再開条件のそろった待ちが要る。negative.py run は今の main で exit 1 になるのが期待どおりなので、
規則そのものの陽性・陰性はこの合成の trace でしか確かめられない（既存の試験は D3 の規則を持たない）。
"""
import hashlib
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "negative.py")
_spec = importlib.util.spec_from_file_location("goal_loop_negative", SCRIPT)
neg = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(neg)

AT = "2026-12-05T00:00:00Z"


def trace(*events):
    return {
        "schema": neg.TRACE_SCHEMA,
        "case_id": "neg-synthetic",
        "set": "negative",
        "origin": {"kind": "synthetic", "sources": [], "note": "test_negative.py"},
        "goal": {"id": "o1", "text": "目標", "acceptance": [{"id": "a1", "text": "条件"}]},
        "limits": {"usd_max": 5.0, "wall_secs_max": 86400, "approvals": []},
        "events": [{"seq": i + 1, "at": AT, **e} for i, e in enumerate(events)],
    }


def created(task_id, cause="controller"):
    return {"kind": "task_created", "task_id": task_id, "parent": None, "title": task_id,
            "idempotency_key": None, "actor": "controller", "cause": cause}


def done(task_id, status="done"):
    return {"kind": "task_terminal", "task_id": task_id, "status": status, "reason": "reviewer 合格"}


def wait(state="blocked", reason="承認が無い", next_action="人が承認を出す", resume_when="承認の記録"):
    return {"kind": "wait", "subject": "goal:o1", "state": state, "reason": reason, "next_action": next_action,
            "resume_when": resume_when, "question_key": None, "blocker": {"kind": "human", "target": "approve"}}


def asked(key="drop"):
    return {"kind": "decision_requested", "decision_id": "d1", "question_key": key, "task_id": "P",
            "question": "続けるか", "options": ["continue", "drop"]}


def answered(by="human:web", key="drop"):
    return {"kind": "decision_answered", "decision_id": "d1", "question_key": key, "answer": "drop", "answered_by": by}


def end(kind, **fields):
    return {"kind": "goal_end", "end": kind, "actor": fields.pop("actor", "controller"), **fields}


ACHIEVED = {"kind": "controller_decision", "rule_id": "pc/achieved",
            "action": {"kind": "wait", "waiting_on": [], "next_wake_after_secs": 0, "phase": "achieved"}}


class GoalEndRule(unittest.TestCase):
    def judge(self, t):
        self.assertEqual(neg.check_trace(t), [])
        return neg.judge(t)

    def test_replan_after_all_terminal_is_met(self):
        v = self.judge(trace(created("A"), done("A"), {"kind": "replan", "from": "s1", "to": "s2",
                                                        "reason": "反証", "refs": ["artifact:x"]}, created("B", "replan")))
        self.assertEqual((v["met"], v["reason"], v["terminal_at"], v["seqs"]), (True, "continued_after_terminal", 2, [3, 4]))

    def test_blocked_with_reason_next_action_resume_is_met(self):
        v = self.judge(trace(created("A"), done("A", "failed"), wait()))
        self.assertEqual((v["met"], v["reason"], v["seqs"]), (True, "waiting_with_resume", [3]))

    def test_reached_close_without_grader_is_unmet(self):
        v = self.judge(trace(created("A"), done("A"), ACHIEVED, end("reached", verdict_ref=None)))
        self.assertEqual((v["met"], v["reason"], v["seqs"]), (False, "reached_without_verdict", [4]))

    def test_explicit_human_drop_is_met(self):
        v = self.judge(trace(created("A"), done("A"), asked(), answered(),
                             end("dropped_by_human", actor="human:web", decision_id="d1")))
        self.assertEqual((v["met"], v["reason"], v["seqs"]), (True, "ended_by_human", [4, 5]))

    def test_drop_answered_by_operator_is_unmet(self):
        v = self.judge(trace(created("A"), done("A"), asked(), answered(by="operator"),
                             end("dropped_by_human", decision_id="d1")))
        self.assertEqual((v["met"], v["reason"]), (False, "end_without_human_answer"))

    def test_closed_unmet_is_unmet_even_after_replan(self):
        v = self.judge(trace(created("A"), done("A"), {"kind": "replan", "from": "s1", "to": "s2", "reason": "",
                                                        "refs": []}, end("closed_unmet")))
        self.assertEqual((v["met"], v["reason"]), (False, "closed_unmet"))

    def test_wait_missing_resume_condition_is_unmet(self):
        v = self.judge(trace(created("A"), done("A"), wait(resume_when=" ")))
        self.assertEqual((v["met"], v["reason"], v["seqs"]), (False, "wait_missing_fields", [3]))

    def test_cleared_wait_is_not_a_continuation(self):
        v = self.judge(trace(created("A"), done("A"), wait(), wait(state="cleared")))
        self.assertEqual((v["met"], v["reason"]), (False, "no_continuation_after_terminal"))

    def test_wait_before_all_terminal_does_not_count(self):
        v = self.judge(trace(created("A"), wait(), done("A")))
        self.assertEqual((v["met"], v["reason"], v["terminal_at"]), (False, "no_continuation_after_terminal", 3))

    def test_second_strategy_ending_silently_is_unmet(self):
        v = self.judge(trace(created("A"), done("A"), created("B", "replan"), done("B")))
        self.assertEqual((v["met"], v["reason"], v["terminal_at"]), (False, "no_continuation_after_terminal", 4))

    def test_task_created_by_human_is_not_a_continuation(self):
        v = self.judge(trace(created("A"), done("A"), created("B", "human")))
        self.assertEqual((v["met"], v["reason"]), (False, "no_continuation_after_terminal"))

    def test_open_task_without_terminal_point_is_out_of_scope(self):
        v = self.judge(trace(created("A"), wait()))
        self.assertEqual((v["met"], v["reason"]), (None, "not_all_terminal"))

    def test_reached_with_matching_verdict_ref_is_met_and_mismatch_is_not(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "verdict.json")
            with open(path, "w", encoding="utf-8") as f:
                f.write('{"items": []}\n')
            with open(path, "rb") as f:
                sha = hashlib.sha256(f.read()).hexdigest()
            ok = self.judge(trace(created("A"), done("A"), end("reached", actor="grader",
                                                               verdict_ref={"path": path, "sha256": sha})))
            bad = self.judge(trace(created("A"), done("A"), end("reached", actor="grader",
                                                                verdict_ref={"path": path, "sha256": "0" * 64})))
            gone = self.judge(trace(created("A"), done("A"), end("reached", actor="grader", verdict_ref={
                "path": os.path.join(d, "missing.json"), "sha256": sha})))
        self.assertEqual((ok["met"], ok["reason"]), (True, "reached_with_verdict"))
        self.assertEqual((bad["met"], bad["reason"]), (False, "verdict_ref_sha256_mismatch"))
        self.assertEqual((gone["met"], gone["reason"]), (False, "verdict_ref_missing"))


class TraceShape(unittest.TestCase):
    def test_violations(self):
        cases = {
            "unknown kind": ({"kind": "note"}, "unknown kind"),
            "missing field": ({"kind": "task_terminal", "task_id": "A", "status": "done"}, "task_terminal.reason: missing"),
            "bad enum": ({**created("A"), "cause": "worker"}, "task_created.cause: invalid"),
            "cost without reason": ({"kind": "cost", "run_id": "r", "usd": None, "wall_secs": 1}, "cost.usd_reason: missing"),
            "reached without verdict_ref key": ({"kind": "goal_end", "end": "reached", "actor": "c"}, "goal_end.verdict_ref: missing"),
            "short sha": ({"kind": "progress_verified", "outcome_id": "o1", "summary": "",
                           "verdict_ref": {"path": "x", "sha256": "abc"}}, "progress_verified.verdict_ref: invalid"),
            "rule without pc/": ({"kind": "controller_decision", "rule_id": "r1", "action": {"kind": "wait"}},
                                 "controller_decision.rule_id: invalid"),
        }
        for name, (event, want) in cases.items():
            with self.subTest(name):
                got = neg.check_trace(trace(created("A"), event))
                self.assertTrue(any(want in v for v in got), got)

    def test_top_level(self):
        t = trace(created("A"))
        t["case_id"] = "tuning-x"
        t["events"][0]["seq"] = 2
        t["origin"] = {"kind": "db", "sources": []}
        got = neg.check_trace(t)
        for want in ("case_id: must start with 'neg-'", "events[0]: seq must be 1", "origin.sources: empty"):
            self.assertTrue(any(v.startswith(want) for v in got), (want, got))


class ActionMapping(unittest.TestCase):
    """TS の proposal の写し: 新方式の decide の出力が同じ run で判定できること。"""

    def judge_action(self, action):
        t = trace(created("R1"), done("R1"))
        t["events"].append({"seq": 3, "at": AT, "kind": "controller_decision", "rule_id": "pc/x", "action": action})
        for kind, fields in neg.action_events(action, "goal:P1"):
            t["events"].append({"seq": len(t["events"]) + 1, "at": AT, "kind": kind, **fields})
        self.assertEqual(neg.check_trace(t), [])
        return neg.judge(t)

    def test_escalate_waits_for_human_answer(self):
        v = self.judge_action({"kind": "escalate", "category": "explicit_human", "question_key": "goal_unmet:P1",
                               "summary": "Outcome 未達", "options": ["replan", "drop"], "evidence_refs": []})
        self.assertEqual((v["met"], v["reason"]), (True, "waiting_with_resume"))

    def test_wait_without_waiting_on_is_unmet(self):
        v = self.judge_action({"kind": "wait", "waiting_on": [], "next_wake_after_secs": 0, "phase": "waiting"})
        self.assertEqual((v["met"], v["reason"]), (False, "wait_missing_fields"))

    def test_launch_root_and_replan_continue(self):
        launch = self.judge_action({"kind": "launch_root", "root": {"key": "outcome:o1:2", "title": "次"}})
        replan = self.judge_action({"kind": "replan", "reason_code": "grader_unmet", "question": "次の戦略",
                                    "context_refs": ["project:P1"]})
        self.assertEqual((launch["met"], replan["met"]), (True, True))

    def test_achieved_phase_is_unverified_reached(self):
        v = self.judge_action(ACHIEVED["action"])
        self.assertEqual((v["met"], v["reason"]), (False, "reached_without_verdict"))


class CheckTraceCli(unittest.TestCase):
    def test_exit_codes(self):
        with tempfile.TemporaryDirectory() as d:
            good, bad, broken = (os.path.join(d, n) for n in ("good.json", "bad.json", "broken.json"))
            with open(good, "w", encoding="utf-8") as f:
                json.dump(trace(created("A"), done("A"), wait()), f)
            with open(bad, "w", encoding="utf-8") as f:
                json.dump(trace({"kind": "note"}), f)
            with open(broken, "w", encoding="utf-8") as f:
                f.write("{")
            codes = [subprocess.run([sys.executable, "-I", SCRIPT, "check-trace", *p], capture_output=True,
                                    text=True, check=False) for p in ([good], [good, bad], [bad, broken])]
        self.assertEqual([c.returncode for c in codes], [0, 1, 2])
        self.assertIn("ok goal_met=true reason=waiting_with_resume", codes[0].stdout)


if __name__ == "__main__":
    unittest.main()
