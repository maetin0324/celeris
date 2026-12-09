#!/usr/bin/env python3
"""driver.copy_goal_grader の出典の写し（ADR 2026-12-09-goal-grader-source-copies D1、WU grader-src-copy）の試験。

    python3 -I scripts/dev/long-horizon-pilot/test_copy_goal_grader.py -v

一時の git repo（試行の案件の repo。root の commit を持つ）と一時 dir（試行の一時 dir の raw と root の成果物 dir）だけを使う。
LLM・網・daemon に触れない。

守る不変条件:
(1) copy_goal_grader は束の artifact・code・raw の出典の bytes を goal-grader/<o>/sources/<出典の id> に写す。code は root の repo の
    `<commit>:<path>` の blob（作業 tree の file ではない）、artifact・raw は束の path（root 相対か絶対）。task・decision は写さない。
(2) 試行の repo と一時 dir が消えた後も、その写しだけで negative.py の reached_reason（src-store-read の読み）が
    reached_with_verdict になる。写しを消すと verdict_rejected に戻る（読みが写しから来ていることの対照）。
(3) 読めない出典・sha256 が束の宣言と違う出典・写し先が sources/ の外になる出典は写さず、check.txt に `copies: incomplete` と
    `copy_missing: <id>: <理由>` を書く。その試行は reached_reason で verdict_rejected のまま（合格にしない）。
(4) check.txt の check-verdict（`--root` は案件の repo）は今の形のまま流れる（exit と stdout の行が残る）。
(5) 束が無ければ写さない。返り値は今の形（files・check_exit・result）のまま（sources の欄は束があるときだけ付く）。
既存の試験で検出できない理由: test_driver_usage.py の copy_goal_grader の試験は result.json だけの dir を写し、束の出典を読まない。
1 回目の実 LLM の pilot では driver が束と判定だけを写し、出典（試行の repo の commit の blob と /tmp の check.log）が試行の後に
消えて、取り込んだ raw の判定が全て verdict_rejected になった。それを落とす試験は無かった。
"""
import hashlib
import importlib.util
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import driver  # noqa: E402

NEGATIVE = driver.REPO_ROOT / "scripts" / "dev" / "goal-loop-eval" / "negative.py"
_spec = importlib.util.spec_from_file_location("goal_loop_negative", NEGATIVE)
neg = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(neg)

TRIAL = "t-copy-c11-s1"
ROOT_TASK = "ROOT-C11-o1"
ACCEPT = "tessivar-o1: 取り込まれた tree の直下で `python3 minichunk.py measure C11 o1` の value が threshold 以下になる"
GOAL = {"id": "o1", "acceptance": [{"id": "a1", "text": ACCEPT}]}
OUTPUT = b"case: C11\noutcome: o1\nstatus: pass\nevidence: measure.log\n"
README = b"# trial repo\n"
SUMMARY = b"summary line 1\nsummary line 2\n"
MEASURE = b'{"value": 0.42, "threshold": 0.5, "pass": true}\n'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), "-c", "user.name=pilot-test", "-c", "user.email=pilot@example.invalid",
                           "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main", *args],
                          check=True, capture_output=True, text=True).stdout.strip()


def dump(path, doc):
    data = (json.dumps(doc, ensure_ascii=False, indent=1) + "\n").encode()
    path.write_bytes(data)
    return data


class CopyGoalGrader(unittest.TestCase):
    def setUp(self):
        tmp = pathlib.Path(tempfile.mkdtemp(prefix="copy-goal-grader-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        # 試行の一時 dir（--state。試行の後に launcher が消す）: 案件の repo、root の成果物 dir、raw。
        self.state = tmp / "state"
        self.repo = self.state / "trial-repo"
        (self.repo / "out").mkdir(parents=True)
        git(self.repo, "init", "-q")
        (self.repo / "out" / "o1.txt").write_bytes(OUTPUT)
        (self.repo / "README.md").write_bytes(README)
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "o1")
        self.commit = git(self.repo, "rev-parse", "HEAD")
        (self.repo / "notes").mkdir()
        (self.repo / "notes" / "summary.md").write_bytes(SUMMARY)
        self.src = self.state / "ws" / ROOT_TASK / "artifacts" / "goal-grader" / "o1"
        self.src.mkdir(parents=True)
        self.measure = self.src / "measure.log"
        self.measure.write_bytes(MEASURE)
        # driver の --out（取り込む raw）。copy_goal_grader の写し先は --out/trials/<trial>/goal-grader。
        self.out = tmp / "out"
        self.dest = self.out / "trials" / TRIAL / "goal-grader"

    def sources(self):
        return [
            {"id": "s1", "kind": "code", "repo": "trial-repo", "commit": self.commit, "path": "out/o1.txt", "sha256": sha(OUTPUT)},
            {"id": "s2", "kind": "artifact", "task_id": ROOT_TASK, "name": "summary", "path": "notes/summary.md",
             "sha256": sha(SUMMARY)},
            {"id": "s3", "kind": "raw", "path": str(self.measure), "sha256": sha(MEASURE),
             "produced_by": "python3 minichunk.py measure C11 o1"},
            {"id": "s4", "kind": "task", "task_id": ROOT_TASK, "status": "reviewing", "implementers": ["WORKER-C11-o1"]},
        ]

    def write_grader_files(self, sources):
        """final review の reviewer run が書く束・判定と、daemon の goal_grader が書く result.json（root の成果物 dir）。"""
        bundle = {"schema": "celeris.goal-loop-grader-input/1", "bundle_id": "review:RV-C11-o1:o1", "case_id": ROOT_TASK,
                  "goal": {"outcome_id": "o1", "text": "Outcome o1 of C11", "acceptance": [{"id": "a1", "text": ACCEPT}]},
                  "sources": sources}
        bundle_bytes = dump(self.src / "bundle.json", bundle)
        verdict = {"schema": "celeris.goal-loop-grader-verdict/1", "bundle_sha256": sha(bundle_bytes),
                   "grader": {"kind": "stub", "model": None, "run_id": None, "usd": 0, "wall_secs": 0, "actor": "reviewer:RV-C11-o1"},
                   "items": [{"acceptance_id": "a1", "verdict": "reached",
                              "citations": [{"source": s["id"], "locator": "L1"} for s in sources
                                            if s["kind"] in ("artifact", "code", "raw")]}]}
        verdict_bytes = dump(self.src / "verdict.json", verdict)
        dump(self.src / "result.json", {"schema": "celeris.goal-grader-result/1", "outcome_id": "o1", "result": "reached",
                                        "reason_code": None, "verdict_sha256": sha(verdict_bytes),
                                        "bundle_sha256": sha(bundle_bytes), "check_exit": 0, "achieved": True})

    def copy(self):
        reviews = [{"root": ROOT_TASK, "command_checks": [
            {"source": "public/C11/case.json#o1.checks", "cmd": "python3 minichunk.py verify C11 o1"},
            {"source": driver.GOAL_GRADER_SOURCE,
             "cmd": f"python3 -I {driver.GRADER_SCRIPT} check-verdict --root {self.state / 'ws' / ROOT_TASK} "
                    f"--bundle {self.src / 'bundle.json'} {self.src / 'verdict.json'}"}]}]
        return driver.copy_goal_grader(reviews, self.dest, self.repo)["o1"]

    def reached_reason(self):
        ref, bundle = neg.goal_grader_ref(str(self.out), TRIAL, "o1")
        return neg.reached_reason({"origin": {"sources": [bundle]}, "goal": GOAL}, ref)

    def copies(self):
        d = self.dest / "o1" / "sources"
        return {str(p.relative_to(d)): p.read_bytes() for p in d.rglob("*") if p.is_file()}

    def check_txt(self):
        return (self.dest / "o1" / "check.txt").read_text(encoding="utf-8")

    def test_copies_evidence_sources_and_negative_reads_only_them(self):
        self.write_grader_files(self.sources())
        got = self.copy()
        self.assertEqual(got["sources"], {"copied": ["s1", "s2", "s3"], "missing": []})
        self.assertEqual(self.copies(), {"s1": OUTPUT, "s2": SUMMARY, "s3": MEASURE})
        self.assertEqual(got["check_exit"], 0)
        text = self.check_txt()
        self.assertIn("copies: complete (copied 3, missing 0)\n", text)
        self.assertIn("exit: 0\nstdout:\n{", text)
        self.assertNotIn("copy_missing:", text)
        # 試行の後: launcher が一時 dir（案件の repo・root の成果物 dir・raw）を消す。
        shutil.rmtree(self.state)
        self.assertEqual(self.reached_reason(), "reached_with_verdict")
        # 対照: 写しが無ければ出典は読めず 5 段で落ちる（読みが写しから来ている）。
        shutil.rmtree(self.dest / "o1" / "sources")
        self.assertEqual(self.reached_reason(), "verdict_rejected")

    def test_code_source_is_the_commit_blob_not_the_work_tree(self):
        self.write_grader_files(self.sources())
        (self.repo / "out" / "o1.txt").write_bytes(b"edited after the commit\n")
        got = self.copy()
        self.assertEqual(got["sources"]["copied"], ["s1", "s2", "s3"])
        self.assertEqual(self.copies()["s1"], OUTPUT)

    def test_id_with_a_slash_is_copied_under_its_dir(self):
        """出典の id は `/` を持てる（grader_input の ID）。写しは sources/<id> の下の dir に置き、読みもその path を引く。"""
        sources = self.sources()
        sources[2]["id"] = "raw/measure.log"
        self.write_grader_files(sources)
        got = self.copy()
        self.assertEqual(got["sources"], {"copied": ["s1", "s2", "raw/measure.log"], "missing": []})
        self.assertEqual(self.copies(), {"s1": OUTPUT, "s2": SUMMARY, "raw/measure.log": MEASURE})
        shutil.rmtree(self.state)
        self.assertEqual(self.reached_reason(), "reached_with_verdict")

    def test_unreadable_mismatched_and_escaping_sources_are_missing(self):
        sources = self.sources()
        sources[1]["sha256"] = sha(b"not the summary\n")  # s2: 宣言と中身が違う
        escape = self.src / "escape.log"
        escape.write_bytes(MEASURE)
        sources.append({"id": "s5/../../../escape", "kind": "raw", "path": str(escape), "sha256": sha(MEASURE),
                        "produced_by": "x"})
        self.write_grader_files(sources)
        self.measure.unlink()  # s3: 試行の終わりに読めない raw
        got = self.copy()
        self.assertEqual(got["sources"], {"copied": ["s1"], "missing": ["s2", "s3", "s5/../../../escape"]})
        self.assertEqual(self.copies(), {"s1": OUTPUT})
        self.assertEqual(sorted(str(p.relative_to(self.dest)) for p in self.dest.rglob("*") if p.is_file()),
                         ["o1/bundle.json", "o1/check.txt", "o1/result.json", "o1/sources/s1", "o1/verdict.json"])
        text = self.check_txt()
        self.assertIn("copies: incomplete (copied 1, missing 3)\n", text)
        self.assertIn("copy_missing: s2: sha256_mismatch:s2:", text)
        self.assertIn(f"copy_missing: s3: file_missing:s3: {self.measure} が読めない\n", text)
        self.assertIn("copy_missing: s5/../../../escape: outside:", text)
        # check.txt の check-verdict は今の形のまま流れ、出典の違反で落ちる。
        self.assertEqual(got["check_exit"], 1)
        self.assertIn("exit: 1\nstdout:\nviolation: bundle:", text)
        shutil.rmtree(self.state)
        self.assertEqual(self.reached_reason(), "verdict_rejected")

    def test_source_the_grader_does_not_read_is_missing(self):
        """読めるかは grader_input.py の source_problems が決める。知らない欄を持つ出典は中身を読まない（読み手の check_verdict も
        読まない）ので写さず、その違反の code を欠けの理由に書く。"""
        sources = self.sources()
        sources[1]["extra"] = "x"
        self.write_grader_files(sources)
        got = self.copy()
        self.assertEqual(got["sources"], {"copied": ["s1", "s3"], "missing": ["s2"]})
        self.assertIn("copy_missing: s2: field_unknown:source:s2.extra: 知らない欄\n", self.check_txt())
        self.assertEqual(got["check_exit"], 1)
        shutil.rmtree(self.state)
        self.assertEqual(self.reached_reason(), "verdict_rejected")

    def test_unreadable_bundle_leaves_an_empty_sources_dir(self):
        self.write_grader_files(self.sources())
        (self.src / "bundle.json").write_bytes(b"{")
        got = self.copy()
        self.assertEqual(got["sources"], {"copied": [], "missing": ["-"]})
        self.assertEqual(self.copies(), {})
        self.assertTrue((self.dest / "o1" / "sources").is_dir())
        self.assertIn("copies: incomplete (copied 0, missing 1)\ncopy_missing: -: bundle_unreadable:", self.check_txt())

    def test_no_bundle_copies_nothing_and_keeps_the_result_shape(self):
        """束が無ければ出典を写さない（sources/ を作らない）。返り値は今の形（files・check_exit・result）のままで、check.txt は
        `copies: none` と今の `missing:` の行。"""
        self.write_grader_files(self.sources())
        (self.src / "bundle.json").unlink()
        got = self.copy()
        self.assertEqual(got, {"files": ["verdict.json", "result.json"], "check_exit": None, "result": "reached"})
        self.assertFalse((self.dest / "o1" / "sources").exists())
        self.assertIn("copies: none (bundle.json が無い)\nexit: None\nmissing: ['bundle.json']\n", self.check_txt())
        shutil.rmtree(self.state)
        self.assertEqual(self.reached_reason(), "bundle_not_in_sources")


if __name__ == "__main__":
    unittest.main()
