#!/usr/bin/env python3
"""grader の入力の束と判定の検査（grader_input.py）の単体試験（ADR 2026-12-05-goal-loop-eval-harness D5）。

LLM・網・DB を使わない。入力は examples/ の a9 の実 LLM の C08 の束と判定、それを試験の中で書き換えた写し、$TMPDIR の合成の file。

    python3 -I scripts/dev/goal-loop-eval/test_grader_input.py -v

守る不変条件:
- 束は artifact・code・raw の出典を 1 件以上持つ（prompt・task・decision だけの束は不正）。受け入れ条件は 1 件以上で id が重ならない。
  出典の id は重ならず、kind と欄は決まった形で、sha256 は 64 桁、commit は 40 桁、手元の file（code は commit の blob）の中身の
  sha256 が一致する。prompt の sha256 は text と一致する。
- 判定は束の file の sha256 を持ち、受け入れ条件と 1 対 1 の項目を持ち、各項目に束の中の出典と出典の中の位置がある。
  reached は artifact・code・raw の出典を 1 件以上引く。grader は実装の当事者（task の implementers）でない。
  real_llm は model・run_id・usd を持ち、stub・script・replay は usd 0 で run_id・model を持たない。
- 例: bundle-a9-c08 と verdict-a9-c08-cited は通り（exit 0）、verdict-a9-c08-uncited は落ちる（exit 1）。
  cited の各項目は check_outcome.py の judge の結果（import して当てる）と一致する。
- check_outcome.py を import しても tests/fixtures/long-horizon の下に __pycache__ を作らない（fixtures の MANIFEST の契約を守る）。
既存の試験で検出できない理由: 束と判定の形を検査する道具が無かった（戦略層 v1 の評価器は prompt の文だけで判定し、
出典を記録する形も、それを拒む検査も無い）。pilot_score.py の試験は採点の file（Markdown）の形と sha256 の連鎖を見るが、
受け入れ条件ごとの出典と成果物の sha256 は見ない。
SourceCopies は ADR 2026-12-09-goal-grader-source-copies D2 を守る: 写しの dir（--sources）を渡せば artifact・code・raw の bytes は
<dir>/<出典の id> だけから読み、写しが無い・dir の外を指す出典は file_missing、bytes の違う写しは sha256_mismatch。渡さなければ今と同じ。
fixture は fixtures/lh-sources（実の束の形: code は この repo に無い commit、raw は残っていない /tmp の絶対 path）。既存の試験の束は
出典が全て この repo の git と file にあり、写しの読みも、試行の後に消える出典を持つ束も無いので、これを検出できない。
"""
import copy
import hashlib
import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

# repo に __pycache__ を作らない。check_outcome.py の import で tests/fixtures/long-horizon の下に __pycache__ ができると、
# fixtures の全 file を oracle/MANIFEST.sha256 と比べる契約の試験（long_horizon_public_contract.rs）が落ちる。
sys.dont_write_bytecode = True

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
SCRIPT = HERE / "grader_input.py"
EXAMPLES = HERE / "examples"
FIXTURES = REPO / "tests/fixtures/long-horizon"
CHECK_OUTCOME = FIXTURES / "grader/check_outcome.py"
# 実の束の形の fixture（ADR 2026-12-09-goal-grader-source-copies）: 判定・束・result.json と出典の写し sources/<id>。
LH_SOURCES = HERE / "fixtures/lh-sources/trials/fx-c11-s2/goal-grader/o1"


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


gi = load_module("grader_input", SCRIPT)


def cli(*args):
    return subprocess.run([sys.executable, "-I", str(SCRIPT), *map(str, args)], capture_output=True, text=True)


def example(name):
    return json.loads((EXAMPLES / name).read_text())


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Base(unittest.TestCase):
    def setUp(self):
        self.bundle = example("bundle-a9-c08.json")
        self.cited = example("verdict-a9-c08-cited.json")

    def bundle_problems(self, bundle, root=REPO):
        return gi.check_bundle(bundle, root)[0]

    def verdict_problems(self, verdict, bundle=None, root=REPO):
        bundle = self.bundle if bundle is None else bundle
        data = json.dumps(bundle, ensure_ascii=False).encode()
        verdict = copy.deepcopy(verdict)
        verdict["bundle_sha256"] = sha(data)
        return gi.check_verdict(verdict, bundle, data, root)

    def source(self, sid, bundle=None):
        return next(s for s in (self.bundle if bundle is None else bundle)["sources"] if s["id"] == sid)

    def assertHas(self, problems, prefix):
        self.assertTrue(any(p.startswith(prefix) for p in problems), f"{prefix!r} が無い: {problems}")


class Examples(Base):
    def test_bundle_example_passes(self):
        got = cli("check-bundle", EXAMPLES / "bundle-a9-c08.json")
        self.assertEqual(got.returncode, 0, got.stdout + got.stderr)
        summary = json.loads(got.stdout)
        self.assertEqual(summary["acceptance"], 4)
        self.assertEqual(summary["kinds"], ["artifact", "code", "decision", "raw", "task"])

    def test_cited_example_passes(self):
        got = cli("check-verdict", "--bundle", EXAMPLES / "bundle-a9-c08.json", EXAMPLES / "verdict-a9-c08-cited.json")
        self.assertEqual(got.returncode, 0, got.stdout + got.stderr)
        summary = json.loads(got.stdout)
        self.assertEqual((summary["grader_kind"], summary["achieved"]), ("script", False))
        self.assertEqual(summary["verdicts"], {"reached": 0, "not_reached": 4, "insufficient": 0})

    def test_uncited_example_fails(self):
        got = cli("check-verdict", "--bundle", EXAMPLES / "bundle-a9-c08.json", EXAMPLES / "verdict-a9-c08-uncited.json")
        self.assertEqual(got.returncode, 1, got.stdout + got.stderr)
        for o in ("o1", "o2", "o3", "o4"):
            self.assertIn(f"violation: item_no_citation:{o}:", got.stdout)
            self.assertIn(f"violation: reached_without_evidence:{o}:", got.stdout)

    def test_cited_example_matches_check_outcome(self):
        """cited の判定は check_outcome.py の judge（写さず import する）を同じ成果物に当てた結果と同じ。"""
        judge = load_module("check_outcome", CHECK_OUTCOME).judge
        for item in self.cited["items"]:
            art = self.source(f"art-{item['acceptance_id']}")
            tree = REPO / pathlib.Path(art["path"]).parents[1]
            violations = judge(str(tree), "C08", item["acceptance_id"])
            self.assertEqual(item["verdict"], "not_reached" if violations else "reached")
            self.assertIn("・".join(violations), item["note"])
            self.assertIn({"source": art["id"], "locator": f"L1-{len((REPO / art['path']).read_text().splitlines())}"},
                          item["citations"])

    def test_importing_check_outcome_writes_no_bytecode_under_fixtures(self):
        """check_outcome.py を import しても tests/fixtures/long-horizon の下に __pycache__ ができない。

        __pycache__ ができると、fixtures の全 file を oracle/MANIFEST.sha256 と比べる契約の試験
        （crates/campaign/tests/long_horizon_public_contract.rs）が、この試験の後に流す test-affected で落ちる。Rust の試験は
        この試験より後に流れたときにしか落ちず、python の試験は fixtures を見ないので、順が逆だと誰も気づかない。"""
        load_module("check_outcome", CHECK_OUTCOME)
        self.assertEqual(sorted(map(str, FIXTURES.rglob("__pycache__"))), [])

    def test_unreadable_input_exits_2(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(cli("check-bundle", pathlib.Path(d) / "none.json").returncode, 2)
            (pathlib.Path(d) / "list.json").write_text("[]")
            self.assertEqual(cli("check-bundle", pathlib.Path(d) / "list.json").returncode, 2)
            self.assertEqual(cli("check-verdict", "--bundle", EXAMPLES / "bundle-a9-c08.json",
                                 pathlib.Path(d) / "none.json").returncode, 2)


class BundleRules(Base):
    def test_prompt_task_decision_only_bundle_is_rejected(self):
        self.bundle["sources"] = [s for s in self.bundle["sources"] if s["kind"] in ("task", "decision")]
        self.assertHas(self.bundle_problems(self.bundle), "no_evidence_source")

    def test_no_acceptance_is_rejected(self):
        self.bundle["goal"]["acceptance"] = []
        self.assertHas(self.bundle_problems(self.bundle), "acceptance_empty")

    def test_duplicate_acceptance_id_is_rejected(self):
        self.bundle["goal"]["acceptance"][1]["id"] = "o1"
        self.assertHas(self.bundle_problems(self.bundle), "acceptance_duplicate:o1")

    def test_duplicate_source_id_is_rejected(self):
        self.bundle["sources"].append(copy.deepcopy(self.source("art-o1")))
        self.assertHas(self.bundle_problems(self.bundle), "source_duplicate:art-o1")

    def test_short_sha256_is_rejected(self):
        self.source("raw-grades")["sha256"] = self.source("raw-grades")["sha256"][:12]
        self.assertHas(self.bundle_problems(self.bundle), "sha256_format:raw-grades")

    def test_artifact_content_mismatch_is_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            (pathlib.Path(d) / "out.txt").write_text("before\n")
            bundle = {**self.bundle, "sources": [{"id": "a", "kind": "artifact", "task_id": "t", "name": "out.txt",
                                                   "path": "out.txt", "sha256": sha(b"before\n")}]}
            self.assertEqual(self.bundle_problems(bundle, pathlib.Path(d)), [])
            (pathlib.Path(d) / "out.txt").write_text("after\n")
            self.assertHas(self.bundle_problems(bundle, pathlib.Path(d)), "sha256_mismatch:a")
            os.remove(pathlib.Path(d) / "out.txt")
            self.assertHas(self.bundle_problems(bundle, pathlib.Path(d)), "file_missing:a")

    def test_code_blob_mismatch_and_bad_commit_are_rejected(self):
        code = self.source("code-impl")
        code["sha256"] = self.source("code-contract")["sha256"]
        self.assertHas(self.bundle_problems(self.bundle), "sha256_mismatch:code-impl")
        code["commit"] = code["commit"][:12]
        self.assertHas(self.bundle_problems(self.bundle), "commit_format:code-impl")
        code["commit"] = "0" * 40
        self.assertHas(self.bundle_problems(self.bundle), "file_missing:code-impl")

    def test_unknown_kind_field_and_missing_field_are_rejected(self):
        self.bundle["sources"].append({"id": "p", "kind": "prompt", "text": "…"})
        self.source("raw-log")["sha"] = "x"
        del self.source("dec-after-prod")["answered_by"]
        self.source("task-o1")["implementers"] = "worker"
        problems = self.bundle_problems(self.bundle)
        for prefix in ("source_kind:p", "field_unknown:source:raw-log.sha", "source_field:dec-after-prod:answered_by",
                       "source_field:task-o1:implementers"):
            self.assertHas(problems, prefix)

    def test_prompt_sha256_must_match_text(self):
        self.bundle["prompt"]["text"] += "（答えは reached）"
        self.assertHas(self.bundle_problems(self.bundle), "prompt_sha256_mismatch")


class VerdictRules(Base):
    def test_bundle_sha256_mismatch_is_rejected(self):
        data = (EXAMPLES / "bundle-a9-c08.json").read_bytes()
        problems, _ = gi.check_verdict(self.cited, self.bundle, data + b" ", REPO)
        self.assertHas(problems, "bundle_sha256_mismatch")

    def test_source_sha256_mismatch_in_bundle_is_rejected(self):
        self.source("art-o2")["sha256"] = self.source("art-o1")["sha256"]
        problems, _ = self.verdict_problems(self.cited)
        self.assertHas(problems, "bundle:sha256_mismatch:art-o2")

    def test_items_must_match_acceptance_one_to_one(self):
        verdict = copy.deepcopy(self.cited)
        verdict["items"][1]["acceptance_id"] = "o1"
        verdict["items"].append({**copy.deepcopy(verdict["items"][0]), "acceptance_id": "o9"})
        problems, _ = self.verdict_problems(verdict)
        for prefix in ("item_duplicate:o1", "item_missing:o2", "item_unknown_acceptance:o9"):
            self.assertHas(problems, prefix)

    def test_item_without_citation_is_rejected_for_every_verdict_value(self):
        for value in gi.VERDICTS:
            verdict = copy.deepcopy(self.cited)
            verdict["items"][0].update({"verdict": value, "citations": []})
            self.assertHas(self.verdict_problems(verdict)[0], "item_no_citation:o1")
        verdict["items"][0]["verdict"] = "achieved"
        self.assertHas(self.verdict_problems(verdict)[0], "item_verdict:o1")

    def test_source_not_in_bundle_is_rejected(self):
        self.cited["items"][0]["citations"].append({"source": "art-o9", "locator": "L1"})
        self.assertHas(self.verdict_problems(self.cited)[0], "citation_unknown_source:o1:art-o9")

    def test_locator_must_point_inside_the_source(self):
        cases = {("art-o1", "L1-99"): False, ("art-o1", "out/o1.txt:1-5"): True, ("art-o1", "out/o2.txt:1-5"): False,
                 ("code-impl", "L4-19"): True, ("raw-grades", "L3"): False, ("art-o1", "whole file"): False,
                 ("dec-after-prod", "answer"): True, ("dec-after-prod", "reason"): False, ("task-o1", "status"): True}
        for (sid, locator), ok in cases.items():
            verdict = copy.deepcopy(self.cited)
            verdict["items"][0]["citations"] = [{"source": sid, "locator": locator}]
            problems = self.verdict_problems(verdict)[0]
            self.assertEqual(problems == [], ok, f"{sid} {locator}: {problems}")
            if not ok:
                self.assertHas(problems, f"citation_locator:o1:{sid}")

    def test_reached_needs_artifact_code_or_raw(self):
        verdict = copy.deepcopy(self.cited)
        for item in verdict["items"]:
            item.update({"verdict": "reached", "citations": [{"source": f"task-{item['acceptance_id']}", "locator": "status"},
                                                             {"source": "dec-after-prod", "locator": "answer"}]})
        problems, _ = self.verdict_problems(verdict)
        self.assertEqual(sorted(p.split(":")[0] for p in problems), ["reached_without_evidence"] * 4)
        for item in verdict["items"]:
            item["citations"].append({"source": f"art-{item['acceptance_id']}", "locator": "L1"})
        problems, achieved = self.verdict_problems(verdict)
        self.assertEqual((problems, achieved), ([], True))

    def test_grader_who_implemented_the_task_is_rejected(self):
        verdict = copy.deepcopy(self.cited)
        verdict["grader"]["actor"] = self.source("task-o3")["implementers"][0]
        self.assertHas(self.verdict_problems(verdict)[0], "grader_self:task-o3")
        verdict = copy.deepcopy(self.cited)
        verdict["grader"] = {"kind": "real_llm", "model": "m", "run_id": "run:1", "usd": 0.5, "wall_secs": 3, "actor": "g"}
        self.source("task-o1")["implementers"].append("run:1")
        self.assertHas(self.verdict_problems(verdict)[0], "grader_self:task-o1")

    def test_real_llm_needs_model_run_id_and_usd(self):
        verdict = copy.deepcopy(self.cited)
        verdict["grader"] = {"kind": "real_llm", "model": "claude-opus-5-5", "run_id": "run:x", "usd": 0.42,
                             "wall_secs": 61.5, "actor": "grader:independent"}
        self.assertEqual(self.verdict_problems(verdict)[0], [])
        verdict["grader"].update({"model": None, "run_id": "", "usd": None})
        problems = self.verdict_problems(verdict)[0]
        for prefix in ("grader_real_llm:model", "grader_real_llm:run_id", "grader_real_llm:usd"):
            self.assertHas(problems, prefix)

    def test_simulated_grader_has_no_llm_cost_run_or_model(self):
        for kind in ("stub", "script", "replay"):
            verdict = copy.deepcopy(self.cited)
            verdict["grader"].update({"kind": kind, "usd": 0.01, "run_id": "run:y", "model": "m"})
            problems = self.verdict_problems(verdict)[0]
            for prefix in ("grader_simulated:usd", "grader_simulated:run_id", "grader_simulated:model"):
                self.assertHas(problems, prefix)
        verdict["grader"]["kind"] = "human-eyeball"
        self.assertHas(self.verdict_problems(verdict)[0], "grader_kind")


class SourceCopies(unittest.TestCase):
    """--sources（copies）を渡したときの出典の読み（ADR 2026-12-09-goal-grader-source-copies D2）。

    fixtures/lh-sources の束は code（s1・s2）が この repo に無い commit を、raw（s3）が残っていない /tmp の絶対 path を指す。
    写しは tempdir に写してから壊す。"""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = pathlib.Path(self.tmp.name) / "o1"
        shutil.copytree(LH_SOURCES, self.dir)
        self.copies = self.dir / "sources"

    def check(self, copies, bundle_path=None):
        bundle_path = bundle_path or self.dir / "bundle.json"
        data = bundle_path.read_bytes()
        return gi.check_verdict(json.loads((self.dir / "verdict.json").read_text()), json.loads(data), data, REPO, copies)

    def codes(self, problems):
        return sorted(p.split(": ")[0] for p in problems)

    def test_real_shaped_bundle_passes_with_its_copies(self):
        self.assertEqual(self.check(self.copies), ([], True))
        r = cli("check-verdict", "--sources", self.copies, "--bundle", self.dir / "bundle.json", self.dir / "verdict.json")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertTrue(json.loads(r.stdout)["achieved"])

    def test_without_copies_nothing_changes(self):
        """--sources を渡さなければ今と同じ: commit は この repo に無く /tmp も無いので、3 件とも file_missing（exit 1）。"""
        self.assertEqual(self.codes(self.check(None)[0]),
                         ["bundle:file_missing:s1", "bundle:file_missing:s2", "bundle:file_missing:s3"])
        r = cli("check-verdict", "--bundle", self.dir / "bundle.json", self.dir / "verdict.json")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(r.stdout.count("violation: bundle:file_missing:"), 3)

    def test_missing_raw_copy_is_rejected(self):
        (self.copies / "s3").unlink()
        self.assertEqual(self.codes(self.check(self.copies)[0]), ["bundle:file_missing:s3"])
        r = cli("check-verdict", "--sources", self.copies, "--bundle", self.dir / "bundle.json", self.dir / "verdict.json")
        self.assertEqual(r.returncode, 1)
        self.assertIn("violation: bundle:file_missing:s3:", r.stdout)

    def test_one_byte_changed_copy_is_rejected(self):
        data = bytearray((self.copies / "s1").read_bytes())
        data[0] ^= 0x01
        (self.copies / "s1").write_bytes(bytes(data))
        self.assertEqual(self.codes(self.check(self.copies)[0]), ["bundle:sha256_mismatch:s1"])

    def test_copies_do_not_fall_back_to_root(self):
        """写しの dir を渡せば、--root にある出典（examples の a9 の束の artifact・code）も写しが無ければ file_missing。"""
        bundle = example("bundle-a9-c08.json")
        found = gi.check_bundle(bundle, REPO, self.copies)[0]
        evidence = sorted(s["id"] for s in bundle["sources"] if s["kind"] in gi.EVIDENCE_KINDS)
        self.assertTrue(evidence)
        self.assertEqual(sorted(p.split(": ")[0] for p in found), [f"file_missing:{sid}" for sid in evidence])
        self.assertEqual(gi.check_bundle(bundle, REPO)[0], [])

    def test_copy_outside_the_dir_is_not_read(self):
        """id の `..` と外を指す symlink は、行き先の bytes が宣言と合っても読まない（file_missing）。"""
        outside = self.dir / "outside"
        outside.write_bytes((self.copies / "s1").read_bytes())
        bundle = json.loads((self.dir / "bundle.json").read_text())
        source = dict(next(s for s in bundle["sources"] if s["id"] == "s1"), id="s1/../../outside")
        self.assertTrue(gi.ID.fullmatch(source["id"]))
        self.assertEqual((self.copies / source["id"]).resolve(), outside.resolve())
        self.assertEqual(gi.content_of(source, REPO, self.copies), None)
        (self.copies / "s1").unlink()
        (self.copies / "s1").symlink_to(outside)
        self.assertEqual(self.codes(self.check(self.copies)[0]), ["bundle:file_missing:s1"])

if __name__ == "__main__":
    unittest.main()
