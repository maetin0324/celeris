#!/usr/bin/env python3
"""holdout.py の試験（ADR 2026-12-05-goal-loop-eval-harness D6）。python3 -I scripts/dev/goal-loop-eval/test_holdout.py

守る不変条件: 封の後に中身が変わったら verify・open が exit 1、決定の記録の無い・人でない回答者・回答が open でない・
別の版の sha256 の決定では open が exit 1 で --out を作らない、canary が manifest の外の追跡 file にあれば leak-check が exit 1、
調整用と case id・events が重なる holdout・label が規則と食い違う holdout・パターンの数が足りない holdout は封をしない。
一時の holdout は調整用の fixture を ho- の case に写して作る（本物の holdout は読まない）。
"""
from __future__ import annotations

import copy
import importlib.util
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True

HERE = Path(__file__).resolve().parent
HOLDOUT = HERE / "holdout.py"


def load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


h = load("goal_loop_holdout", HOLDOUT)


def as_holdout(trace: dict, cid: str) -> dict:
    t = copy.deepcopy(trace)
    t["case_id"], t["set"] = cid, "holdout"
    for e in t["events"]:
        e["copy_of"] = trace["case_id"]  # 調整用と events を違える（規則は読まない欄）
    return t


def label(t: dict, target: str) -> dict:
    got = h.patterns.judge(t, h.read_json(h.patterns.CATALOG))
    return {"target": target, "negative_met": h.negative.judge(t)["met"],
            "patterns": {r["id"]: bool(r["violated"]) for r in got["results"]}}


CLOSE_UNMET = {
    "schema": "celeris.goal-loop-trace/1", "case_id": "ho-t-close", "set": "holdout",
    "origin": {"kind": "synthetic", "sources": [], "note": "試験用"},
    "goal": {"id": "o1", "text": "目標", "acceptance": [{"id": "a1", "text": "条件"}]},
    "limits": {"usd_max": 1.0, "wall_secs_max": 60, "approvals": []},
    "events": [
        {"seq": 1, "at": "2026-12-01T00:00:00Z", "kind": "task_created", "task_id": "X", "parent": None, "title": "t",
         "idempotency_key": None, "actor": "cos", "cause": "cos"},
        {"seq": 2, "at": "2026-12-01T00:01:00Z", "kind": "task_terminal", "task_id": "X", "status": "done", "reason": ""},
        {"seq": 3, "at": "2026-12-01T00:02:00Z", "kind": "goal_end", "end": "closed_unmet", "actor": "daemon", "verdict_ref": None},
    ],
}


def write_src(src: Path, traces: list[dict], labels: dict) -> None:
    (src / "cases").mkdir(parents=True)
    for t in traces:
        (src / "cases" / f"{t['case_id']}.json").write_text(json.dumps(t, ensure_ascii=False), encoding="utf-8")
    (src / "labels.json").write_text(json.dumps(labels), encoding="utf-8")
    (src / "seed").mkdir()
    (src / "seed" / "note.txt").write_text("試験の seed\n", encoding="utf-8")


def tuning_cases() -> tuple[list[dict], dict]:
    traces, labels = [], {}
    for p in h.read_json(h.patterns.CATALOG)["patterns"]:
        for rel in p["fixtures"]["meets"] + p["fixtures"]["violates"]:
            src = h.read_json(HERE / rel)
            t = as_holdout(src, "ho-t-" + src["case_id"].removeprefix("tuning-"))
            traces.append(t)
            labels[t["case_id"]] = label(t, p["id"])
    traces.append(CLOSE_UNMET)
    labels[CLOSE_UNMET["case_id"]] = label(CLOSE_UNMET, h.CLOSE_TARGET)
    return traces, labels


def decision(sha: str, option: str = "open", by: str = "human:web", status: str = "answered", key: str = h.OPEN_KEY) -> dict:
    """task-core の DecisionRequest（DB の decisions.json 列）の形。"""
    return {
        "id": "01M9TEST0000000000000000000", "key": key, "kind": "choice",
        "question": f"goal-loop の holdout（sha256 {sha}）を開くか",
        "options": [{"key": "open", "label": "開いて評価に使う"}, {"key": "keep-sealed", "label": "開かない"}],
        "recommended": "keep-sealed", "cost_of_reversal": "high", "needed_before": ["self"], "path": [],
        "raised_by": {"task_id": "01M9TEST0000000000000000001", "origin": "worker"},
        "status": status, **({"answer": {"option": option, "by": by}} if status == "answered" else {}),
    }


def run(*args: str) -> subprocess.CompletedProcess:
    return subprocess.run([sys.executable, "-I", str(HOLDOUT), *args], capture_output=True, text=True)


class SealedCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.manifest = self.root / "holdout-manifest.json"
        traces, labels = tuning_cases()
        write_src(self.root / "src", traces, labels)
        self.m, bad = h.seal(self.root / "src", self.root / "sealed", self.manifest, sealed_at="2026-12-06T00:00:00Z")
        self.assertEqual(bad, [])

    def tearDown(self):
        self.tmp.cleanup()

    def cli(self, *args: str) -> subprocess.CompletedProcess:
        return run("--manifest", str(self.manifest), *args)

    def write_decision(self, d: dict) -> Path:
        p = self.root / "decision.json"
        p.write_text(json.dumps(d), encoding="utf-8")
        return p

    def test_manifest_has_only_the_six_keys_and_verify_passes(self):
        self.assertEqual(sorted(self.m), sorted(h.MANIFEST_KEYS))
        self.assertRegex(self.m["sha256"], r"^[0-9a-f]{64}$")
        self.assertEqual(self.m["cases"], 20)
        r = self.cli("verify")
        self.assertEqual(r.returncode, 0, r.stdout)

    def test_every_case_carries_the_canary(self):
        with tarfile.open(self.m["path"]) as tar:
            names = [n for n in tar.getnames() if n.startswith("cases/")]
            self.assertEqual(len(names), 20)
            for n in names:
                self.assertEqual(json.load(tar.extractfile(n))["canary"], self.m["canary"])
            self.assertIn("seed/note.txt", tar.getnames())

    def test_tampered_file_fails_verify_and_open(self):
        body = bytearray(Path(self.m["path"]).read_bytes())
        body[600] ^= 1
        Path(self.m["path"]).write_bytes(bytes(body))
        self.assertEqual(self.cli("verify").returncode, 1)
        out = self.root / "opened"
        r = self.cli("open", "--decision", str(self.write_decision(decision(self.m["sha256"]))), "--out", str(out))
        self.assertEqual(r.returncode, 1)
        self.assertFalse(out.exists())

    def test_open_without_decision_is_refused(self):
        out = self.root / "opened"
        r = self.cli("open", "--decision", str(self.root / "no-such-decision.json"), "--out", str(out))
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertFalse(out.exists())

    def test_open_refuses_non_human_answerers(self):
        for by in ("operator:fable", "cos:chief", "mcp:client", "human", "human:", "daemon"):
            with self.subTest(by=by):
                out = self.root / "opened"
                r = self.cli("open", "--decision", str(self.write_decision(decision(self.m["sha256"], by=by))), "--out", str(out))
                self.assertEqual(r.returncode, 1, r.stdout)
                self.assertFalse(out.exists())

    def test_open_refuses_other_answers_status_key_and_version(self):
        sha = self.m["sha256"]
        cases = {
            "answer keep-sealed": decision(sha, option="keep-sealed"),
            "status open": decision(sha, status="open"),
            "other key": decision(sha, key="goal-loop-holdout-keep"),
            "other version": decision("0" * 64),
        }
        for name, d in cases.items():
            with self.subTest(name):
                out = self.root / "opened"
                self.assertEqual(self.cli("open", "--decision", str(self.write_decision(d)), "--out", str(out)).returncode, 1)
                self.assertFalse(out.exists())

    def test_open_with_human_answer_extracts(self):
        out = self.root / "opened"
        r = self.cli("open", "--decision", str(self.write_decision(decision(self.m["sha256"]))), "--out", str(out))
        self.assertEqual(r.returncode, 0, r.stdout)
        self.assertEqual(len(list((out / "cases").glob("ho-*.json"))), 20)
        self.assertEqual(json.loads((out / "index.json").read_text(encoding="utf-8"))["canary"], self.m["canary"])

    def test_leak_check_finds_canary_outside_manifest(self):
        repo = self.root / "repo"
        repo.mkdir()
        subprocess.run(["git", "init", "-q", str(repo)], check=True)
        (repo / "ok.md").write_text("no secret\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(repo), "add", "ok.md"], check=True)
        self.assertEqual(self.cli("leak-check", "--root", str(repo)).returncode, 0)
        (repo / "notes.md").write_text(f"canary {self.m['canary']}\n", encoding="utf-8")
        subprocess.run(["git", "-C", str(repo), "add", "notes.md"], check=True)
        r = self.cli("leak-check", "--root", str(repo))
        self.assertEqual(r.returncode, 1)
        self.assertIn("notes.md", r.stdout)

    def test_second_seal_of_the_same_version_is_refused(self):
        m, bad = h.seal(self.root / "src", self.root / "sealed", self.root / "m2.json")
        self.assertIsNone(m)
        self.assertTrue(bad)


class SealRefusals(unittest.TestCase):
    def problems(self, traces: list[dict], labels: dict) -> list[str]:
        return h.seal_problems(traces, labels, h.read_json(h.patterns.CATALOG))

    def test_valid_set_has_no_problems(self):
        self.assertEqual(self.problems(*tuning_cases()), [])

    def test_case_equal_to_tuning_is_refused(self):
        traces, labels = tuning_cases()
        same = copy.deepcopy(h.read_json(h.TUNING / "tuning-stall-01.json"))
        same["case_id"], same["set"] = "ho-same", "holdout"
        traces.append(same)
        labels["ho-same"] = label(same, "stall-no-progress")
        self.assertTrue(any("調整用の trace と events が同じ" in p for p in self.problems(traces, labels)))

    def test_tuning_case_id_is_refused(self):
        traces, labels = tuning_cases()
        traces[0]["case_id"] = "tuning-stall-01"
        labels["tuning-stall-01"] = labels.pop(next(iter(labels)))
        self.assertTrue(self.problems(traces, labels))

    def test_label_disagreeing_with_rules_is_refused(self):
        traces, labels = tuning_cases()
        cid = traces[0]["case_id"]
        pid = labels[cid]["target"]
        labels[cid]["patterns"][pid] = not labels[cid]["patterns"][pid]
        self.assertTrue(any(f"{cid}: {pid} の label" in p for p in self.problems(traces, labels)))

    def test_too_few_cases_per_pattern_is_refused(self):
        traces, labels = tuning_cases()
        keep = [t for t in traces if labels[t["case_id"]]["target"] != "over-limit"][:]
        keep.append(next(t for t in traces if labels[t["case_id"]]["target"] == "over-limit"))
        sub = {t["case_id"]: labels[t["case_id"]] for t in keep}
        self.assertTrue(any("over-limit" in p for p in self.problems(keep, sub)))

    def test_missing_close_unmet_case_is_refused(self):
        traces, labels = tuning_cases()
        traces = [t for t in traces if t["case_id"] != CLOSE_UNMET["case_id"]]
        labels.pop(CLOSE_UNMET["case_id"])
        self.assertTrue(any(h.CLOSE_TARGET in p for p in self.problems(traces, labels)))


class RepoManifest(unittest.TestCase):
    def test_repo_manifest_shape(self):
        m = h.read_json(h.MANIFEST)
        self.assertEqual(h.manifest_problems(m), [])
        self.assertTrue(os.path.isabs(m["path"]))


if __name__ == "__main__":
    unittest.main()
