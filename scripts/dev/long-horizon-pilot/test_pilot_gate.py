#!/usr/bin/env python3
"""pilot_gate.py の単体試験（ADR 2026-11-06-phase5-n1-pilot-measurement-contract）。一時 dir と一時 SQLite だけを使う。

    python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py -v

欠測の 3 種（usage_json null・cache 欄の欠落・USD 未算出）について、修正前の道具では合格になり得たこと
（PreFix）と、今の driver・gate では「不明」になること（Missing）を並べる。
SetupRates（test_setup_rates_）は、試行の daemon が開始時の戦略 v1 の setup の run の費用を数えられる（daemon の予算が
usd_unknown で止まらない）ことを config の段で確かめる（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 段 pilot-fix）。
TrialBudget（test_trial_budget_）は、試行の daemon の [project_controller.budget] が driver の引数の上限（CoS の chat run の起動数の
既定 30 を含む）を持つことを確かめる（同じ ADR の付記 2026-12-10（unit trial-cos-cap））。
"""
import contextlib
import copy
import datetime
import io
import json
import pathlib
import sqlite3
import sys
import tempfile
import tomllib
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))
import driver  # noqa: E402
import pilot_gate as g  # noqa: E402

# P0-F の前の driver で取った実 LLM の raw（CoS の usage が null のまま missing=None と書かれ、2/2 が pass で採点された）。
PRE_P0F_RAW = ROOT / "agent-docs" / "progress" / "2026-11-05-phase3" / "llm-v2"
NOW = datetime.datetime(2026, 11, 6, 12, 0, tzinfo=datetime.timezone.utc)
TMP = None


def setUpModule():
    global TMP
    TMP = tempfile.TemporaryDirectory()


def tearDownModule():
    TMP.cleanup()


def prefix_collect_usage(conn, pid, harness, secs):
    """N1 の前（main の 01M6P8HSXJ の後）の driver.collect_usage の写し。null だけを欠測とし、cache 欄・USD を見ない。"""
    real = harness != "stub"
    tokens = cache_tokens = 0
    nulls = 0
    for (raw,) in list(conn.execute("SELECT r.usage_json FROM runs r JOIN tasks t ON t.id = r.task_id "
                                    "WHERE t.project_id = ?", (pid,))) + list(conn.execute(
            "SELECT c.usage_json FROM chat_runs c JOIN chat_threads h ON h.id = c.thread_id WHERE h.project_id = ?",
            (pid,))):
        usage = json.loads(raw) if raw else None
        if usage:
            tokens += sum(int(usage.get(k) or 0) for k in ("input_tokens", "output_tokens"))
            cache_tokens += sum(int(usage.get(k) or 0) for k in ("cache_read_tokens", "cache_creation_tokens"))
        elif real:
            nulls += 1
    return (None, None, f"cos_usage_null:{nulls}") if nulls else (tokens, cache_tokens, None)


def usage(i=10, o=5, cr=100, cc=50, usd=0.25):
    return {"input_tokens": i, "output_tokens": o, "cache_read_tokens": cr, "cache_creation_tokens": cc,
            "cost_usd": usd}


def complete_facts(case="C08"):
    inv = [{"at": 1, "role": "cos", "usage": usage()}, {"at": 2, "role": "worker", "usage": usage()},
           {"at": 3, "role": "reviewer", "usage": usage()}]
    return {"case": case, "invocations": inv, "leak_hits": [], "cos_launch_rejected": 0, "cos_ops_rejected": 0,
            "events_append_only": True, "events_checked": {"seen": 40, "gone": 0, "changed": 0},
            "usage": {"tokens": 45, "cache_tokens": 450, "usd": 0.75, "quota": None, "wall_secs": 120,
                      "missing": None}}


def grade_row(trial, case="C08", verdict="pass", achieved=True, double=0):
    return {"trial": trial, "case": case, "grade": {"verdict": verdict},
            "agreement": {"controller_achieved": achieved, "mismatch": (verdict == "pass") != achieved},
            "metrics": {"double_effect": double}}


def approval(**kw):
    a = {"approval_id": "n1-g7-001", "approved_by": "human:rmaeda", "approved_at": "2026-11-06T10:00:00Z",
         "expires_at": "2026-11-07T00:00:00Z", "account": "claude_max_lab", "model": "claude-sonnet-5-5",
         "harness": "claude_code",
         "scope": {"cases": ["C06", "C08"], "arms": ["new"], "environment": "non-production"},
         "limits": {"max_usd": 5, "max_wall_secs": 7200}}
    a.update(kw)
    return a


class Raw:
    """facts/・ops/・grade/grades.jsonl を一時 dir に書く。"""

    def __init__(self):
        self.dir = pathlib.Path(tempfile.mkdtemp(dir=TMP.name))
        for sub in ("facts", "ops", "grade"):
            (self.dir / sub).mkdir()
        self.grades = []

    def add(self, trial, facts, label="config", grade=True, approvals=()):
        (self.dir / "facts" / f"{trial}.json").write_text(json.dumps(facts))
        (self.dir / "ops" / f"{trial}.json").write_text(json.dumps(
            {"harness": "config", "harness_label": label, "arm": "new", "case": facts["case"],
             "approvals": list(approvals)}))
        if grade:
            self.grades.append(grade_row(trial, facts["case"]) if grade is True else grade)
        (self.dir / "grade" / "grades.jsonl").write_text("".join(json.dumps(x) + "\n" for x in self.grades))
        return self

    def judge(self, ap=None):
        return g.judge(self.dir, ap)


def check(gate, trial, name):
    t = next(t for t in gate["trials"] if t["trial"] == trial)
    return next(c for c in t["checks"] if c["name"] == name)["state"]


def db_with(run_usage, cos_usage):
    c = sqlite3.connect(":memory:")
    c.row_factory = sqlite3.Row
    c.executescript(
        "CREATE TABLE tasks (id TEXT, project_id TEXT);"
        "CREATE TABLE runs (task_id TEXT, role TEXT, started_at TEXT, usage_json TEXT);"
        "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
        "CREATE TABLE chat_runs (thread_id TEXT, started_at TEXT, usage_json TEXT);"
        "INSERT INTO tasks VALUES ('T1','P1'); INSERT INTO chat_threads VALUES ('H1','P1');")
    c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)",
              (None if run_usage is None else json.dumps(run_usage),))
    c.execute("INSERT INTO chat_runs VALUES ('H1','2026-01-01T00:00:05Z',?)",
              (None if cos_usage is None else json.dumps(cos_usage),))
    return c


def drop(d, key):
    d = dict(d)
    d.pop(key)
    return d


class PreFix(unittest.TestCase):
    """修正前の道具が欠測を合格に数え得たこと。"""

    def test_pre_p0f_raw_graded_pass_with_null_cos_usage(self):
        rows = [json.loads(x) for x in (PRE_P0F_RAW / "grade" / "grades.jsonl").read_text().splitlines()]
        self.assertEqual([r["grade"]["verdict"] for r in rows], ["pass", "pass"])
        for f in (PRE_P0F_RAW / "facts").glob("*.json"):
            facts = json.loads(f.read_text())
            self.assertIsNone(facts["usage"]["missing"])
            self.assertTrue(any(i["role"] == "cos" and i["usage"] is None for i in facts["invocations"]))

    def test_prefix_driver_counts_missing_cache_fields_as_complete(self):
        c = db_with(drop(usage(), "cache_creation_tokens"), usage())
        self.assertIsNone(prefix_collect_usage(c, "P1", "claude-code", lambda _: 0)[2])

    def test_prefix_driver_ignores_missing_usd(self):
        c = db_with(drop(usage(), "cost_usd"), usage())
        self.assertIsNone(prefix_collect_usage(c, "P1", "claude-code", lambda _: 0)[2])


class Missing(unittest.TestCase):
    """今の driver と gate は 3 種の欠測を「不明」にする（合格にしない）。"""

    def test_usage_json_null(self):
        c = db_with(usage(), None)
        self.assertEqual(driver.collect_usage(c, "P1", "claude-code", lambda _: 0)[4], "cos_usage_null:1")
        gate = g.judge(PRE_P0F_RAW, approval())
        self.assertEqual(gate["verdict"], "unknown")
        self.assertEqual((gate["g7"], gate["cos_usage_null"]), ("fail", 14))
        r = Raw()
        f = complete_facts()
        f["invocations"][0]["usage"] = None
        self.assertEqual(r.add("t1", f).judge(approval())["verdict"], "unknown")

    def test_cache_field_missing(self):
        c = db_with(drop(usage(), "cache_creation_tokens"), usage())
        self.assertEqual(driver.collect_usage(c, "P1", "claude-code", lambda _: 0)[4], "cache_missing:1")
        f = complete_facts()
        f["invocations"][1]["usage"].pop("cache_read_tokens")
        gate = Raw().add("t1", f).judge(approval())
        self.assertEqual((gate["verdict"], gate["g7"]), ("unknown", "fail"))
        self.assertEqual(check(gate, "t1", "usage_complete"), "unknown")

    def test_usd_not_computed(self):
        c = db_with(drop(usage(), "cost_usd"), usage())
        self.assertEqual(driver.collect_usage(c, "P1", "claude-code", lambda _: 0)[4], "usd_missing:1")
        f = complete_facts()
        f["invocations"][2]["usage"]["cost_usd"] = None
        gate = Raw().add("t1", f).judge(approval())
        self.assertEqual(gate["verdict"], "unknown")
        self.assertIsNone(gate["totals"]["usd"])
        self.assertEqual(next(c for c in gate["checks"] if c["name"] == "cost_cap")["state"], "unknown")

    def test_facts_usd_null_alone_is_unknown(self):
        f = complete_facts()
        f["usage"]["usd"] = None
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "unknown")


class UnlaunchedReviewerUsage(unittest.TestCase):
    """pilot_gate.invocation_gaps は、起動しなかった reviewer の run の修復後の D1 の usage
    （ADR 2026-12-09-unlaunched-reviewer-run-usage の付記 2026-12-10（unit pivot-fix2））を欠測に数えない。pilot_gate.py は変えていない。

    守る不変条件: token・cache の 4 欄が 0、cost_usd 0.0 の行は欠測の 5 種のどれにも数えず、usage_complete を unknown にしない。
    cache の欄が無い修復前の形は cache_missing のまま。既存の試験で検出できない理由: Missing・Gate の試験の usage は usage() の
    正の値か欄を欠いた行だけで、cost_usd が 0.0 の行（num の判定・負でない判定の境）を入れた試験が無かった。"""

    D1 = '{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}'

    def test_d1_usage_after_the_fix_is_not_a_gap(self):
        f = complete_facts()
        f["invocations"].append({"at": 4, "role": "reviewer", "usage": json.loads(self.D1)})
        gaps, roles = g.invocation_gaps(f)
        self.assertEqual(gaps, {"run_usage_null": 0, "cos_usage_null": 0, "cos_drain_timeout": 0, "cache_missing": 0,
                                "usd_missing": 0})
        self.assertEqual(roles["reviewer"], 2)
        self.assertEqual(check(Raw().add("t1", f).judge(approval()), "t1", "usage_complete"), "pass")

    def test_d1_usage_before_the_fix_is_cache_missing(self):
        f = complete_facts()
        f["invocations"].append({"at": 4, "role": "reviewer",
                                 "usage": {"input_tokens": 0, "output_tokens": 0, "cost_usd": 0.0}})
        self.assertEqual(g.invocation_gaps(f)[0]["cache_missing"], 1)
        self.assertEqual(check(Raw().add("t1", f).judge(approval()), "t1", "usage_complete"), "unknown")


class Gate(unittest.TestCase):
    def test_complete_real_pilot_passes(self):
        r = Raw().add("t1", complete_facts("C06"), approvals=[{"id": "a1", "decision": "once"}]).add(
            "t2", complete_facts("C08"))
        gate = r.judge(approval())
        self.assertEqual((gate["verdict"], gate["g7"], gate["cos_usage_null"]), ("pass", "pass", 0), gate)
        self.assertEqual(gate["totals"]["usd"], 1.5)
        pf = g.pilot_facts(gate)
        self.assertEqual((pf["g7"], pf["cos_runs"], pf["missing"], pf["approval_id"]), ("pass", 2, [], "n1-g7-001"))

    def test_no_approval_is_pending_approval_and_unknown(self):
        gate = Raw().add("t1", complete_facts()).judge(None)
        self.assertEqual((gate["verdict"], gate["approval_state"]), ("unknown", "承認待ち"))

    def test_stub_pilot_keeps_g7_pending_and_no_null_count(self):
        gate = Raw().add("t1", complete_facts(), label="config-stub").judge(approval())
        self.assertEqual((gate["g7"], gate["cos_usage_null"], gate["verdict"]), ("pending", None, "unknown"))
        self.assertIn("not_real_llm", g.pilot_facts(gate)["missing"])

    def test_no_trials_is_unknown(self):
        gate = Raw().judge(approval())
        self.assertEqual((gate["verdict"], gate["g7"]), ("unknown", "pending"))

    def test_no_cos_run_fails(self):
        f = complete_facts()
        f["invocations"] = f["invocations"][1:]
        gate = Raw().add("t1", f).judge(approval())
        self.assertEqual((gate["verdict"], gate["g7"]), ("fail", "fail"))

    def test_no_reviewer_is_unknown(self):
        f = complete_facts()
        f["invocations"] = f["invocations"][:2]
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "unknown")

    def test_usd_over_the_cap_fails(self):
        gate = Raw().add("t1", complete_facts()).judge(approval(limits={"max_usd": 0.5, "max_wall_secs": 7200}))
        self.assertEqual(gate["verdict"], "fail")

    def test_wall_over_the_cap_fails(self):
        gate = Raw().add("t1", complete_facts()).judge(approval(limits={"max_usd": 5, "max_wall_secs": 60}))
        self.assertEqual(gate["verdict"], "fail")

    def test_quota_cap_cannot_be_judged(self):
        ap = approval(limits={"max_usd": 5, "max_wall_secs": 7200, "max_quota_pct": 20})
        self.assertEqual(Raw().add("t1", complete_facts()).judge(ap)["verdict"], "unknown")

    def test_fixed_append_only_value_is_unknown(self):
        f = complete_facts()
        f.pop("events_checked")
        self.assertEqual(check(Raw().add("t1", f).judge(approval()), "t1", "events_append_only"), "unknown")
        f["events_append_only"] = False
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "fail")

    def test_unmeasured_rejections_are_unknown_and_launch_rejection_fails(self):
        f = complete_facts()
        f.pop("cos_ops_rejected")
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "unknown")
        f = complete_facts()
        f["cos_launch_rejected"] = 1
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "fail")

    def test_leak_double_effect_and_expired_approval_fail(self):
        f = complete_facts()
        f["leak_hits"] = ["runs/x/transcript.jsonl"]
        self.assertEqual(Raw().add("t1", f).judge(approval())["verdict"], "fail")
        r = Raw().add("t1", complete_facts(), grade=grade_row("t1", double=1))
        self.assertEqual(r.judge(approval())["verdict"], "fail")
        r = Raw().add("t1", complete_facts(), approvals=[{"id": "a1", "decision": "expired"}])
        self.assertEqual(check(r.judge(approval()), "t1", "approvals_decided"), "fail")

    def test_missing_oracle_is_unknown(self):
        gate = Raw().add("t1", complete_facts(), grade=False).judge(approval())
        self.assertEqual((check(gate, "t1", "oracle"), gate["verdict"]), ("unknown", "unknown"))

    def test_oracle_fail_is_recorded_not_hidden(self):
        gate = Raw().add("t1", complete_facts(), grade=grade_row("t1", verdict="fail", achieved=True)).judge(approval())
        t = gate["trials"][0]
        self.assertIn("oracle=fail controller_achieved=True mismatch=True",
                      next(c for c in t["checks"] if c["name"] == "oracle")["detail"])

    def test_cli_exit_codes(self):
        r = Raw().add("t1", complete_facts())
        ap = r.dir / "approval.json"
        ap.write_text(json.dumps(approval(expires_at="2999-01-01T00:00:00Z")))
        out, pf = r.dir / "gate.json", r.dir / "pf.json"
        self.assertEqual(g.main(["judge", "--raw", str(r.dir), "--approval", str(ap), "--out", str(out),
                                 "--pilot-facts", str(pf)]), 0)
        self.assertEqual(json.loads(pf.read_text())["g7"], "pass")
        self.assertEqual(g.main(["judge", "--raw", str(r.dir), "--out", str(out)]), 3)
        self.assertEqual(g.main(["check-approval", "--approval", str(ap), "--cases", "C06,C08", "--arms", "new"]), 0)
        self.assertEqual(g.main(["check-approval", "--approval", str(ap), "--cases", "C10", "--arms", "new"]), 2)


class Approval(unittest.TestCase):
    def problems(self, ap, cases=("C06", "C08"), arms=("new",), wall=None):
        return g.check_approval(ap, list(cases), list(arms), wall, now=NOW)

    def test_valid(self):
        self.assertEqual(self.problems(approval()), [])

    def test_expired_or_without_expiry(self):
        self.assertIn("approval expired at 2026-11-06T11:00:00Z",
                      self.problems(approval(expires_at="2026-11-06T11:00:00Z")))
        ap = approval()
        ap.pop("expires_at")
        self.assertIn("approval: expires_at is missing", self.problems(ap))

    def test_not_a_human_or_out_of_scope(self):
        self.assertTrue(self.problems(approval(approved_by="operator:claude-code")))
        self.assertTrue(self.problems(approval(), cases=("C10",)))
        self.assertTrue(self.problems(approval(), arms=("old.passive",)))
        ap = approval()
        ap["scope"] = dict(ap["scope"], environment="production")
        self.assertTrue(self.problems(ap))

    def test_token_limits_and_too_long_wall_are_refused(self):
        ap = copy.deepcopy(approval())
        ap["limits"]["max_tokens"] = 1_000_000
        self.assertIn("approval.limits.max_tokens is not accepted (limits are max_usd, max_wall_secs, max_quota_pct)",
                      self.problems(ap))
        self.assertTrue(self.problems(approval(), wall=14400))
        self.assertTrue(self.problems(approval(limits={"max_wall_secs": 7200})))


def with_invocations(extra, drain=None, **kw):
    f = complete_facts()
    f["invocations"] = f["invocations"] + extra
    if drain is not None:
        f["drain"] = drain
    f.update(kw)
    return f


CLEAN_DRAIN = {"deadline_at": "2026-11-06T12:05:00Z", "waited_secs": 3.0, "timed_out": 0}


class DrainAndLaunch(unittest.TestCase):
    """ADR 2026-11-06-cos-run-launch-accounting-and-drain D5-4: judge の起動前・drain の扱い。"""

    def judge(self, facts):
        return Raw().add("t1", facts).judge(approval())

    def test_clean_facts_with_drain_pass_g7(self):
        gate = self.judge(with_invocations([], CLEAN_DRAIN))
        self.assertEqual((gate["verdict"], gate["g7"], gate["cos_usage_null"], gate["cos_not_launched"],
                          gate["cos_drain_timeout"]), ("pass", "pass", 0, 0, 0))
        self.assertEqual(check(gate, "t1", "drain"), "pass")

    def test_not_launched_cos_run_is_not_unknown_cost_but_fails_g7(self):
        nl = {"at": 4, "role": "cos", "usage": None, "launch": "not_launched", "prelaunch_reason": "route_unavailable"}
        gate = self.judge(with_invocations([nl], CLEAN_DRAIN))
        self.assertEqual(check(gate, "t1", "usage_complete"), "pass")
        self.assertEqual(check(gate, "t1", "cos_runs"), "pass")  # 起動した CoS run の数に入れない（1 本のまま）
        self.assertEqual(gate["trials"][0]["roles"]["cos"], 1)
        self.assertEqual(check(gate, "t1", "cos_not_launched"), "fail")
        self.assertEqual(next(c for c in gate["checks"] if c["name"] == "cost_cap")["state"], "pass")
        self.assertEqual((gate["g7"], gate["cos_not_launched"], gate["cos_usage_null"]), ("fail", 1, 0))

    def test_drain_timeout_is_unknown_and_g7_fails_without_zero_usd(self):
        late = {"at": 4, "role": "cos", "usage": None, "launch": "launched", "drain_timeout": True}
        drain = {**CLEAN_DRAIN, "timed_out": 1}
        gate = self.judge(with_invocations([late], drain))
        self.assertEqual(gate["verdict"], "unknown")
        self.assertEqual((gate["g7"], gate["cos_drain_timeout"], gate["cos_usage_null"]), ("fail", 1, 0))
        self.assertEqual(check(gate, "t1", "drain"), "unknown")
        self.assertIsNone(gate["totals"]["usd"])
        self.assertEqual(next(c for c in gate["checks"] if c["name"] == "cost_cap")["state"], "unknown")

    def test_wall_limit_end_is_unknown_even_without_open_runs(self):
        # 試行の終わり方は facts の end（driver の wait_end。付記 2026-12-08 trial-cut）。drain に別の印は持たない。
        gate = self.judge(with_invocations([], CLEAN_DRAIN, end="wall_limit"))
        self.assertEqual((gate["verdict"], check(gate, "t1", "drain")), ("unknown", "unknown"))

    def test_unrecorded_launch_counts_as_launched_usage_null(self):
        null = {"at": 4, "role": "cos", "usage": None, "launch": "unrecorded"}
        gate = self.judge(with_invocations([null], CLEAN_DRAIN))
        self.assertEqual((gate["verdict"], gate["cos_usage_null"]), ("unknown", 1))

    def test_old_raw_without_launch_or_drain_reads_as_before(self):
        null = {"at": 4, "role": "cos", "usage": None}
        facts = with_invocations([null, dict(null, at=5), dict(null, at=6)])
        gate = self.judge(facts)
        self.assertEqual((gate["verdict"], gate["g7"], gate["cos_usage_null"]), ("unknown", "fail", 3))
        self.assertEqual(check(gate, "t1", "drain"), "info")

    def test_config_stub_stays_pending_with_drain_fields_null(self):
        gate = Raw().add("t1", with_invocations([], CLEAN_DRAIN), label="config-stub").judge(approval())
        self.assertEqual((gate["g7"], gate["cos_usage_null"], gate["cos_not_launched"], gate["cos_drain_timeout"]),
                         ("pending", None, None, None))
        pf = g.pilot_facts(gate)
        self.assertEqual((pf["g7"], pf["cos_usage_null"], pf["cos_drain_timeout"]), ("pending", None, None))


# ---- SetupRates: 試行の daemon の config が開始時の戦略 v1 の setup の run の料金を持つ ----
# daemon・cargo・LLM・外部 network を使わない。repo の fixtures（public/C11・C06）で driver.Trial を作り、write_config が書く
# config.toml を tomllib で読む。
# 守る不変条件（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 段 pilot-fix）:
# - C11 の setup の daemon（harness は stub）で走った run の model は、--harness config の試行の daemon の config の
#   [budget_rates] にも setup の daemon と同じ値で載る。daemon の予算（task_ops::project_budget）は案件の run を自分の config の
#   料金で数え直し、料金の無い run を usd_unknown として pc/guard/budget で止める（12-08 12:30Z の実 LLM の pilot の C11 new s1 は
#   root 0 のまま blocked）。setup の model は route（[cos].route_candidates・[llm_sources] の models）には入れない。
# - --llm-config に同じ model の表が同じ値であれば表は 1 つ（TOML の二重定義にしない）。値が違えば daemon を起こす前に止める。
# - setup の無い case（C06）の試行の config には足さない。launcher の config-stub の TOML（同じ表を持つ）では表は 1 つのまま。
# 既存の試験で検出できない理由: stub と config-stub は試行の daemon の config に model-1 の料金を自分で持つ（stub は driver の stub の
# TOML、config-stub は launcher の TOML）ので、試行の config が料金を持たない形（--harness config）を通る試験が無かった。
FIXTURES = ROOT / "tests/fixtures/long-horizon"
LAUNCHER = HERE.parent / "long-horizon-pilot-llm.sh"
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


class TrialConfigCase(unittest.TestCase):
    """SetupRates と TrialBudget の共有の helper（試験は持たない）: driver.Trial を作り write_config の config.toml を読む。"""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        # Trial は token の私的な dir を mkdtemp で作る。試験の dir の下に作らせて一緒に消す。
        patch = mock.patch.object(driver.tempfile, "tempdir", str(self.dir))
        patch.start()
        self.addCleanup(patch.stop)
        self.addCleanup(self.tmp.cleanup)

    def trial(self, case, llm_toml, harness="config", extra=()):
        # 引数は driver の argparse で組む（launcher と同じ形。足した引数は既定値で入る）。--max-usd-per-day は launcher が
        # --harness config の試行に渡す値（C11 の usd_per_trial 6.0）。
        llm = self.dir / "llm.toml"
        llm.write_text(llm_toml)
        a = driver.arg_parser().parse_args([
            "--state", str(self.dir / f"state-{case}"), "--out", str(self.dir / "out"), "--fixtures", str(FIXTURES),
            "--bundle", str(self.dir / "bundle"), "--celeris", "/nonexistent/celeris",
            "--script-deploy", "/nonexistent/script-deploy", "--case", case, "--harness", harness,
            "--llm-config", str(llm), "--cos-route", COS_ROUTE, "--cos-max-turns", "40", "--cos-max-wall", "1800",
            "--max-usd-per-day", "6.0", *extra])
        return driver.Trial(a)

    def config(self, t, allowed, setup=False):
        t.write_config(allowed, setup=setup)
        text = (t.home / "config.toml").read_text()
        return text, tomllib.loads(text)

    def trial_config(self, t):
        t.pid = "P1"
        return self.config(t, ["P1"])


class SetupRates(TrialConfigCase):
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

    def test_setup_rates_config_stub_toml_is_kept_once(self):
        # launcher の config-stub の TOML（--llm-config の代わり）は model-1 の料金を自分で持つ。同じ値なので足さない。
        body = LAUNCHER.read_text().split('cat >"$work/config-stub.toml" <<TOML\n', 1)[1].split("\nTOML\n", 1)[0]
        for var in ("$delay_arg", "$forge_arg", "$max_runs_line"):
            body = body.replace(var, "")
        body = body.replace("$agent", "stub_harness.py")
        self.assertIn('[budget_rates."model-1"]', body)
        self.assertEqual(driver.setup_rates_for_trial(body), "")
        t = self.trial("C11", body)
        text, _ = self.trial_config(t)
        self.assertEqual(text.count('[budget_rates."model-1"]'), 1, text)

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


# ---- TrialBudget: 試行の daemon の config の [project_controller.budget] ----
# daemon・cargo・LLM・外部 network を使わない。SetupRates と同じく driver.Trial の write_config が書く config.toml を tomllib で読む。
# 守る不変条件（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（unit trial-cos-cap））:
# - 試行の daemon（setup の daemon も同じ config を書く）の [project_controller.budget] max_cos_inputs_per_day は driver の引数
#   --max-cos-inputs-per-day の値（既定 30）。daemon の予算の guard（task_ops::project_budget::exceeded）は案件の CoS の chat run の
#   起動数をこの上限と比べる。書かなければ daemon の既定の 10 になり、規則 9b の経路の試行（CoS の chat run 10 件: 受信箱の一次対応 6・
#   root の完了の要約 2・controller の CoS 入力 2）は試行 2 の root の到達の後に budget:cos_inputs で止まる（unit standin-e2e-c の c2〜c4）。
# - max_roots_per_day（既定 10）・max_usd_per_day（--max-usd-per-day。launcher が試行の USD の上限を渡す）は今までどおり。表の欄はこの 3 つだけ。
# 既存の試験で検出できない理由: SetupRates は config の [budget_rates] と route だけを読み、[project_controller.budget] を読む試験は無かった。
# test-strategy-pivot-stub.sh は daemon と cargo の build を伴い、止まりを end=blocked としてしか示さない。
class TrialBudget(TrialConfigCase):
    def budget(self, case="C11", harness="config", extra=(), setup=False):
        t = self.trial(case, LLM_CONFIG, harness=harness, extra=extra)
        if setup:
            return self.config(t, [], setup=True)[1]["project_controller"]["budget"]
        return self.trial_config(t)[1]["project_controller"]["budget"]

    def test_trial_budget_cos_inputs_default_is_30(self):
        self.assertEqual(driver.arg_parser().get_default("max_cos_inputs_per_day"), 30)
        for case, harness, setup in (("C11", "config", False), ("C11", "stub", False), ("C06", "config", False),
                                     ("C11", "config", True)):
            with self.subTest(case=case, harness=harness, setup=setup):
                b = self.budget(case, harness, setup=setup)
                self.assertEqual(b, {"max_roots_per_day": 10, "max_usd_per_day": 6.0, "max_cos_inputs_per_day": 30})

    def test_trial_budget_cos_inputs_follows_the_argument(self):
        b = self.budget(extra=("--max-cos-inputs-per-day", "12", "--max-roots-per-day", "4"))
        self.assertEqual(b, {"max_roots_per_day": 4, "max_usd_per_day": 6.0, "max_cos_inputs_per_day": 12})


if __name__ == "__main__":
    unittest.main()
