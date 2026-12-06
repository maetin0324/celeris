#!/usr/bin/env python3
"""metrics.py の試験（python3 -I scripts/dev/goal-loop-eval/test_metrics.py）。

守る不変条件: simulated（stub・台本・script・replay）と real_llm の結果を同じ記録の中で混ぜない。
simulated に LLM 費用のある row・run id のある row・grader_kind real_llm の row を置いた記録と、
real_llm に run id の無い row を置いた記録を check が exit 1 で拒む。値には出典（basis → sources）か null の理由が要る。
既存の試験は無い（metrics.py はこの WU で足した）。
"""
import copy
import hashlib
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "metrics.py"
BASELINE = HERE / "examples" / "metrics-baseline.json"
spec = importlib.util.spec_from_file_location("goal_loop_metrics", SCRIPT)
metrics = importlib.util.module_from_spec(spec)
spec.loader.exec_module(metrics)

RUN = "01M870624GPCBQ6AH79ZEXN3DT"


def run(*args):
    p = subprocess.run([sys.executable, "-I", str(SCRIPT), *args], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        raw = self.dir / "raw.json"
        raw.write_text('{"llm_calls": 0}\n')
        self.raw = {"id": "s1", "path": str(raw), "sha256": hashlib.sha256(raw.read_bytes()).hexdigest()}

    def tearDown(self):
        self.tmp.cleanup()

    def row(self, section="simulated", arm="old-v1-closeout", case_id="tuning-a", **kw):
        r = {"case_id": case_id, "set": "tuning", "arm": arm,
             "grader_kind": "script" if section == "simulated" else "real_llm",
             "false_positive": {"count": 1, "denominator": 4},
             "pivot": None, "pivot_reason": "answer key が無い",
             "achieved": {"value": None, "verdict_ref": None}, "achieved_reason": "判定が無い",
             "wall_secs": 3.5, "llm_usd": 0 if section == "simulated" else 0.12, "human_interventions": 0,
             "run_ids": [] if section == "simulated" else [RUN], "sources": [dict(self.raw)],
             "basis": {m: {"source": "s1", "locator": m} for m in ("false_positive", "wall_secs", "llm_usd", "human_interventions")}}
        r.update(kw)
        return r

    def doc(self, simulated=(), real=()):
        return {"schema": metrics.SCHEMA, "generated_at": "2026-12-05T00:00:00Z",
                "simulated": {"rows": list(simulated)}, "real_llm": {"rows": list(real)}}

    def check(self, doc):
        path = self.dir / "m.json"
        path.write_text(json.dumps(doc, ensure_ascii=False))
        return run("check", str(path))

    def assertRejected(self, doc, needle):
        code, out = self.check(doc)
        self.assertEqual(code, 1, out)
        self.assertIn(needle, out)


class CheckTest(Base):
    def test_valid_record_passes(self):
        code, out = self.check(self.doc([self.row()], [self.row("real_llm")]))
        self.assertEqual(code, 0, out)

    def test_simulated_with_llm_cost_is_rejected(self):
        self.assertRejected(self.doc([self.row(llm_usd=0.5)]), "llm_usd が 0 でない")

    def test_simulated_with_unknown_cost_is_rejected(self):
        self.assertRejected(self.doc([self.row(llm_usd=None, llm_usd_reason="不明")]), "llm_usd が 0 でない")

    def test_simulated_with_run_ids_is_rejected(self):
        self.assertRejected(self.doc([self.row(run_ids=[RUN])]), "simulated の row に run_ids がある")

    def test_real_llm_result_in_simulated_is_rejected(self):
        real = self.row("real_llm", llm_usd=0)
        real["run_ids"] = []
        self.assertRejected(self.doc([real]), "grader_kind 'real_llm' は simulated の欄に置けない")

    def test_real_llm_without_run_id_is_rejected(self):
        self.assertRejected(self.doc(real=[self.row("real_llm", run_ids=[])]), "real_llm の row に run_ids が無い")

    def test_real_llm_with_non_run_id_is_rejected(self):
        self.assertRejected(self.doc(real=[self.row("real_llm", run_ids=["trial-1"])]), "run id の形でない")

    def test_replay_result_in_real_llm_is_rejected(self):
        self.assertRejected(self.doc(real=[self.row("real_llm", grader_kind="replay")]), "real_llm の欄に置けない")

    def test_null_without_reason_is_rejected(self):
        r = self.row(wall_secs=None)
        del r["basis"]["wall_secs"]
        self.assertRejected(self.doc([r]), "wall_secs が null で wall_secs_reason が無い")

    def test_value_without_source_is_rejected(self):
        r = self.row()
        del r["basis"]["false_positive"]
        self.assertRejected(self.doc([r]), "false_positive の値に出典")

    def test_basis_to_unknown_source_is_rejected(self):
        r = self.row()
        r["basis"]["wall_secs"] = {"source": "s9", "locator": "x"}
        self.assertRejected(self.doc([r]), "sources に無い id 's9'")

    def test_no_sources_is_rejected(self):
        self.assertRejected(self.doc([self.row(sources=[])]), "sources が無い")

    def test_source_hash_mismatch_is_rejected(self):
        r = self.row()
        r["sources"][0]["sha256"] = "0" * 64
        self.assertRejected(self.doc([r]), "sha256 が file の中身と合わない")

    def test_achieved_true_needs_verdict_ref(self):
        r = self.row(achieved={"value": True, "verdict_ref": None})
        r["basis"]["achieved"] = {"source": "s1", "locator": "x"}
        self.assertRejected(self.doc([r]), "verdict_ref が無い")

    def test_false_positive_count_over_denominator_is_rejected(self):
        self.assertRejected(self.doc([self.row(false_positive={"count": 5, "denominator": 4})]), "count <= denominator")

    def test_unknown_arm_and_set_are_rejected(self):
        self.assertRejected(self.doc([self.row(arm="old.passive")]), "arm が")
        self.assertRejected(self.doc([self.row(set="negative")]), "set が")

    def test_excluded_needs_reason(self):
        d = self.doc([self.row()])
        d["real_llm"]["excluded"] = [{"case_id": "x", "set": "tuning", "label": "a9", "reason": "", "sources": [self.raw]}]
        self.assertRejected(d, "reason が空")

    def test_unreadable_input_is_exit_2(self):
        code, _ = run("check", str(self.dir / "missing.json"))
        self.assertEqual(code, 2)


class CompareTest(Base):
    def test_pairs_old_and_new_and_lists_one_sided_cases(self):
        d = self.doc([self.row(), self.row(arm="new"), self.row(case_id="tuning-b")],
                     [self.row("real_llm", case_id="tuning-c")])
        path = self.dir / "m.json"
        path.write_text(json.dumps(d, ensure_ascii=False))
        code, out = run("compare", str(path), "--section", "simulated")
        self.assertEqual(code, 0, out)
        self.assertIn("比較 tuning/tuning-a", out)
        self.assertIn("未比較 tuning/tuning-b: old-v1-closeout だけ", out)
        self.assertNotIn("tuning-c", out)  # real_llm の row は simulated の比較に入らない
        pairs = metrics.compare(d, "real_llm")
        self.assertEqual([(s, c, len(o), len(n)) for s, c, o, n in pairs], [("tuning", "tuning-c", 1, 0)])

    def test_compare_refuses_mixed_record(self):
        path = self.dir / "m.json"
        path.write_text(json.dumps(self.doc([self.row(llm_usd=1.0)])))
        code, out = run("compare", str(path), "--section", "simulated")
        self.assertEqual(code, 1, out)


class BaselineTest(unittest.TestCase):
    def test_committed_baseline_passes_check(self):
        code, out = run("check", str(BASELINE))
        self.assertEqual(code, 0, out)

    def test_baseline_has_only_old_arm_and_both_sections(self):
        doc = json.loads(BASELINE.read_text())
        for s in metrics.SECTIONS:
            self.assertTrue(doc[s]["rows"], s)
            self.assertEqual({r["arm"] for r in doc[s]["rows"]}, {"old-v1-closeout"})
        self.assertEqual({r["grader_kind"] for r in doc["real_llm"]["rows"]}, {"real_llm"})
        lh = [r for r in doc["simulated"]["rows"] if r["set"] == "long-horizon"]
        lh_ex = [e for s in metrics.SECTIONS for e in doc[s].get("excluded", []) if e["set"] == "long-horizon"]
        self.assertEqual(len(lh) + len(lh_ex), 44)  # r1-bench の 44 trial を全部 row か除外に置いた

    def test_baseline_is_reproduced_from_raw(self):
        if not metrics.PILOT_ART.is_dir():
            self.skipTest(f"子 8 の artifacts が無い: {metrics.PILOT_ART}")
        fresh = metrics.baseline()
        committed = json.loads(BASELINE.read_text())
        for d in (fresh, committed):
            d.pop("generated_at")
        self.assertEqual(json.loads(json.dumps(fresh, ensure_ascii=False)), committed)


if __name__ == "__main__":
    unittest.main()
