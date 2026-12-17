#!/usr/bin/env python3
"""launcher（long-horizon-pilot-llm.sh）の事前の確認（worker_env_probe.py）の試験。LLM 0・外部 network なし。

    python3 -I scripts/dev/long-horizon-pilot/test_worker_env_probe.py -v

ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-16（pivot-fix8）D1・D4。本物の daemon（$CARGO_TARGET_DIR の debug の
celeris。setUpClass が launcher と同じ cargo build を流す）を一時 dir の偽の target（`<tmp>/target/debug`）に hard link し、
PATH の先頭の偽の cargo（引数を記録して exit 0）で launcher を `--harness config`（承認は期限内の試験用、--llm-config は
fake の source だけ。LLM 0）と `config-stub` で起こす。継いだ PATH の `stale/` には build と違う古い celerisctl（strategy check に
exit 0 を返す sh）を置く。

守る不変条件:
- launcher の 1 回の cargo build が `-p celeris --bin celeris` と `-p celerisctl --bin celerisctl` を一緒に作る。
- 試行の前に、同じ daemon の binary の LLM 0 の worker の run が `command -v celerisctl` と `celerisctl strategy check` を流し、
  launcher はその path が `$CARGO_TARGET_DIR/debug/celerisctl` と同じ file で exit 0 のときだけ試行（stderr の
  `seed <n> case <case> arm <arm>` の行）に進む。strategy を知らない celerisctl・build と違う古い celerisctl なら試行を起こさず
  0 でない exit と 1 行の理由で終わる。
既存の試験で検出できない理由: test-launcher-refusals.sh は cargo build より前の拒否だけを見る（daemon を起こさない）。worker の
run の PATH の試験（crates/task-dispatch の worker_strategy_check.rs）は dispatcher の env だけを見て、launcher が試行の前に
確かめるか、どの celerisctl を build するかは見ない。試行が始まったら（拒むべき場面で拒まなかったら）その場で process group を
止めて落とす（時間でなく stderr の行で判定する）。
"""
import json
import os
import pathlib
import shutil
import signal
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timedelta, timezone

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
LAUNCHER = ROOT / "scripts" / "dev" / "long-horizon-pilot-llm.sh"
BUILD = ["cargo", "build", "-q", "-p", "celeris", "--bin", "celeris", "-p", "celeris-script", "--bin", "script-deploy",
         "-p", "celeris-campaign", "--bin", "celeris-campaign", "-p", "celerisctl", "--bin", "celerisctl"]
TRIAL_LINE = "seed 1 case C11 arm new"
REFUSED = "long-horizon-pilot-llm: worker strategy check failed"
OK = "long-horizon-pilot-llm: worker strategy check: ok"
LLM_TOML = """[adapters.fake]
command = ["true"]

[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["model-1"]

[harnesses.claude_code]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.claude_code]
candidates = [{ source = "local", model = "model-1" }]

[harness_selection]
execution_class_defaults = {}
rules = [{ harness = "claude_code", required_capabilities = [] }]
"""


def link(src, dest):
    """current_exe が dest の dir になるよう hard link（別の file system なら写す）。"""
    try:
        os.link(src, dest)
    except OSError:
        shutil.copy2(src, dest)


def write_sh(path, body):
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)


class Launcher(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        target = os.environ.get("CARGO_TARGET_DIR")
        if not target:
            raise unittest.SkipTest("CARGO_TARGET_DIR is required (the launcher builds there)")
        subprocess.run(BUILD, cwd=ROOT, check=True)
        cls.real = pathlib.Path(target) / "debug"

    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="wep-", dir=os.environ.get("TMPDIR")))
        self.addCleanup(lambda: (subprocess.run(["chmod", "-R", "u+w", str(self.tmp)], check=False),
                                 shutil.rmtree(self.tmp, ignore_errors=True)))
        self.debug = self.tmp / "target" / "debug"
        self.debug.mkdir(parents=True)
        for name in ("celeris", "script-deploy", "celeris-campaign"):
            link(self.real / name, self.debug / name)
        (self.tmp / "fakebin").mkdir()
        write_sh(self.tmp / "fakebin" / "cargo", f'printf "%s\\n" "$*" >>"{self.tmp}/cargo-args"\nexit 0\n')
        (self.tmp / "stale").mkdir()
        write_sh(self.tmp / "stale" / "celerisctl", 'echo "ok: stale celerisctl $*"\nexit 0\n')
        expires = (datetime.now(timezone.utc) + timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
        (self.tmp / "approval.json").write_text(json.dumps({
            "approval_id": "test-worker-env-probe", "approved_by": "human:x", "approved_at": "2026-01-01T00:00:00Z",
            "expires_at": expires, "account": "a", "model": "m", "harness": "h",
            "scope": {"cases": ["C11"], "arms": ["new"], "environment": "non-production"},
            "limits": {"max_usd": 1, "max_wall_secs": 86400}}))
        (self.tmp / "llm.toml").write_text(LLM_TOML)

    def launch(self, harness):
        """launcher を起こし、(exit, stderr の行, 試行に進んだか) を返す。試行の行が出たら process group を止める。"""
        args = ["bash", str(LAUNCHER), "--harness", harness, "--out", str(self.tmp / "out"), "--cases", "C11",
                "--arms", "new", "--state-root", str(self.tmp)]
        if harness == "config":
            args += ["--approval", str(self.tmp / "approval.json"), "--llm-config", str(self.tmp / "llm.toml"),
                     "--cos-route", '[{ source = "local", model = "model-1" }]']
        env = {k: v for k, v in os.environ.items() if not k.startswith("CELERIS_")}
        env.update(CARGO_TARGET_DIR=str(self.tmp / "target"),
                   PATH=f"{self.tmp / 'fakebin'}:{self.tmp / 'stale'}:{os.environ['PATH']}")
        proc = subprocess.Popen(args, cwd=ROOT, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
                                start_new_session=True)
        lines, started = [], False
        for line in proc.stderr:
            lines.append(line.rstrip("\n"))
            if TRIAL_LINE in line:
                started = True
                os.killpg(proc.pid, signal.SIGTERM)
                break
        try:
            rc = proc.wait(timeout=120)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            rc = proc.wait()
        proc.stderr.close()
        return rc, lines, started

    def assert_one_build(self):
        calls = (self.tmp / "cargo-args").read_text().splitlines()
        builds = [c for c in calls if c.startswith("build")]
        self.assertEqual(len(builds), 1, calls)
        self.assertIn("-p celeris --bin celeris", builds[0])
        self.assertIn("-p celerisctl --bin celerisctl", builds[0])

    def assert_refused(self, rc, lines, started, want):
        text = "\n".join(lines)
        self.assertFalse(started, f"the trial started although the worker check must refuse:\n{text}")
        self.assertNotEqual(rc, 0, text)
        refused = [line for line in lines if line.startswith(REFUSED)]
        self.assertEqual(len(refused), 1, text)
        self.assertIn(want, refused[0])
        self.assertFalse((self.tmp / "out" / "facts").exists(), text)

    def test_worker_strategy_check_refuses_celerisctl_without_strategy(self):
        write_sh(self.debug / "celerisctl", "echo \"error: unrecognized subcommand 'strategy'\" >&2\nexit 2\n")
        rc, lines, started = self.launch("config")
        self.assert_refused(rc, lines, started, "exits 2")
        self.assert_one_build()

    def test_worker_strategy_check_refuses_stale_celerisctl_first_on_path(self):
        # build が celerisctl を daemon の隣に作らない（直す前の launcher と同じ）: worker の run は継いだ PATH の古い celerisctl に解決する。
        rc, lines, started = self.launch("config")
        self.assert_refused(rc, lines, started, f"'{self.tmp / 'stale' / 'celerisctl'}' (not ")
        self.assert_one_build()

    def test_worker_strategy_check_config_stub_refuses_celerisctl_without_strategy(self):
        write_sh(self.debug / "celerisctl", "echo \"error: unrecognized subcommand 'strategy'\" >&2\nexit 2\n")
        rc, lines, started = self.launch("config-stub")
        self.assert_refused(rc, lines, started, "exits 2")

    def test_worker_strategy_check_passes_with_the_same_build(self):
        link(self.real / "celerisctl", self.debug / "celerisctl")
        rc, lines, started = self.launch("config")
        text = "\n".join(lines)
        self.assertTrue(started, f"the trial did not start with the same build's celerisctl (exit {rc}):\n{text}")
        oks = [i for i, line in enumerate(lines) if line.startswith(OK)]
        self.assertEqual(len(oks), 1, text)
        self.assertIn(str(self.debug / "celerisctl"), lines[oks[0]])
        self.assertLess(oks[0], next(i for i, line in enumerate(lines) if TRIAL_LINE in line))
        self.assert_one_build()


if __name__ == "__main__":
    unittest.main()
