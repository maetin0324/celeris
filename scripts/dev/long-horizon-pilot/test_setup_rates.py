#!/usr/bin/env python3
"""driver.py の試行の daemon の config が、開始時の戦略 v1 の setup の run の料金を持つことの単体試験。

    python3 -I scripts/dev/long-horizon-pilot/test_setup_rates.py -v

daemon・cargo・LLM・外部 network を使わない。repo の fixtures（public/C11・C06）で driver.Trial を作り、write_config が書く
config.toml を tomllib で読む。

守る不変条件（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 段 pilot-fix）:
- C11 の setup の daemon（harness は stub）で走った run の model は、--harness config の試行の daemon の config の
  [budget_rates] にも setup の daemon と同じ値で載る。daemon の予算（task_ops::project_budget）は案件の run を自分の config の
  料金で数え直し、料金の無い run を usd_unknown として pc/guard/budget で止める（12-08 12:30Z の実 LLM の pilot の C11 new s1 は
  root 0 のまま blocked）。setup の model は route（[cos].route_candidates・[llm_sources] の models）には入れない。
- --llm-config に同じ model の表が同じ値であれば表は 1 つ（TOML の二重定義にしない）。値が違えば daemon を起こす前に止める。
- setup の無い case（C06）の試行の config には足さない。
既存の試験で検出できない理由: stub と config-stub は試行の daemon の config に model-1 の料金を自分で持つ（stub は driver の stub の
TOML、config-stub は launcher の TOML）ので、試行の config が料金を持たない形（--harness config）を通る試験が無かった。
"""
import contextlib
import io
import pathlib
import sys
import tempfile
import tomllib
import types
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
FIXTURES = HERE.parents[2] / "tests/fixtures/long-horizon"
sys.path.insert(0, str(HERE))
import driver  # noqa: E402

# --harness config 相当の --llm-config（人が書く形。LLM は呼ばない。setup の model-1 の料金を持たない）。
LLM_CONFIG = """
[adapters.fake]
command = ["true"]

[llm_sources.real]
kind = "fake"
accounts = ["a1"]
models = ["model-2"]

[harnesses.claude_code]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.claude_code]
candidates = [{ source = "real", model = "model-2" }]

[budget_rates."model-2"]
input_per_million = 3.0
output_per_million = 15.0
cache_read_per_million = 0.3
cache_write_per_million = 3.75

[harness_selection]
execution_class_defaults = {}
rules = [{ harness = "claude_code", required_capabilities = [] }]
"""
COS_ROUTE = '[{ source = "real", model = "model-2" }]'
SAME_TABLE = """
[budget_rates."model-1"]
input_per_million = 1
output_per_million = 5.0
cache_read_per_million = 0.1
cache_write_per_million = 2.0
"""
OTHER_TABLE = SAME_TABLE.replace("input_per_million = 1\n", "input_per_million = 3.0\n")


class SetupRates(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        # Trial は token の私的な dir を mkdtemp で作る。試験の dir の下に作らせて一緒に消す。
        patch = mock.patch.object(driver.tempfile, "tempdir", str(self.dir))
        patch.start()
        self.addCleanup(patch.stop)
        self.addCleanup(self.tmp.cleanup)

    def trial(self, case, llm_toml, harness="config"):
        llm = self.dir / "llm.toml"
        llm.write_text(llm_toml)
        a = types.SimpleNamespace(
            state=str(self.dir / f"state-{case}"), out=str(self.dir / "out"), fixtures=str(FIXTURES), case=case,
            harness=harness, llm_config=str(llm), cos_route=COS_ROUTE, cos_max_turns=40, cos_max_wall=1800,
            coalesce_secs=1, max_roots_per_day=10, max_usd_per_day=6.0, stub_tamper=False, forge=False,
            stub_no_output=False)
        return driver.Trial(a)

    def config(self, t, allowed, setup=False):
        t.write_config(allowed, setup=setup)
        text = (t.home / "config.toml").read_text()
        return text, tomllib.loads(text)

    def trial_config(self, t):
        t.pid = "P1"
        return self.config(t, ["P1"])

    def test_setup_rates_trial_config_prices_the_setup_runs(self):
        t = self.trial("C11", LLM_CONFIG)
        _, setup = self.config(t, [], setup=True)
        setup_models = {m for src in setup["llm_sources"].values() for m in src["models"]}
        self.assertEqual(setup_models, {"model-1"})
        _, trial = self.trial_config(t)
        rates = trial.get("budget_rates", {})
        for m in setup_models:
            self.assertIn(m, rates, f"the trial daemon cannot price the setup runs of {m}: {sorted(rates)}")
            self.assertEqual(rates[m], setup["budget_rates"][m])
        # --llm-config の料金は残り、setup の model は route に入らない。
        self.assertEqual(rates["model-2"]["input_per_million"], 3.0)
        trial_models = {m for src in trial["llm_sources"].values() for m in src["models"]}
        trial_models |= {c["model"] for c in trial["cos"]["route_candidates"]}
        trial_models |= {c["model"] for r in trial["route_defaults"].values() for c in r["candidates"]}
        self.assertEqual(trial_models, {"model-2"})

    def test_setup_rates_same_table_in_llm_config_is_kept_once(self):
        t = self.trial("C11", LLM_CONFIG + SAME_TABLE)
        _, setup = self.config(t, [], setup=True)
        text, trial = self.trial_config(t)
        self.assertEqual(text.count('[budget_rates."model-1"]'), 1, text)
        self.assertEqual(trial["budget_rates"]["model-1"], setup["budget_rates"]["model-1"])

    def test_setup_rates_different_table_stops_before_any_daemon(self):
        err = io.StringIO()
        with mock.patch.object(driver.pilot_daemon, "start") as start, contextlib.redirect_stderr(err), \
                self.assertRaises(SystemExit) as cm:
            self.trial("C11", LLM_CONFIG + OTHER_TABLE)
        self.assertEqual(cm.exception.code, 1)
        start.assert_not_called()
        self.assertFalse((self.dir / "state-C11" / "config.toml").exists())
        self.assertIn('[budget_rates."model-1"]', err.getvalue())

    def test_setup_rates_inline_budget_table_stops_before_any_daemon(self):
        # [budget_rates] を root の inline の表で書いた --llm-config。後ろに [budget_rates."model-1"] を足すと TOML が壊れる。
        inline = ('budget_rates = { "model-2" = { input_per_million = 3.0, output_per_million = 15.0, '
                  'cache_read_per_million = 0.3, cache_write_per_million = 3.75 } }\n'
                  + LLM_CONFIG.replace('[budget_rates."model-2"]\n', "[unused_rates]\n"))
        tomllib.loads(inline)
        err = io.StringIO()
        with mock.patch.object(driver.pilot_daemon, "start") as start, contextlib.redirect_stderr(err), \
                self.assertRaises(SystemExit):
            self.trial("C11", inline)
        start.assert_not_called()
        self.assertIn("cannot add the setup rates", err.getvalue())

    def test_setup_rates_not_added_without_setup(self):
        t = self.trial("C06", LLM_CONFIG)
        self.assertIsNone(t.initial_strategy)
        _, trial = self.trial_config(t)
        self.assertEqual(sorted(trial["budget_rates"]), ["model-2"])

    def test_setup_rates_stub_trial_config_has_one_table(self):
        t = self.trial("C11", LLM_CONFIG, harness="stub")
        text, trial = self.trial_config(t)
        self.assertEqual(text.count('[budget_rates."model-1"]'), 1, text)
        self.assertEqual(sorted(trial["budget_rates"]), ["model-1"])


if __name__ == "__main__":
    unittest.main()
