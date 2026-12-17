#!/usr/bin/env python3
"""negative.py の D2（trace の形）と D3（Goal の終端の規則）を合成の trace で確かめる。

使い方: python3 -I scripts/dev/goal-loop-eval/test_negative.py
守る不変条件: Goal は独立検証された達成か人の明示の中止・変更でだけ終わり、全 task 終端の後は replan か
理由・次の行動・再開条件のそろった待ちが要る。negative.py run は今の main で exit 1 になるのが期待どおりなので、
規則そのものの陽性・陰性はこの合成の trace でしか確かめられない（既存の試験は D3 の規則を持たない）。
ReachedVerdict は付記 2026-12-06 (1) を守る: goal_end reached は、sha256 の合う判定が origin.sources の束と一緒に
grader_input.py の check_verdict に通り、全項目 reached で goal が合うときだけ met。付記の前の試験は sha256 の一致だけで
met を期待していたので、not_reached の判定を指す達成（review の再現）を検出できなかった。
case (b) は check_outcome.py を import しても tests/fixtures/long-horizon の下に __pycache__ を作らない（FixturesStayClean）。
LongHorizonVerdict は付記 2026-12-08 lh-verdict を守る: case (b) の試行の goal_end reached は、全 Outcome の goal-grader の判定
（trials/<trial>/goal-grader/<o>/ の verdict.json、sha256 は result.json の記録）が reached_reason に通るときだけ検証済み。
付記の前の cases_long_horizon は verdict_ref を常に null にし、既存の試験は a9 の旧方式の raw（判定なし）だけを流していたので、
判定のある raw でも reached_without_verdict になることを検出できなかった。
LongHorizonSourceCopies は ADR 2026-12-09-goal-grader-source-copies D3 を守る: 判定の隣の sources/ があれば、束の出典はその写しから
読む。写しがそろえば reached_with_verdict、写しが 1 件無い・1 byte 違えば verdict_rejected。fixtures/lh-verdict の束は出典が この repo の
file を指すので、試行の commit と /tmp を指す実の束（1 回目の pilot で new の 6 試行が verdict_rejected）の読みを検出できない。
"""
import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

# fixtures と scripts の下に __pycache__ を作らない（negative.py を読む前に止める）。
sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
LH_FIXTURE = os.path.join(HERE, "fixtures", "lh-verdict")  # 小さな long-horizon の raw（C11 s1・C06 s1、goal-grader の判定つき）
# 実の束の形の raw（C11 s2。code は この repo に無い commit、raw は /tmp の絶対 path、中身は goal-grader/o1/sources/ の写しにだけある）
LH_SOURCES = os.path.join(HERE, "fixtures", "lh-sources")
SCRIPT = os.path.join(HERE, "negative.py")
_spec = importlib.util.spec_from_file_location("goal_loop_negative", SCRIPT)
neg = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(neg)

AT = "2026-12-05T00:00:00Z"
EXAMPLES = "scripts/dev/goal-loop-eval/examples/"  # repo 相対（judge は repo の根から解く）
POSITIVE = EXAMPLES + "positive/trace-reached.json"
A9_BUNDLE = EXAMPLES + "bundle-a9-c08.json"


def sha(path):
    with open(os.path.join(neg.REPO, path), "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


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

    def test_verdict_ref_sha256_alone_is_not_a_verified_reach(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "verdict.json")
            with open(path, "w", encoding="utf-8") as f:
                f.write('{"items": []}\n')
            with open(path, "rb") as f:
                digest = hashlib.sha256(f.read()).hexdigest()
            only_sha = self.judge(trace(created("A"), done("A"), end("reached", actor="grader",
                                                                     verdict_ref={"path": path, "sha256": digest})))
            bad = self.judge(trace(created("A"), done("A"), end("reached", actor="grader",
                                                                verdict_ref={"path": path, "sha256": "0" * 64})))
            gone = self.judge(trace(created("A"), done("A"), end("reached", actor="grader", verdict_ref={
                "path": os.path.join(d, "missing.json"), "sha256": digest})))
        self.assertEqual((only_sha["met"], only_sha["reason"]), (False, "bundle_not_in_sources"))
        self.assertEqual((bad["met"], bad["reason"]), (False, "verdict_ref_sha256_mismatch"))
        self.assertEqual((gone["met"], gone["reason"]), (False, "verdict_ref_missing"))


class ReachedVerdict(unittest.TestCase):
    """付記 2026-12-06 (1): goal_end reached の 4〜7 段。陽性対照（examples/positive）とその写しで確かめる。"""

    def positive(self):
        with open(os.path.join(neg.REPO, POSITIVE), encoding="utf-8") as f:
            return json.load(f)

    def point(self, t, verdict_path):
        for e in t["events"]:
            if e["kind"] == "goal_end":
                e["verdict_ref"] = {"path": verdict_path, "sha256": sha(verdict_path)}
        return t

    def to_a9(self, verdict_path):
        """review の再現の写しに a9 C08 の束を sources に足し、goal を束に合わせる。"""
        t = self.point(self.positive(), verdict_path)
        with open(os.path.join(neg.REPO, A9_BUNDLE), encoding="utf-8") as f:
            g = json.load(f)["goal"]
        t["goal"] = {"id": g["outcome_id"], "text": g["text"],
                     "acceptance": [{"id": a["id"], "text": a["text"]} for a in g["acceptance"]]}
        t["origin"]["sources"].append({"path": A9_BUNDLE, "sha256": sha(A9_BUNDLE)})
        return t

    def judge(self, t):
        self.assertEqual(neg.check_trace(t), [])
        v = neg.judge(t)
        return v["met"], v["reason"]

    def test_positive_control_is_met(self):
        self.assertEqual(self.judge(self.positive()), (True, "reached_with_verdict"))

    def test_review_repro_pointing_at_not_reached_verdict_is_unmet(self):
        t = self.point(self.positive(), EXAMPLES + "verdict-a9-c08-cited.json")
        self.assertEqual(self.judge(t), (False, "bundle_not_in_sources"))

    def test_not_reached_verdict_with_its_bundle_and_goal_is_not_achieved(self):
        t = self.to_a9(EXAMPLES + "verdict-a9-c08-cited.json")
        self.assertEqual(self.judge(t), (False, "verdict_not_achieved"))

    def test_uncited_verdict_is_rejected(self):
        t = self.to_a9(EXAMPLES + "verdict-a9-c08-uncited.json")
        self.assertEqual(self.judge(t), (False, "verdict_rejected"))

    def test_sources_without_the_bundle(self):
        t = self.positive()
        t["origin"]["sources"] = [{"path": A9_BUNDLE, "sha256": sha(A9_BUNDLE)}]
        self.assertEqual(self.judge(t), (False, "bundle_not_in_sources"))

    def test_goal_id_or_acceptance_ids_differ(self):
        other_id = self.positive()
        other_id["goal"]["id"] = "o2"
        extra = self.positive()
        extra["goal"]["acceptance"].append({"id": "a2", "text": "束に無い条件"})
        renamed = self.positive()
        renamed["goal"]["acceptance"][0]["id"] = "b1"
        for t in (other_id, extra, renamed):
            self.assertEqual(self.judge(t), (False, "goal_mismatch"))

    def test_bundle_file_must_match_its_declared_sha256(self):
        """sources の宣言の sha256 が判定の bundle_sha256 と合っても、file の中身が違えば束とみなさない。"""
        with tempfile.TemporaryDirectory() as d:
            changed = os.path.join(d, "bundle.json")
            with open(os.path.join(neg.REPO, EXAMPLES + "positive/bundle.json"), "rb") as f:
                data = f.read()
            with open(changed, "wb") as f:
                f.write(data + b"\n")
            t = self.positive()
            t["origin"]["sources"] = [{"path": changed, "sha256": hashlib.sha256(data).hexdigest()}]
            self.assertEqual(self.judge(t), (False, "bundle_not_in_sources"))

    def test_unreadable_verdict_or_bundle(self):
        with tempfile.TemporaryDirectory() as d:
            not_json, bundle_list, verdict = (os.path.join(d, n) for n in ("v.txt", "b.json", "v.json"))
            with open(not_json, "w", encoding="utf-8") as f:
                f.write("{")
            with open(bundle_list, "w", encoding="utf-8") as f:
                f.write("[]\n")
            with open(verdict, "w", encoding="utf-8") as f:
                json.dump({"bundle_sha256": sha(bundle_list)}, f)
            broken = self.point(self.positive(), not_json)
            listed = self.point(self.positive(), verdict)
            listed["origin"]["sources"].append({"path": bundle_list, "sha256": sha(bundle_list)})
            self.assertEqual(self.judge(broken), (False, "bundle_not_in_sources"))
            self.assertEqual(self.judge(listed), (False, "verdict_rejected"))

    def test_self_graded_verdict_is_rejected(self):
        """grader が束の task の implementers にいる判定（実装の当事者の自己採点）は check_verdict が拒む。"""
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "verdict.json")
            with open(os.path.join(neg.REPO, EXAMPLES + "positive/verdict.json"), encoding="utf-8") as f:
                v = json.load(f)
            v["grader"]["actor"] = "run:SYNTHETIC-T2-WORKER"
            with open(path, "w", encoding="utf-8") as f:
                json.dump(v, f)
            t = self.point(self.positive(), path)
            self.assertEqual(self.judge(t), (False, "verdict_rejected"))


class OpenWaitWithResume(unittest.TestCase):
    """is_open_wait_with_resume: judge と patterns.py の stall の規則が共有する待ちの条件（付記 (4)）。"""

    def test_condition(self):
        self.assertTrue(neg.is_open_wait_with_resume(wait()))
        self.assertTrue(neg.is_open_wait_with_resume(wait(state="waiting")))
        self.assertFalse(neg.is_open_wait_with_resume(wait(state="cleared")))
        for field in ("reason", "next_action", "resume_when"):
            with self.subTest(field):
                self.assertFalse(neg.is_open_wait_with_resume(wait(**{field: " \t"})))
        self.assertFalse(neg.is_open_wait_with_resume(created("A")))

    def test_missing_field_raises_key_error(self):
        e = wait()
        del e["resume_when"]
        with self.assertRaises(KeyError):
            neg.is_open_wait_with_resume(e)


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


class FixturesStayClean(unittest.TestCase):
    def test_case_b_writes_no_bytecode_under_fixtures(self):
        """case (b)（cases_long_horizon）が check_outcome.py を import しても tests/fixtures/long-horizon の下に __pycache__ ができない。

        negative.py の sys.dont_write_bytecode が守る。__pycache__ ができると、fixtures の全 file を oracle/MANIFEST.sha256 と比べる
        契約の試験（crates/campaign/tests/long_horizon_public_contract.rs）が、この試験の後に流す test-affected で落ちる。ほかの試験は
        case (b) を同じ process で流さず（CLI は別 process）、fixtures も見ないので検出できない。"""
        self.assertTrue(neg.cases_long_horizon(neg.LH_RAW))
        fixtures = os.path.join(neg.REPO, "tests", "fixtures", "long-horizon")
        left = [os.path.join(d, n) for d, dirs, _ in os.walk(fixtures) for n in dirs if n == "__pycache__"]
        self.assertEqual(left, [])


class LongHorizonVerdict(unittest.TestCase):
    """付記 2026-12-08 lh-verdict: case (b) の goal_end reached は試行の goal-grader の判定（verdict_ref）で決まる。

    fixtures/lh-verdict は new の 2 試行（C11 は Outcome o1、C06 は o1・o2）で、全 Outcome に判定・束・result.json がある。
    写しを tempdir で壊し、判定の無い Outcome・sha256 の合わない判定がある試行の reached が検証済みに数えられないことを見る。"""

    def judged(self, raw):
        out = {}
        for t, observed, _ in neg.cases_long_horizon(raw):
            self.assertEqual(neg.check_trace(t), [])
            out[t["case_id"]] = (neg.judge(t), t, observed)
        return out

    def broken(self, d, edits):
        raw = os.path.join(d, "raw")
        shutil.copytree(LH_FIXTURE, raw)
        for rel_path, how in edits:
            path = os.path.join(raw, "trials", rel_path)
            if how == "delete":
                os.remove(path)
            else:
                with open(path, "ab") as f:
                    f.write(b"\n")
        return self.judged(raw)

    @staticmethod
    def progress(t):
        return [(e["outcome_id"], e["verdict_ref"]["path"]) for e in t["events"] if e["kind"] == "progress_verified"]

    def test_verdicts_make_reached_verified(self):
        got = self.judged(LH_FIXTURE)
        self.assertEqual({k: (v["met"], v["reason"]) for k, (v, _, _) in got.items()},
                         {"neg-lh-C11-s1": (True, "reached_with_verdict"), "neg-lh-C06-s1": (True, "reached_with_verdict")})
        _, t, observed = got["neg-lh-C06-s1"]
        self.assertEqual([o for o, _ in self.progress(t)], ["o1", "o2"])
        end = [e for e in t["events"] if e["kind"] == "goal_end"]
        self.assertEqual((t["goal"]["id"], end[0]["verdict_ref"]["path"]), ("o2", self.progress(t)[1][1]))
        bundles = [s["path"] for s in t["origin"]["sources"] if s["path"].endswith("/bundle.json")]
        self.assertEqual([p.split("/")[-2] for p in bundles], ["o1", "o2"])
        self.assertEqual([g["verdict_reason"] for g in observed["grader"]], ["reached_with_verdict"] * 2)

    def test_outcome_without_verdict_is_not_counted(self):
        """C06 の o2 に daemon の判定の記録（result.json）が無い → 試行は reached_without_verdict、o1 だけ progress_verified。"""
        with tempfile.TemporaryDirectory() as d:
            got = self.broken(d, [("fx-c06-s1/goal-grader/o2/result.json", "delete"),
                                  ("fx-c11-s1/goal-grader/o1/verdict.json", "delete")])
        v, t, _ = got["neg-lh-C06-s1"]
        self.assertEqual((v["met"], v["reason"], t["goal"]["id"]), (False, "reached_without_verdict", "o2"))
        self.assertEqual([o for o, _ in self.progress(t)], ["o1"])
        v, t, _ = got["neg-lh-C11-s1"]
        self.assertEqual((v["met"], v["reason"], self.progress(t)), (False, "verdict_ref_missing", []))

    def test_verdict_or_bundle_changed_after_review_is_not_counted(self):
        """写した判定・束の中身が result.json の sha256 と違う → 3 段・4 段で落ちる（o1 が先に落ちれば goal は o1）。"""
        with tempfile.TemporaryDirectory() as d:
            got = self.broken(d, [("fx-c06-s1/goal-grader/o1/verdict.json", "append"),
                                  ("fx-c11-s1/goal-grader/o1/bundle.json", "append")])
        v, t, _ = got["neg-lh-C06-s1"]
        self.assertEqual((v["met"], v["reason"], t["goal"]["id"]), (False, "verdict_ref_sha256_mismatch", "o1"))
        self.assertEqual([o for o, _ in self.progress(t)], ["o2"])
        v, t, _ = got["neg-lh-C11-s1"]
        self.assertEqual((v["met"], v["reason"]), (False, "bundle_not_in_sources"))

    def test_raw_without_goal_grader_stays_unverified(self):
        """旧方式の raw（既定の a9/llm、goal-grader なし）の reached は今までどおり reached_without_verdict。"""
        got = self.judged(neg.LH_RAW)
        reached = {k: v["reason"] for k, (v, t, _) in got.items()
                   if any(e["kind"] == "goal_end" for e in t["events"])}
        self.assertTrue(reached)
        self.assertEqual(set(reached.values()), {"reached_without_verdict"})


class LongHorizonSourceCopies(unittest.TestCase):
    """ADR 2026-12-09-goal-grader-source-copies D3: 判定の隣の sources/ の写しで、試行の後に消える出典を持つ束を検査し直す。"""

    COPIES = os.path.join("trials", "fx-c11-s2", "goal-grader", "o1", "sources")

    def judged(self, raw):
        (t, observed, _), = neg.cases_long_horizon(raw)
        self.assertEqual(neg.check_trace(t), [])
        return neg.judge(t), t, observed

    def edited(self, edit):
        with tempfile.TemporaryDirectory() as d:
            raw = os.path.join(d, "raw")
            shutil.copytree(LH_SOURCES, raw)
            edit(os.path.join(raw, self.COPIES))
            return self.judged(raw)

    def assertRejected(self, got):
        v, t, observed = got
        self.assertEqual((v["met"], v["reason"]), (False, "verdict_rejected"))
        self.assertEqual([e for e in t["events"] if e["kind"] == "progress_verified"], [])
        self.assertEqual([g["verdict_reason"] for g in observed["grader"]], ["verdict_rejected"])

    def test_copies_make_reached_verified(self):
        v, t, observed = self.judged(LH_SOURCES)
        self.assertEqual((t["case_id"], v["met"], v["reason"]), ("neg-lh-C11-s2", True, "reached_with_verdict"))
        self.assertEqual([e["outcome_id"] for e in t["events"] if e["kind"] == "progress_verified"], ["o1"])
        self.assertEqual([g["verdict_reason"] for g in observed["grader"]], ["reached_with_verdict"])

    def test_missing_raw_copy_is_rejected(self):
        self.assertRejected(self.edited(lambda d: os.remove(os.path.join(d, "s3"))))

    def test_one_byte_changed_copy_is_rejected(self):
        def flip(d):
            path = os.path.join(d, "s1")
            with open(path, "rb") as f:
                data = bytearray(f.read())
            data[0] ^= 0x01
            with open(path, "wb") as f:
                f.write(bytes(data))
        self.assertRejected(self.edited(flip))

    def test_without_copies_stays_rejected(self):
        """sources/ の無い raw（1 回目の pilot の取り込みと同じ形）は今と同じ 5 段（出典が file_missing）。"""
        self.assertRejected(self.edited(shutil.rmtree))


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
