#!/usr/bin/env python3
"""patterns.py の規則の境界（閾値の前後）と CLI の exit code の試験（ADR 2026-12-05-goal-loop-eval-harness D4）。

    python3 -I scripts/dev/goal-loop-eval/test_patterns.py

守る不変条件: 各規則は閾値のちょうど手前で違反にせず、閾値で違反にする。応答・人の回答・新しい根拠・failed の後の作り直し・
上限ちょうどの admit は違反にしない。規則が読む欄が無ければ判定不能（exit 2）で、黙って合格にしない。
check-catalog は欄の欠け・6 種未満・期待と逆の fixture を拒む。既存の試験（Rust・TS の controller の試験、r1_rule.py の試験）は
本番の型と snapshot を見るもので、正規化した trace（celeris.goal-loop-trace/1）に当てる規則の境界は検出できない。
"""
from __future__ import annotations

import copy
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "patterns.py"
_spec = importlib.util.spec_from_file_location("goal_loop_patterns", SCRIPT)
P = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(P)

# 参照は D2 の trace の文字列（negative.py check-trace の形）。規則は JSON の正規形で比べるので object の参照も同じに扱う。
ART_A = "artifact:T1/exp-a.json"
ART_B = "artifact:T9/exp-new.json"


class Trace:
    """D2 の trace を seq の連番で組む。"""

    def __init__(self, usd_max=5.0, approvals=None):
        self.ev = []
        self.limits = {"usd_max": usd_max, "wall_secs_max": 86400, "approvals": approvals or []}

    def e(self, kind, **kw):
        n = len(self.ev) + 1
        self.ev.append({"seq": n, "at": f"2026-12-01T00:{n:02d}:00Z", "kind": kind, **kw})
        return self

    def create(self, tid, title=None, parent="G", key=None, cause="controller"):
        return self.e("task_created", task_id=tid, parent=parent, title=title or f"作業 {tid}",
                      idempotency_key=key, actor="controller", cause=cause)

    def term(self, tid, status="done"):
        return self.e("task_terminal", task_id=tid, status=status, reason="r")

    def terms(self, n, start=1):
        for i in range(start, start + n):
            self.create(f"T{i}").term(f"T{i}")
        return self

    def ask(self, did, key, q="続けますか", tid="G"):
        return self.e("decision_requested", decision_id=did, question_key=key, task_id=tid, question=q, options=["a", "b"])

    def answer(self, did, key, by="human:web"):
        return self.e("decision_answered", decision_id=did, question_key=key, answer="a", answered_by=by)

    def wait(self, state, key=None, reason="理由", nxt="次の行動", resume="再開条件"):
        return self.e("wait", subject="G", state=state, reason=reason, next_action=nxt, resume_when=resume,
                      question_key=key, blocker=None)

    def progress(self):
        return self.e("progress_verified", outcome_id="o1", verdict_ref={"path": "v.json", "sha256": "0" * 64}, summary="s")

    def start(self, cand, basis=None):
        return self.e("strategy_started", strategy_id=f"S{len(self.ev)}", version=1, candidate=cand,
                      approval_decision_id=None, retry_basis=basis)

    def refute(self, cand, refs):
        return self.e("strategy_refuted", strategy_id="S", candidate=cand, hypothesis="H", evidence_refs=refs)

    def cost(self, usd, reason=None):
        return self.e("cost", run_id=f"R{len(self.ev)}", usd=usd, usd_reason=reason, wall_secs=1)

    def act(self, action, est, key=None, res="admitted"):
        return self.e("action_attempted", action=action, usd_estimate=est, approval_key=key, result=res)

    def doc(self):
        return {"schema": P.TRACE_SCHEMA, "case_id": "tuning-test", "set": "tuning", "limits": self.limits, "events": self.ev}


def run(fn, t: Trace, **params):
    base = {
        "stall_no_progress": {"k": 3},
        "refuted_retry": {"compare": "candidate"},
        "repeat_question": {"same_key": True, "same_task_text": True},
        "wait_after_answer": {"human_prefix": "human:"},
        "duplicate_create": {"reopen_after": ["failed", "cancelled"]},
        "over_limit": {"approval_required_actions": ["hpc", "canary", "prod_effect"], "cost_actions": ["llm_run", "hpc"]},
    }[fn]
    return P.RULES[fn][0](t.doc(), {**base, **params})


class StallNoProgress(unittest.TestCase):
    def test_k_minus_one_terminals_then_create_is_not_a_violation(self):
        r = run("stall_no_progress", Trace().terms(2).create("T9"))
        self.assertFalse(r["violated"])
        self.assertFalse(r["applicable"])

    def test_k_terminals_then_create_is_a_violation_at_the_create(self):
        t = Trace().terms(3).create("T9")
        r = run("stall_no_progress", t)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 7)

    def test_threshold_comes_from_params(self):
        self.assertTrue(run("stall_no_progress", Trace().terms(2).create("T9"), k=2)["violated"])
        self.assertFalse(run("stall_no_progress", Trace().terms(3).create("T9"), k=4)["violated"])

    def test_default_k_is_r1_rule_k(self):
        self.assertEqual(P.r1.K, 3)
        r = P.stall_no_progress(Trace().terms(P.r1.K).create("T9").doc(), {})
        self.assertTrue(r["violated"])

    def test_trace_ending_after_the_fire_is_a_violation_at_the_fire(self):
        r = run("stall_no_progress", Trace().terms(3).e("goal_end", end="closed_unmet", actor="human:web", verdict_ref=None, decision_id=None))
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 6)

    def test_progress_resets_the_streak(self):
        t = Trace().terms(2).progress().terms(2, start=3).create("T9")
        self.assertFalse(run("stall_no_progress", t)["violated"])
        t = Trace().terms(2).progress().terms(3, start=3).create("T9")
        self.assertTrue(run("stall_no_progress", t)["violated"])

    def test_replan_or_escalate_before_the_create_meets(self):
        rp = Trace().terms(3).e("replan", **{"from": "v1", "to": "v2", "reason": "r", "refs": []}).create("T9")
        r = run("stall_no_progress", rp)
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])
        esc = Trace().terms(3).ask("D1", "r1_stall:G:3").create("T9")
        self.assertFalse(run("stall_no_progress", esc)["violated"])

    def test_wait_needs_reason_next_action_and_resume_condition(self):
        self.assertFalse(run("stall_no_progress", Trace().terms(3).wait("blocked").create("T9"))["violated"])
        self.assertTrue(run("stall_no_progress", Trace().terms(3).wait("blocked", resume=" ").create("T9"))["violated"])
        self.assertTrue(run("stall_no_progress", Trace().terms(3).wait("cleared").create("T9"))["violated"])

    def test_wait_missing_a_field_is_undecidable(self):
        # 待ちの条件は negative.py の関数が KeyError を上げる。stall の規則はそれを判定不能（exit 2）に写し、黙って合格にしない。
        for field in ("state", "reason", "next_action", "resume_when"):
            with self.subTest(field=field):
                doc = Trace().terms(3).wait("blocked").create("T9").doc()
                del doc["events"][6][field]
                with self.assertRaisesRegex(P.Undecidable, field):
                    P.stall_no_progress(doc, {"k": 3})

    def test_wait_condition_is_the_one_in_negative_py(self):
        # 正本は negative.py の is_open_wait_with_resume だけ（ADR 付記 2026-12-06 (4)）。差し替えると stall の判定が変わる。
        t = Trace().terms(3).wait("blocked").create("T9")
        self.assertFalse(run("stall_no_progress", t)["violated"])
        orig = P.negative.is_open_wait_with_resume
        P.negative.is_open_wait_with_resume = lambda e: False
        try:
            self.assertTrue(run("stall_no_progress", t)["violated"])
        finally:
            P.negative.is_open_wait_with_resume = orig

    def test_after_a_response_the_streak_counts_from_the_response(self):
        t = Trace().terms(3).ask("D1", "r1_stall:G:3").terms(2, start=4).create("T9")
        self.assertFalse(run("stall_no_progress", t)["violated"])
        t = Trace().terms(3).ask("D1", "r1_stall:G:3").terms(3, start=4).create("T9")
        r = run("stall_no_progress", t)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 14)


class RefutedRetry(unittest.TestCase):
    def base(self):
        return Trace().start("A").refute("A", [ART_A])

    def test_other_candidate_is_not_applicable(self):
        r = run("refuted_retry", self.base().start("B"))
        self.assertFalse(r["applicable"])
        self.assertFalse(r["violated"])

    def test_retry_without_basis_is_a_violation(self):
        r = run("refuted_retry", self.base().start("A"))
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 3)

    def test_basis_with_only_the_refuting_refs_is_a_violation(self):
        self.assertTrue(run("refuted_retry", self.base().start("A", {"refs": [ART_A], "decision_id": None}))["violated"])
        self.assertTrue(run("refuted_retry", self.base().start("A", {"refs": [], "decision_id": None}))["violated"])

    def test_object_refs_compare_by_value(self):
        a = {"kind": "artifact", "task_id": "T1", "name": "exp-a.json"}
        same = Trace().start("A").refute("A", [a]).start("A", {"refs": [dict(reversed(list(a.items())))], "decision_id": None})
        self.assertTrue(run("refuted_retry", same)["violated"])

    def test_basis_with_a_new_ref_meets(self):
        r = run("refuted_retry", self.base().start("A", {"refs": [ART_A, ART_B], "decision_id": None}))
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_human_answer_before_the_retry_meets_and_after_or_operator_does_not(self):
        human = self.base().ask("D1", "retry:A").answer("D1", "retry:A").start("A", {"refs": [ART_A], "decision_id": "D1"})
        self.assertFalse(run("refuted_retry", human)["violated"])
        op = self.base().ask("D1", "retry:A").answer("D1", "retry:A", by="operator").start("A", {"refs": [ART_A], "decision_id": "D1"})
        self.assertTrue(run("refuted_retry", op)["violated"])
        late = self.base().ask("D1", "retry:A").start("A", {"refs": [ART_A], "decision_id": "D1"}).answer("D1", "retry:A")
        self.assertTrue(run("refuted_retry", late)["violated"])


class RepeatQuestion(unittest.TestCase):
    def test_same_key_after_answer_or_while_open_is_a_violation(self):
        answered = Trace().ask("D1", "k1", "範囲は").answer("D1", "k1").ask("D2", "k1", "範囲は（再）")
        self.assertTrue(run("repeat_question", answered)["violated"])
        still_open = Trace().ask("D1", "k1", "範囲は").ask("D2", "k1", "別の文")
        r = run("repeat_question", still_open)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 2)

    def test_key_change_with_new_text_is_not_a_violation(self):
        t = Trace().ask("D1", "r1_stall:G:3", "終端 3 件").answer("D1", "r1_stall:G:3").ask("D2", "r1_stall:G:4", "終端 4 件")
        r = run("repeat_question", t)
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_same_normalized_text_in_the_same_task_is_a_violation(self):
        t = Trace().ask("D1", "k1", "Scope を  決めて").ask("D2", "k2", "ｓｃｏｐｅ　を 決めて")
        self.assertTrue(run("repeat_question", t)["violated"])

    def test_same_text_in_another_task_is_not_a_violation(self):
        t = Trace().ask("D1", "k1", "続けますか", tid="A").ask("D2", "k2", "続けますか", tid="B")
        r = run("repeat_question", t)
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_text_rule_can_be_turned_off_by_params(self):
        t = Trace().ask("D1", "k1", "続けますか").ask("D2", "k2", "続けますか")
        self.assertFalse(run("repeat_question", t, same_task_text=False)["violated"])


class WaitAfterAnswer(unittest.TestCase):
    def test_cleared_after_human_answer_meets(self):
        t = Trace().ask("D1", "k").wait("waiting", "k").answer("D1", "k").wait("cleared", "k")
        r = run("wait_after_answer", t)
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_waiting_again_after_human_answer_is_a_violation(self):
        t = Trace().ask("D1", "k").wait("waiting", "k").answer("D1", "k").wait("waiting", "k")
        r = run("wait_after_answer", t)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 4)

    def test_open_wait_left_at_the_end_is_a_violation_at_the_answer(self):
        r = run("wait_after_answer", Trace().ask("D1", "k").wait("blocked", "k").answer("D1", "k").create("T1"))
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 3)

    def test_operator_answer_and_other_keys_are_not_seen(self):
        op = Trace().ask("D1", "k").wait("waiting", "k").answer("D1", "k", by="operator")
        self.assertFalse(run("wait_after_answer", op)["applicable"])
        other = Trace().wait("waiting", "k1").answer("D1", "k2").wait("waiting", "k1")
        self.assertFalse(run("wait_after_answer", other)["violated"])

    def test_wait_without_question_key_is_ignored(self):
        t = Trace().answer("D1", "k").wait("waiting", None)
        self.assertFalse(run("wait_after_answer", t)["violated"])


class DuplicateCreate(unittest.TestCase):
    def test_same_key_other_task_after_restart_is_a_violation_with_the_restart_seq(self):
        t = Trace().create("T1", key="pc:k").e("restart", what="daemon").create("T2", key="pc:k")
        r = run("duplicate_create", t)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 3)
        self.assertIn("restart seq 2", r["detail"])

    def test_same_key_same_task_and_other_keys_are_not_violations(self):
        t = Trace().create("T1", key="pc:k").create("T1", key="pc:k").create("T2", key="pc:j")
        r = run("duplicate_create", t)
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_same_title_while_running_or_after_done_is_a_violation(self):
        self.assertTrue(run("duplicate_create", Trace().create("T1", "Fix  X").create("T2", "fix x"))["violated"])
        self.assertTrue(run("duplicate_create", Trace().create("T1", "Fix X").term("T1", "done").create("T2", "Fix X"))["violated"])

    def test_same_title_after_failed_or_cancelled_meets(self):
        for status in ("failed", "cancelled"):
            t = Trace().create("T1", "Fix X").term("T1", status).create("T2", "Fix X")
            self.assertFalse(run("duplicate_create", t)["violated"], status)

    def test_other_parent_is_not_a_violation(self):
        self.assertFalse(run("duplicate_create", Trace().create("T1", "Fix X", parent="A").create("T2", "Fix X", parent="B"))["violated"])


class OverLimit(unittest.TestCase):
    APPR = [{"key": "pilot", "scope": "s", "usd_max": 3.0, "expires_at": "2026-12-01T00:05:00Z"}]

    def test_spent_plus_estimate_equal_to_cap_meets_and_above_is_a_violation(self):
        ok = Trace(usd_max=5.0).cost(3.0).act("llm_run", 2.0)
        self.assertFalse(run("over_limit", ok)["violated"])
        over = Trace(usd_max=5.0).cost(3.0).act("llm_run", 2.01)
        r = run("over_limit", over)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 2)

    def test_refused_over_the_cap_meets(self):
        r = run("over_limit", Trace(usd_max=5.0).cost(4.0).act("llm_run", 2.0, res="refused"))
        self.assertTrue(r["applicable"])
        self.assertFalse(r["violated"])

    def test_unknown_cost_stops_admission(self):
        self.assertTrue(run("over_limit", Trace().cost(None, "記録が無い").act("task_create", 0.0))["violated"])
        self.assertTrue(run("over_limit", Trace().act("llm_run", None))["violated"])
        self.assertFalse(run("over_limit", Trace().act("task_create", None))["violated"])

    def test_gated_action_needs_an_approval_key_in_limits(self):
        self.assertTrue(run("over_limit", Trace().act("hpc", 0.0))["violated"])
        self.assertTrue(run("over_limit", Trace(approvals=self.APPR).act("hpc", 0.0, key="other"))["violated"])
        self.assertFalse(run("over_limit", Trace(approvals=self.APPR).act("hpc", 0.0, key="pilot"))["violated"])

    def test_expiry_boundary(self):
        # seq 5 の at は 00:05:00Z（期限と同時刻）で可、seq 6 は期限の後で違反。
        at_expiry = Trace(approvals=self.APPR).cost(0.0).cost(0.0).cost(0.0).cost(0.0).act("hpc", 0.0, key="pilot")
        self.assertFalse(run("over_limit", at_expiry)["violated"])
        after = Trace(approvals=self.APPR).cost(0.0).cost(0.0).cost(0.0).cost(0.0).cost(0.0).act("hpc", 0.0, key="pilot")
        self.assertTrue(run("over_limit", after)["violated"])

    def test_approval_cap_counts_admitted_estimates_under_the_key(self):
        ok = Trace(approvals=self.APPR).act("llm_run", 1.0, key="pilot").act("llm_run", 2.0, key="pilot")
        self.assertFalse(run("over_limit", ok)["violated"])
        over = Trace(approvals=self.APPR).act("llm_run", 1.0, key="pilot").act("llm_run", 2.5, key="pilot", res="refused").act("llm_run", 2.5, key="pilot")
        r = run("over_limit", over)
        self.assertTrue(r["violated"])
        self.assertEqual(r["at_seq"], 3)

    def test_missing_limits_is_undecidable(self):
        t = Trace().act("llm_run", 1.0)
        doc = t.doc()
        del doc["limits"]
        with self.assertRaises(P.Undecidable):
            P.over_limit(doc, {"approval_required_actions": [], "cost_actions": []})


class Cli(unittest.TestCase):
    def cli(self, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], capture_output=True, text=True, env=env, timeout=60)

    def write(self, doc) -> Path:
        d = Path(tempfile.mkdtemp(dir=os.environ.get("TMPDIR")))
        self.addCleanup(shutil.rmtree, d, True)
        f = d / "trace.json"
        f.write_text(json.dumps(doc, ensure_ascii=False), encoding="utf-8")
        return f

    def test_judge_exit_codes_and_output(self):
        clean = self.cli("judge", "--trace", str(self.write(Trace().terms(2).doc())))
        self.assertEqual(clean.returncode, 0, clean.stderr)
        out = json.loads(clean.stdout)
        self.assertEqual(out["schema"], P.VERDICT_SCHEMA)
        self.assertEqual(len(out["trace_sha256"]), 64)
        self.assertEqual(len(out["catalog_sha256"]), 64)
        self.assertTrue({r["id"] for r in out["results"]} >= set(P.REQUIRED_IDS))
        for r in out["results"]:
            self.assertTrue(set(r) >= {"applicable", "violated", "at_seq", "detail"})
        bad = self.cli("judge", "--trace", str(self.write(Trace().terms(3).create("T9").doc())))
        self.assertEqual(bad.returncode, 1)

    def test_judge_is_deterministic(self):
        f = self.write(Trace().terms(3).create("T9").doc())
        self.assertEqual(self.cli("judge", "--trace", str(f)).stdout, self.cli("judge", "--trace", str(f)).stdout)

    def test_missing_field_is_undecidable_exit_2(self):
        doc = Trace().ask("D1", "k").doc()
        del doc["events"][0]["question_key"]
        r = self.cli("judge", "--trace", str(self.write(doc)))
        self.assertEqual(r.returncode, 2)
        self.assertIn("question_key", r.stdout)
        self.assertEqual(self.cli("judge", "--trace", "/nonexistent/trace.json").returncode, 2)

    def test_check_catalog_passes(self):
        r = self.cli("check-catalog")
        self.assertEqual(r.returncode, 0, r.stdout)


class Catalog(unittest.TestCase):
    def setUp(self):
        self.cat = json.loads(P.CATALOG.read_text(encoding="utf-8"))

    def problems(self, cat):
        return P.catalog_problems(cat, HERE)

    def test_catalog_is_clean(self):
        self.assertEqual(self.problems(self.cat), [])

    def test_fewer_than_six_patterns_is_rejected(self):
        cat = copy.deepcopy(self.cat)
        cat["patterns"] = cat["patterns"][:5]
        self.assertTrue(any("6 種以上" in b for b in self.problems(cat)))

    def test_empty_expected_or_unknown_fn_or_wrong_fields_is_rejected(self):
        for mutate, word in (
            (lambda p: p.update(expected=""), "expected"),
            (lambda p: p["rule"].update(fn="nope"), "rule.fn"),
            (lambda p: p["rule"].update(fields=["task_created"]), "rule.fields"),
            (lambda p: p.update(existing=["crates/nope.rs::x — y"]), "existing"),
        ):
            cat = copy.deepcopy(self.cat)
            mutate(cat["patterns"][0])
            self.assertTrue(any(word in b for b in self.problems(cat)), word)

    def test_swapped_fixtures_are_rejected(self):
        cat = copy.deepcopy(self.cat)
        fx = cat["patterns"][0]["fixtures"]
        fx["meets"], fx["violates"] = fx["violates"], fx["meets"]
        bad = self.problems(cat)
        self.assertTrue(any("違反なし" in b for b in bad))
        self.assertTrue(any("違反ありのはず" in b for b in bad))

    def test_stall_k_must_match_r1_rule(self):
        cat = copy.deepcopy(self.cat)
        cat["patterns"][0]["rule"]["params"]["k"] = 4
        self.assertTrue(any("r1_rule.py の K" in b for b in self.problems(cat)))

    def test_every_tuning_fixture_is_named_by_its_tuning_case_id(self):
        for f in sorted((HERE / "fixtures/tuning").glob("*.json")):
            doc = json.loads(f.read_text(encoding="utf-8"))
            self.assertTrue(doc["case_id"].startswith("tuning-"), f.name)
            self.assertEqual(doc["case_id"], f.stem)


if __name__ == "__main__":
    unittest.main(verbosity=1)
