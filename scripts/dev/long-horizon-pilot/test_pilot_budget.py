#!/usr/bin/env python3
"""pilot_budget.py の単体試験（ADR 2026-12-07-goal-loop-real-llm-loop D2・D3 と付記）。一時 dir と注入した時計だけを使う。

    python3 -I scripts/dev/long-horizon-pilot/test_pilot_budget.py -v

守る不変条件: 実 LLM の pilot は (1) 費用の欠測（collect_usage の missing・cos_usage_null）を 0 として足さずに止まる、
(2) 累計が承認の max_usd を超える試行を起こさず、試行の daemon の上限は min(case の上限, max_usd − 実測の和)、
(3) 最初の試行から総量 − 3600 秒を過ぎた試行を起こさない、(4) 期限切れの承認で次の試行を起こさない、
(5) --total-wall-secs が承認の max_wall_secs を超えれば断り、承認の値で上書きしない。前の script は承認の max_usd を
試行ごとの上限にそのまま渡し、試行の間で費用・期限を見なかったので、既存の試験（test_pilot_gate.py は終わった後の judge だけ、
test-pilot-drain.sh は試行の中の期限だけ）ではこれらを検出できない。
(6) stop --reason route_refused（ADR 2026-12-14-pilot-route-refusal-stop。launcher が driver の exit 4 で呼ぶ）は、走っている試行を
facts で settle して費用を usd_spent に足し、stopped_by に理由を書き、以後の next は試行を起こさない（exit 3）。費用の欠測は
0 として足さず行の missing と stop_detail に残す。STOPS は理由を含む。これまでの launcher は exit 4 で next を呼ばずに抜け、
試行の行が running のまま usd_spent にその費用が入らなかった（進捗 2026-12-14-pilot-route-refusal-stop の未解決 1）。
"""
import contextlib
import io
import json
import pathlib
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pilot_budget as b  # noqa: E402

T0 = 1_800_000_000.0  # 2027-01-15T08:00:00Z
CASES = {"C11": {"usd_per_trial": 6.0, "wall_secs_per_trial": 7200},
         "C06": {"usd_per_trial": 3.5, "wall_secs_per_trial": 3600},
         "C10": {"usd_per_trial": 3.5, "wall_secs_per_trial": 3600},
         "C08": {}}


class Pilot:
    """一時 dir の fixtures・承認・--out と、driver の代わりに facts・arm-map を書く手。"""

    def __init__(self, tmp, expires_at="2027-01-31T14:59:59Z", max_usd=60, max_wall_secs=86400):
        self.dir = pathlib.Path(tmp)
        self.fixtures = self.dir / "fixtures"
        for case, budget in CASES.items():
            d = self.fixtures / "public" / case
            d.mkdir(parents=True)
            (d / "case.json").write_text(json.dumps({"case": case, "budget": {"tokens_per_trial": 1, **budget}}))
        self.out = self.dir / "out"
        self.out.mkdir()
        self.ledger = self.out / "pilot-budget.json"
        self.approval = self.dir / "approval.json"
        self.write_approval(expires_at=expires_at, max_usd=max_usd, max_wall_secs=max_wall_secs)
        self.n = 0

    def write_approval(self, expires_at, max_usd=60, max_wall_secs=86400):
        self.approval.write_text(json.dumps({
            "approval_id": "item5-real-llm", "approved_by": "human:rmaeda", "approved_at": "2026-12-06T16:07:00Z",
            "expires_at": expires_at, "account": "acct", "model": "m", "harness": "claude_code",
            "scope": {"cases": ["C11", "C06", "C10", "C08"], "arms": ["new", "old.passive"],
                      "environment": "non-production"},
            "limits": {"max_usd": max_usd, "max_wall_secs": max_wall_secs}}))

    def init(self, *extra, harness="config", cases="C11,C06", arms="new,old.passive", seeds="1", now=T0):
        argv = ["init", "--ledger", str(self.ledger), "--fixtures", str(self.fixtures), "--harness", harness,
                "--cases", cases, "--arms", arms, "--seeds", seeds, *extra]
        if harness == "config":
            argv += ["--approval", str(self.approval)]
        with contextlib.redirect_stderr(io.StringIO()):
            return b.main(argv, clock=lambda: now)

    def next(self, now):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(io.StringIO()):
            rc = b.main(["next", "--ledger", str(self.ledger), "--out", str(self.out)], clock=lambda: now)
        return rc, buf.getvalue().strip()

    def finish(self, line, usd=1.0, missing=None, invocations=None):
        """driver の代わり: 試行の facts と arm-map を書く（id は driver と同じく --out の中で一意なだけでよい）。"""
        case, arm, seed = line.split()[:3]
        self.n += 1
        trial = f"t{self.n:04d}"
        for sub in ("facts", "arm-map"):
            (self.out / sub).mkdir(exist_ok=True)
        (self.out / "arm-map" / f"{trial}.json").write_text(json.dumps({"arm": arm, "case": case, "seed": int(seed)}))
        usage = {"tokens": 10, "cache_tokens": 0, "usd": usd, "wall_secs": 5, "missing": missing}
        if invocations is None:
            invocations = [{"at": 0, "role": "worker", "usage": {"cache_read_tokens": 0, "cache_creation_tokens": 0,
                                                                    "cost_usd": usd}}]
        (self.out / "facts" / f"{trial}.json").write_text(json.dumps(
            {"case": case, "seed": int(seed), "usage": usage, "invocations": invocations}))

    def stop(self, now, reason="route_refused"):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc = b.main(["stop", "--ledger", str(self.ledger), "--out", str(self.out), "--reason", reason],
                        clock=lambda: now)
        return rc, err.getvalue()

    def state(self):
        return json.loads(self.ledger.read_text())


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)


class PlanAndLimits(Base):
    def test_order_is_seed_then_case_then_arm(self):
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init(seeds="1,2"), 0)
        got = [(t["seed"], t["case"], t["arm"]) for t in p.state()["plan"]]
        self.assertEqual(got, [(1, "C11", "new"), (1, "C11", "old.passive"), (1, "C06", "new"), (1, "C06", "old.passive"),
                               (2, "C11", "new"), (2, "C11", "old.passive"), (2, "C06", "new"), (2, "C06", "old.passive")])

    def test_trial_usd_cap_is_min_of_case_cap_and_remaining(self):
        """試行の max_usd_per_day = min(case の usd_per_trial, 60 − それまでの実測の和)。"""
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        rc, line = p.next(T0)
        self.assertEqual((rc, line.split()[:5]), (0, ["C11", "new", "1", "6.0", "7200"]))
        p.finish(line, usd=55.25)  # 走っていた run の超過で case の上限を越えた試行（daemon は新しい run を止めるだけ）
        rc, line = p.next(T0 + 100)
        # 残り 60 − 55.25 = 4.75 > C06 の 3.5 → 3.5
        self.assertEqual((rc, line.split()[:5]), (0, ["C06", "new", "1", "3.5", "3600"]))
        self.assertEqual(p.state()["usd_spent"], 55.25)

    def test_trial_usd_cap_shrinks_to_the_remaining_budget(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C06", arms="new,old.passive")
        rc, line = p.next(T0)
        p.finish(line, usd=58.5)
        rc, line = p.next(T0 + 100)
        # 残り 1.5 < C06 の 3.5 → 1.5
        self.assertEqual((rc, line.split()[3]), (0, "1.5"))

    def test_trial_wall_is_min_of_case_and_max_wall_secs(self):
        p = Pilot(self.tmp.name)
        p.init("--max-wall-secs", "5000", cases="C11,C06", arms="new")
        _, line = p.next(T0)
        self.assertEqual(line.split()[4], "5000")  # min(7200, 5000)
        p.finish(line)
        _, line = p.next(T0 + 10)
        self.assertEqual(line.split()[4], "3600")  # min(3600, 5000)

    def test_line_carries_the_shared_deadline_of_the_first_trial(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C06", arms="new,old.passive")
        _, first = p.next(T0 + 5)
        p.finish(first)
        _, second = p.next(T0 + 900)
        self.assertEqual(first.split()[5:], [repr(T0 + 5), "86400", "2027-01-31T14:59:59Z"])
        self.assertEqual(second.split()[5:], first.split()[5:])


class Stops(Base):
    def test_no_stop_runs_every_trial_and_ends(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new,old.passive", seeds="1,2")
        lines = []
        t = T0
        while True:
            rc, line = p.next(t)
            self.assertEqual(rc, 0)
            if not line:
                break
            lines.append(line)
            p.finish(line, usd=1.25)
            t += 3000
        s = p.state()
        self.assertEqual(len(lines), 8)
        self.assertIsNone(s["stopped_by"])
        self.assertEqual(s["usd_spent"], 10.0)
        self.assertEqual(s["ended_at"], t)
        self.assertTrue(all(x["state"] == "settled" for x in s["trials"]))

    def test_usd_missing_from_collect_usage_stops_without_adding_zero(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=2.0)
        _, line = p.next(T0 + 10)
        p.finish(line, usd=None, missing="cos_usage_null:1")
        rc, line = p.next(T0 + 20)
        s = p.state()
        self.assertEqual((rc, line), (3, ""))
        self.assertEqual(s["stopped_by"], "usd_missing")
        self.assertIn("cos_usage_null:1", s["stop_detail"])
        self.assertEqual(s["usd_spent"], 2.0)  # 欠測を 0 として足さない（和は前の試行の分のまま）
        self.assertIsNone(s["trials"][-1]["usd"])

    def test_usd_missing_from_recounted_invocations_stops(self):
        """facts の missing が空でも、invocations に usage の無い CoS run があれば欠測（pilot_gate の数え直しと同じ）。"""
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=1.0, invocations=[{"at": 0, "role": "cos", "usage": None, "launch": "launched"}])
        rc, _ = p.next(T0 + 10)
        self.assertEqual((rc, p.state()["stopped_by"]), (3, "usd_missing"))
        self.assertEqual(len(p.state()["trials"]), 1)  # 残りの試行を起こさない

    def test_usd_missing_on_the_last_trial_is_reported(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=None, missing="usd_missing:1")
        rc, _ = p.next(T0 + 10)
        self.assertEqual((rc, p.state()["stopped_by"]), (3, "usd_missing"))

    def test_usd_cap_stops_when_nothing_is_left(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=60.0)
        rc, line = p.next(T0 + 10)
        s = p.state()
        self.assertEqual((rc, line, s["stopped_by"]), (3, "", "usd_cap"))
        self.assertEqual(len(s["trials"]), 1)

    def test_wall_cap_after_total_minus_3600(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06,C10", arms="new")
        _, line = p.next(T0)
        p.finish(line)
        rc, line = p.next(T0 + 82800)  # 締切ちょうどは起こす
        self.assertEqual(rc, 0)
        self.assertTrue(line.startswith("C06 new 1 "))
        p.finish(line)
        rc, line = p.next(T0 + 82801)
        s = p.state()
        self.assertEqual((rc, line, s["stopped_by"]), (3, "", "wall_cap"))
        self.assertEqual(s["start_cutoff_secs"], 82800)

    def test_approval_expired_between_trials(self):
        p = Pilot(self.tmp.name, expires_at="2027-01-15T09:00:00Z")  # T0 + 3600
        self.assertEqual(p.init(cases="C11,C06", arms="new"), 0)
        _, line = p.next(T0)
        p.finish(line)
        rc, line = p.next(T0 + 3600)
        s = p.state()
        self.assertEqual((rc, line, s["stopped_by"]), (3, "", "approval_expired"))
        self.assertEqual(len(s["trials"]), 1)

    def test_approval_changed_out_of_scope_between_trials(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line)
        ap = json.loads(p.approval.read_text())
        ap["scope"]["cases"] = ["C11"]
        p.approval.write_text(json.dumps(ap))
        rc, _ = p.next(T0 + 10)
        self.assertEqual((rc, p.state()["stopped_by"]), (3, "approval_invalid"))

    def test_stopped_ledger_does_not_start_more(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=60.0)
        self.assertEqual(p.next(T0 + 1)[0], 3)
        self.assertEqual(p.next(T0 + 2), (3, ""))
        self.assertEqual(len(p.state()["trials"]), 1)


class StopRouteRefused(Base):
    def test_stop_settles_the_running_trial_and_starts_no_more(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=1.5)
        _, line = p.next(T0 + 10)  # C06 new が走る。driver が route を出せず止めた（exit 4）
        p.finish(line, usd=0.25)
        rc, err = p.stop(T0 + 20)
        self.assertEqual(rc, 0, err)
        s = p.state()
        self.assertIn("route_refused", b.STOPS)
        self.assertEqual((s["stopped_by"], s["stop_detail"], s["ended_at"]), ("route_refused", "running: C06 new s1", T0 + 20))
        self.assertEqual(s["usd_spent"], 1.75)
        self.assertEqual([(t["state"], t["usd"]) for t in s["trials"]], [("settled", 1.5), ("settled", 0.25)])
        self.assertEqual(p.next(T0 + 30), (3, ""))
        self.assertEqual(len(p.state()["trials"]), 2)

    def test_stop_keeps_an_unknown_cost_out_of_the_sum(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=None, missing="worker=1")
        self.assertEqual(p.stop(T0 + 5)[0], 0)
        s = p.state()
        self.assertEqual((s["stopped_by"], s["usd_spent"], s["trials"][0]["usd"]), ("route_refused", 0.0, None))
        self.assertIn("collect_usage=worker=1", s["trials"][0]["missing"])
        self.assertIn("usd_missing", s["stop_detail"])

    def test_stop_without_facts_records_facts_missing(self):
        for harness in ("config", "stub"):
            with self.subTest(harness=harness):
                p = Pilot(pathlib.Path(self.tmp.name) / harness)
                p.init("--max-wall-secs", "300", harness=harness, cases="C11", arms="new")
                p.next(T0)
                self.assertEqual(p.stop(T0 + 5)[0], 0)
                s = p.state()
                self.assertEqual((s["stopped_by"], s["trials"][0]["missing"]), ("route_refused", "facts_missing"))

    def test_stop_refuses_an_ended_ledger_and_unknown_reasons(self):
        p = Pilot(self.tmp.name)
        p.init(cases="C11,C06", arms="new")
        _, line = p.next(T0)
        p.finish(line, usd=60.0)
        self.assertEqual(p.next(T0 + 1)[0], 3)  # usd_cap
        rc, err = p.stop(T0 + 2)
        self.assertEqual(rc, 2)
        self.assertIn("already ended", err)
        self.assertEqual(p.state()["stopped_by"], "usd_cap")
        with self.assertRaises(SystemExit) as cm:
            p.stop(T0 + 3, reason="usd_cap")  # 理由は STOP_REASONS だけ
        self.assertEqual(cm.exception.code, 2)


class Init(Base):
    def test_total_wall_over_the_approval_is_refused(self):
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init("--total-wall-secs", "86401"), 2)
        self.assertFalse(p.ledger.exists())

    def test_total_wall_defaults_to_the_approval_and_is_not_overwritten(self):
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init(), 0)
        self.assertEqual((p.state()["total_wall_secs"], p.state()["start_cutoff_secs"]), (86400, 82800))
        self.assertEqual(p.init("--total-wall-secs", "50000"), 0)
        self.assertEqual((p.state()["total_wall_secs"], p.state()["start_cutoff_secs"]), (50000, 46400))

    def test_total_wall_within_the_margin_is_refused(self):
        self.assertEqual(Pilot(self.tmp.name).init("--total-wall-secs", "3600"), 2)

    def test_config_needs_the_case_budget(self):
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init(cases="C11,C08"), 2)
        self.assertFalse(p.ledger.exists())

    def test_config_needs_a_valid_approval(self):
        p = Pilot(self.tmp.name, expires_at="2027-01-01T00:00:00Z")  # T0 より前
        self.assertEqual(p.init(), 2)
        self.assertEqual(p.init("--max-wall-secs", "90000"), 2)

    def test_bad_seeds_are_refused(self):
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init(seeds="1,1"), 2)
        self.assertEqual(p.init(seeds="1,x"), 2)


class StubHarnesses(Base):
    def test_stub_does_not_use_usd_caps(self):
        for harness in ("stub", "config-stub"):
            with self.subTest(harness=harness):
                p = Pilot(pathlib.Path(self.tmp.name) / harness)
                self.assertEqual(p.init("--max-wall-secs", "300", harness=harness, cases="C11,C08", arms="new"), 0)
                _, line = p.next(T0)
                self.assertEqual(line.split()[3:5], ["-", "300"])
                self.assertEqual(line.split()[6:], ["-", "-"])  # 総量・期限なし
                p.finish(line, usd=None, missing="tier=stub")  # stub の collect_usage は常に missing
                rc, line = p.next(T0 + 10)
                self.assertEqual((rc, line.split()[:5]), (0, ["C08", "new", "1", "-", "300"]))
                p.finish(line, usd=999.0)
                self.assertEqual(p.next(T0 + 20), (0, ""))
                s = p.state()
                self.assertIsNone(s["stopped_by"])
                self.assertIsNone(s["approval"])

    def test_stub_total_wall_is_only_a_shared_deadline(self):
        """stub・config-stub の --total-wall-secs は driver の共有の期限だけ（test-pilot-drain.sh の (4) は 100 秒）。"""
        p = Pilot(self.tmp.name)
        self.assertEqual(p.init("--max-wall-secs", "120", "--total-wall-secs", "100", harness="config-stub",
                                cases="C08,C11", arms="new"), 0)
        _, line = p.next(T0)
        p.finish(line)
        rc, line = p.next(T0 + 101)
        self.assertEqual(rc, 0)
        self.assertEqual(line.split()[5:7], [repr(T0), "100"])
        self.assertIsNone(p.state()["start_cutoff_secs"])

    def test_stub_without_wall_is_refused(self):
        self.assertEqual(Pilot(self.tmp.name).init(harness="stub", cases="C08", arms="new"), 2)


if __name__ == "__main__":
    unittest.main()
