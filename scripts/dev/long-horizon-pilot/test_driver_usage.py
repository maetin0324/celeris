#!/usr/bin/env python3
"""driver.collect_usage の単体試験（ADR 2026-11-05-phase3-p0f-usage-counting）。一時 SQLite だけを使う。

    python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py -v

DaemonDelegation: Trial の start・stop・api・deploy_ts は pilot_daemon.py（parent-eval-blind の driver と共有）を呼ぶだけで、
この driver の値（--release pilot・人と operator の token の file・既定の token は人・log の接頭辞 pilot・updated_by
human:pilot・操作の記録 deploy_ts）を渡す。手順そのものは test_pilot_daemon.py が見る。既存の試験は start 等を呼ばないので、
helper に移したときに driver の値が入れ替わっても検出できなかった。
"""
import io
import json
import pathlib
import shutil
import sqlite3
import sys
import tempfile
import types
import unittest
import urllib.error
from datetime import datetime, timezone
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import driver  # noqa: E402

PID = "P1"


def db():
    c = sqlite3.connect(":memory:")
    c.row_factory = sqlite3.Row
    c.executescript(
        "CREATE TABLE tasks (id TEXT, project_id TEXT);"
        "CREATE TABLE runs (task_id TEXT, role TEXT, started_at TEXT, usage_json TEXT);"
        "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
        "CREATE TABLE chat_runs (thread_id TEXT, started_at TEXT, usage_json TEXT, "
        "run_id TEXT DEFAULT (lower(hex(randomblob(4)))), state TEXT, reason TEXT, finished_at TEXT, "
        "launched_at TEXT, prelaunch_reason TEXT, launch_tracked INTEGER);"
        "INSERT INTO tasks VALUES ('T1','P1'),('T2','OTHER');"
        "INSERT INTO chat_threads VALUES ('H1','P1'),('H2','OTHER');")
    return c


def u(i, o, cr=0, cc=0, usd=0.1):
    return json.dumps({"input_tokens": i, "output_tokens": o, "cache_read_tokens": cr, "cache_creation_tokens": cc,
                       "cost_usd": usd})


def secs(iso):
    return 0 if not iso else int(iso[-3:-1])


class CollectUsage(unittest.TestCase):
    def test_cos_and_runs_are_summed_with_cache_separate(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)", (u(100, 10, 5, 7),))
        c.execute("INSERT INTO runs VALUES ('T2','worker','2026-01-01T00:00:11Z',?)", (u(9999, 9999),))
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H1','2026-01-01T00:00:05Z',?)", (u(40, 4, 1, 2),))
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H2','2026-01-01T00:00:06Z',?)", (u(9999, 9999),))
        inv, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, missing), (154, 15, None))
        self.assertAlmostEqual(usd, 0.2)  # 他の案件の行（T2・H2）は足さない
        self.assertEqual([(i["role"], i["at"]) for i in inv], [("cos", 5), ("worker", 10)])
        self.assertEqual(inv[0]["usage"]["input_tokens"], 40)

    def test_old_cache_key_is_not_read_and_counts_as_missing(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)",
                  (json.dumps({"input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 50,
                               "cost_usd": 0.1}),))
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "cache_missing:1"))

    def test_null_cos_usage_sets_missing_and_tokens_null(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)", (u(1, 1),))
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H1','2026-01-01T00:00:05Z',NULL)")
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H1','2026-01-01T00:00:06Z',NULL)")
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "cos_usage_null:2"))

    def test_null_run_usage_and_both_reasons(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',NULL)")
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H1','2026-01-01T00:00:05Z',NULL)")
        _, tokens, _, _, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertIsNone(tokens)
        self.assertEqual(missing, "run_usage_null:1,cos_usage_null:1")

    def test_stub_keeps_tier_stub(self):
        c = db()
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json) VALUES ('H1','2026-01-01T00:00:05Z',NULL)")
        _, tokens, _, _, missing = driver.collect_usage(c, PID, "stub", secs)
        self.assertEqual((tokens, missing), (None, "tier=stub"))

    def test_usd_missing_is_not_added_as_zero(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)", (u(1, 1),))
        c.execute("INSERT INTO runs VALUES ('T1','reviewer','2026-01-01T00:00:11Z',?)",
                  (json.dumps({"input_tokens": 1, "output_tokens": 1, "cache_read_tokens": 0,
                               "cache_creation_tokens": 0, "cost_usd": None}),))
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "usd_missing:1"))


# 起動しなかった reviewer の run の D1 の usage（ADR 2026-12-09-unlaunched-reviewer-run-usage の付記 2026-12-10（unit pivot-fix2））。
# Rust の試験 review_unlaunched_reviewer_cache_zero_usage が assert する runs.usage_json と同じ JSON。
D1_USAGE = '{"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_creation_tokens":0,"cost_usd":0.0}'
# 修復前の D1 の usage（実 LLM の C11 の pivot の再試行 2026-12-10 05:57Z、試行 eb0e3c7b6e54e246 の reviewer の run 3 件の行）。
D1_USAGE_BEFORE = '{"input_tokens":0,"output_tokens":0,"cost_usd":0.0}'


class UnlaunchedReviewerUsage(unittest.TestCase):
    """起動しなかった reviewer の run の usage（D1）を collect_usage がどう数えるか。

    守る不変条件: 修復後の D1 の行は既知の 0（token・cache・USD とも 0）として足し、missing を立てない（pilot_budget が
    usd_missing で試行を止めない）。cache の欄が無い旧い形の行は、これまでどおり cache_missing に数えて欠測を 0 として足さない。
    既存の試験で検出できない理由: CollectUsage の試験の行は u() の 5 欄そろいか、欄を欠いた人工の行だけで、Rust が D1 の枝で
    書く JSON（cost_usd 0.0・token 0）を入れた試験が無かった。実 LLM の再試行は D1 の行 3 件の cache_missing で止まった。"""

    def test_d1_usage_after_the_fix_adds_known_zero(self):
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','reviewer','2026-01-01T00:00:12Z',?)", (D1_USAGE,))
        inv, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, usd, missing), (0, 0, 0.0, None))
        self.assertEqual([(i["role"], i["usage"]) for i in inv], [("reviewer", json.loads(D1_USAGE))])
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)", (u(100, 10, 5, 7),))
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, missing), (110, 12, None))
        self.assertAlmostEqual(usd, 0.1)  # D1 の行は 0 を足す

    def test_d1_usage_before_the_fix_counts_as_cache_missing(self):
        c = db()
        for at in ("00:00:51", "00:01:27", "00:02:08"):  # 試行開始から 51・87・128 秒
            c.execute("INSERT INTO runs VALUES ('T1','reviewer',?,?)", (f"2026-01-01T{at}Z", D1_USAGE_BEFORE))
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "cache_missing:3"))


def chat(c, run, started, usage=None, finished=None, launched=None, reason=None, tracked=1, thread="H1"):
    c.execute("INSERT INTO chat_runs (run_id, thread_id, started_at, usage_json, finished_at, launched_at, "
              "prelaunch_reason, launch_tracked) VALUES (?,?,?,?,?,?,?,?)",
              (run, thread, started, usage, finished, launched, reason, tracked))


class CollectLaunchBoundary(unittest.TestCase):
    """ADR 2026-11-06-cos-run-launch-accounting-and-drain D1・D5-3: 起動前に終わった run だけを欠測から外す。"""

    def test_prelaunch_run_is_not_a_cos_usage_null(self):
        c = db()
        chat(c, "a", "2026-01-01T00:00:05Z", u(40, 4), finished="2026-01-01T00:00:08Z", launched="2026-01-01T00:00:06Z")
        chat(c, "b", "2026-01-01T00:00:09Z", finished="2026-01-01T00:00:09Z", reason="route_unavailable")
        inv, tokens, _, usd, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, missing), (44, None))
        self.assertAlmostEqual(usd, 0.1)
        by = {i["at"]: i for i in inv}
        self.assertEqual((by[5]["launch"], by[5]["slot_wait_secs"]), ("launched", 1))
        self.assertEqual((by[9]["launch"], by[9]["prelaunch_reason"], by[9]["usage"]),
                         ("not_launched", "route_unavailable", None))

    def test_started_run_with_null_usage_still_counts(self):
        c = db()
        chat(c, "a", "2026-01-01T00:00:05Z", finished="2026-01-01T00:00:08Z", launched="2026-01-01T00:00:06Z")
        _, tokens, _, _, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((tokens, missing), (None, "cos_usage_null:1"))

    def test_old_rows_and_unknown_reasons_stay_unknown(self):
        c = db()
        chat(c, "old", "2026-01-01T00:00:05Z", finished="2026-01-01T00:00:06Z", tracked=0, reason="route_unavailable")
        chat(c, "odd", "2026-01-01T00:00:07Z", finished="2026-01-01T00:00:08Z", reason="made_up")
        chat(c, "none", "2026-01-01T00:00:09Z", finished="2026-01-01T00:00:09Z")
        inv, _, _, _, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual(missing, "cos_usage_null:3")
        self.assertEqual({i["launch"] for i in inv}, {"unrecorded"})

    def test_drain_timeout_is_counted_separately_and_includes_unstarted_rows(self):
        c = db()
        chat(c, "late", "2026-01-01T00:00:05Z", launched="2026-01-01T00:00:06Z")  # 終わっていない
        chat(c, "queued", None)
        inv, tokens, cache, usd, missing = driver.collect_usage(c, PID, "claude-code", secs, {"late", "queued"})
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "cos_drain_timeout:2"))
        self.assertTrue(all(i.get("drain_timeout") for i in inv))
        # stub でも timeout は数える（stub は tier=stub と並ぶ）。
        self.assertEqual(driver.collect_usage(c, PID, "stub", secs, {"late"})[4], "tier=stub,cos_drain_timeout:1")

    def test_old_db_without_launch_columns_reads_as_unrecorded(self):
        c = sqlite3.connect(":memory:")
        c.row_factory = sqlite3.Row
        c.executescript(
            "CREATE TABLE tasks (id TEXT, project_id TEXT);"
            "CREATE TABLE runs (task_id TEXT, role TEXT, started_at TEXT, usage_json TEXT);"
            "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
            "CREATE TABLE chat_runs (run_id TEXT, thread_id TEXT, state TEXT, reason TEXT, started_at TEXT, "
            "finished_at TEXT, usage_json TEXT);"
            "INSERT INTO chat_threads VALUES ('H1','P1');"
            "INSERT INTO chat_runs VALUES ('x','H1','failed','r','2026-01-01T00:00:05Z','2026-01-01T00:00:06Z',NULL);")
        inv, _, _, _, missing = driver.collect_usage(c, PID, "claude-code", secs)
        self.assertEqual((missing, inv[0]["launch"]), ("cos_usage_null:1", "unrecorded"))


class AppendOnly(unittest.TestCase):
    def test_gone_and_changed_rows_are_counted(self):
        c = sqlite3.connect(":memory:")
        c.execute("CREATE TABLE events (id INTEGER PRIMARY KEY, json TEXT)")
        c.executemany("INSERT INTO events VALUES (?, ?)", [(1, "{}"), (2, "{}"), (3, "{}")])
        seen = driver.events_digest(c)
        self.assertEqual(driver.append_only_violations(seen, driver.events_digest(c)), (0, 0))
        c.execute("INSERT INTO events VALUES (4, '{}')")
        self.assertEqual(set(driver.events_digest(c, 3)), {4})
        c.execute("UPDATE events SET json = '{\"x\":1}' WHERE id = 2")
        c.execute("DELETE FROM events WHERE id = 3")
        self.assertEqual(driver.append_only_violations(seen, driver.events_digest(c)), (1, 1))


class CosRejections(unittest.TestCase):
    def test_launch_rejections_are_counted_per_project(self):
        c = db()
        c.execute("CREATE TABLE cos_operations (thread_id TEXT, state TEXT, reason TEXT)")
        c.executemany("INSERT INTO cos_operations VALUES (?, ?, ?)", [
            ("H1", "rejected", "rejected: the project controller is enabled for this project and launches its "
                               "next root; requested reason: x"),
            ("H1", "rejected", "rejected: other"),
            ("H1", "applied", "ok"),
            ("H2", "rejected", "launches its next root")])
        self.assertEqual(driver.cos_rejections(c, PID), (2, 1))


class CosSkills(unittest.TestCase):
    def test_cos_skills_are_installed_from_the_repo(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            kb = pathlib.Path(d)
            driver.install_cos_skills(kb)
            for name in driver.COS_SKILLS:
                self.assertTrue((kb / "skills" / name / "SKILL.md").is_file(), name)

    def test_failed_cos_runs_are_counted_by_reason(self):
        c = db()
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json, state, reason) VALUES "
                  "('H1','2026-01-01T00:00:05Z',NULL,'failed','CoS skills unavailable: cos-operator')")
        c.execute("INSERT INTO chat_runs (thread_id, started_at, usage_json, state, reason) VALUES "
                  "('H2','2026-01-01T00:00:05Z',NULL,'failed','x')")
        self.assertEqual(driver.cos_run_failures(c, PID), {"CoS skills unavailable: cos-operator": 1})



class DaemonDelegation(unittest.TestCase):
    def trial(self):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(celeris="/x/celeris", script_deploy="/x/script-deploy", bundle="/x/dist")
        t.home = pathlib.Path("/x/home")
        t.db = t.home / "celeris.sqlite3"
        t.base = "http://127.0.0.1:1"
        t.human_token, t.operator_token = "human-tok", "op-tok"
        t.human_token_file, t.operator_token_file = pathlib.Path("/s/human.token"), pathlib.Path("/s/operator.token")
        t.proc, t.ops, t.t0 = None, [], None
        return t

    def test_start_and_stop_pass_the_pilot_release_and_both_tokens(self):
        t = self.trial()
        with mock.patch.object(driver.pilot_daemon, "start", return_value="PROC") as start, \
                mock.patch.object(driver.pilot_daemon, "stop") as stop:
            t.start()
            self.assertEqual(t.proc, "PROC")
            start.assert_called_once_with("/x/celeris", t.home, "pilot",
                                          [(t.human_token_file, "human-tok"), (t.operator_token_file, "op-tok")],
                                          t.api, driver.die)
            t.stop()
            stop.assert_called_once_with("PROC")
            self.assertIsNone(t.proc)

    def test_api_uses_the_human_token_unless_given_and_the_pilot_prefix(self):
        t = self.trial()
        with mock.patch.object(driver.pilot_daemon, "api", return_value={"ok": 1}) as api:
            self.assertEqual(t.api("GET", "/p"), {"ok": 1})
            t.api("POST", "/q", {"b": 1}, token="op-tok")
        self.assertEqual(api.call_args_list, [
            mock.call("http://127.0.0.1:1", "human-tok", "GET", "/p", None, log="pilot"),
            mock.call("http://127.0.0.1:1", "op-tok", "POST", "/q", {"b": 1}, log="pilot")])

    def test_deploy_ts_passes_human_pilot_and_records_the_op(self):
        t = self.trial()
        with mock.patch.object(driver.pilot_daemon, "deploy_ts", return_value="SHA") as deploy:
            t.deploy_ts()
        deploy.assert_called_once_with("/x/script-deploy", "/x/dist", t.home / "state", t.db, "human:pilot",
                                       t.api, t.stop, driver.die)
        self.assertEqual([(o["step"], o["bundle_sha256"], o["mode_seed"]) for o in t.ops],
                         [("deploy_ts", "SHA", "synthetic: temp DB only")])


def escalate_row(key, root, failed=False):
    """判断の記録の行（proposal_json は TS の提案の形: proposal.action の escalate）。"""
    action = {"kind": "escalate", "category": "explicit_human", "question_key": key, "summary": "s", "options": [],
              "evidence_refs": [f"task:{root}", "artifact:x/goal-grader/o1/verdict.json"]}
    return json.dumps({"proposal": {"action": action, "explanation": {"rule_id": "pc/reach-record"}}}), \
        "failed" if failed else "applied"


class ReachRecord(unittest.TestCase):
    """D6（ADR 2026-12-06-goal-loop-controller-holder）の人の代役: 到達の記録の要求ごとに、公開の検査で確かめてから
    人の API で 1 回だけ記録する。

    守る不変条件: (1) 同じ key には記録を 1 回しか送らない（検査が落ちて断った key も 2 回目を試さない）。(2) 公開の検査が
    1 つでも落ちた Outcome は記録しない。(3) 記録は人の token の `POST …/roadmap/outcomes/<o>/status`（reached、evidence
    task:<root>）だけで、ops と facts の human_ops（class record）に残る。(4) Roadmap は提案の版を人の token で承認する。
    既存の試験で検出できない理由: これまでの driver は Roadmap も到達の記録も扱わず、単体試験は collect_usage と daemon の委譲
    だけを見ていた。pilot の E2E（test-long-horizon-pilot.sh 段 2）は数（pc/reach-record 4 件）しか見ないので、同じ key に
    2 回送る・検査を飛ばして記録する退行は E2E では分からない（daemon が 2 回目を 409 等で断っても数は変わらない）。"""

    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-reach-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.conn = sqlite3.connect(self.tmp / "celeris.sqlite3")
        self.conn.execute("CREATE TABLE project_controller_decisions (id TEXT, project_id TEXT, proposal_json TEXT, "
                          "effect_state TEXT, created_at TEXT)")
        self.conn.commit()

    def decision(self, did, key, root, failed=False, pid=PID, at="2026-01-01T00:00:01Z"):
        pj, state = escalate_row(key, root, failed)
        self.conn.execute("INSERT INTO project_controller_decisions VALUES (?,?,?,?,?)", (did, pid, pj, state, at))
        self.conn.commit()

    def trial(self, checks):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(arm="new", coalesce_secs=1)
        t.db, t.pid, t.repo, t.ops, t.t0 = self.tmp / "celeris.sqlite3", PID, self.tmp, [], 0.0
        t.reach_records, t.last_reach_at, t.roadmap_version = {}, None, None
        t.outcomes = [{"id": "o1", "title": "T1", "acceptance": ["a-o1: x"], "depends_on": []},
                      {"id": "o2", "title": "T2", "acceptance": ["a-o2: y"], "depends_on": ["o1"]}]
        t.outcome_checks = [{"outcome": "o1", "checks": checks, "source": "public/C08/case.json#o1.acceptance"},
                            {"outcome": "o2", "checks": [{"cmd": "true", "expect_exit": 0}], "source": "s2"}]
        t.calls = []
        def api(method, path, body=None, token=None):
            t.calls.append((method, path, body, token))
            if path.endswith("/roadmap/proposals"):
                return {"version": 7, "status": "proposed"}
            if path.endswith("/decide"):
                return {"version": 7, "status": "approved"}
            return {"added": 1}
        def api_status(method, path, body=None, token=None):
            t.calls.append((method, path, body, token))
            return t.status, {"code": "roadmap_evidence_invalid"} if t.status != 200 else {"version": 7}
        t.status = 200
        t.api, t.api_status = api, api_status
        return t

    def test_reach_record_asks_reads_the_escalate_keys_in_order_and_skips_failed_and_other_keys(self):
        self.decision("d1", "reach_record:o1:0123456789abcdef", "R1")
        self.decision("d2", "attempts_exhausted:o2", "R2", at="2026-01-01T00:00:02Z")
        self.decision("d3", "reach_record:o2:fedcba9876543210", "R3", failed=True, at="2026-01-01T00:00:03Z")
        self.decision("d4", "reach_record:o2:fedcba9876543211", "R4", at="2026-01-01T00:00:04Z")
        self.decision("d5", "reach_record:o9:aaaaaaaaaaaaaaaa", "R9", pid="OTHER", at="2026-01-01T00:00:05Z")
        self.conn.row_factory = sqlite3.Row
        asks = driver.reach_record_asks(self.conn, PID)
        self.assertEqual([(a["key"], a["outcome"], a["root"], a["decision"]) for a in asks],
                         [("reach_record:o1:0123456789abcdef", "o1", "R1", "d1"),
                          ("reach_record:o2:fedcba9876543211", "o2", "R4", "d4")])

    def test_records_once_per_key_after_the_public_checks_pass(self):
        t = self.trial([{"cmd": "true", "expect_exit": 0}, {"cmd": "exit 3", "expect_exit": 3}])
        self.decision("d1", "reach_record:o1:0123456789abcdef", "R1")
        self.assertEqual(t.serve_reach_records(), 1)
        self.assertEqual(t.serve_reach_records(), 0)  # 同じ key に 2 回目は無い
        posts = [c for c in t.calls if c[1].endswith("/roadmap/outcomes/o1/status")]
        self.assertEqual(posts, [("POST", f"/api/v1/projects/{PID}/roadmap/outcomes/o1/status",
                                  {"status": "reached", "evidence_refs": ["task:R1"],
                                   "reason": "pilot: 公開の検査 2 件が通った（reach_record:o1:0123456789abcdef）"}, None)])
        wakes = [c for c in t.calls if c[1].endswith("/controller/wake")]
        self.assertEqual(len(wakes), 1)
        self.assertEqual(wakes[0][2]["idempotency_key"], "reach_record-o1-0123456789abcdef")  # ':' は API が断る
        row = t.reach_records["reach_record:o1:0123456789abcdef"]
        self.assertTrue(row["recorded"])
        self.assertEqual((row["status"], row["outcome"], row["root"]), (200, "o1", "R1"))
        self.assertEqual([r["pass"] for r in row["checks"]], [True, True])
        self.assertEqual([(o["step"], o["key"], o["status"]) for o in t.ops],
                         [("reach_record", "reach_record:o1:0123456789abcdef", 200)])
        self.assertIsNotNone(t.last_reach_at)
        # 新しい判定（別の sha16）の問いは別の key として 1 回答える。
        self.decision("d2", "reach_record:o1:fedcba9876543210", "R1", at="2026-01-01T00:00:02Z")
        self.assertEqual(t.serve_reach_records(), 1)
        self.assertEqual(len([c for c in t.calls if c[1].endswith("/status")]), 2)

    def test_refuses_without_recording_when_a_public_check_fails_and_does_not_retry(self):
        t = self.trial([{"cmd": "true", "expect_exit": 0}, {"cmd": "false", "expect_exit": 0}])
        self.decision("d1", "reach_record:o1:0123456789abcdef", "R1")
        self.assertEqual(t.serve_reach_records(), 1)
        self.assertEqual(t.serve_reach_records(), 0)
        self.assertEqual(t.calls, [])  # 記録も wake も送らない
        row = t.reach_records["reach_record:o1:0123456789abcdef"]
        self.assertFalse(row["recorded"])
        self.assertEqual([r["pass"] for r in row["checks"]], [True, False])
        self.assertEqual([o["step"] for o in t.ops], ["reach_record_refused"])
        self.assertIsNone(t.last_reach_at)

    def test_keeps_an_api_refusal_without_retry_or_wake(self):
        t = self.trial([{"cmd": "true", "expect_exit": 0}])
        t.status = 422
        self.decision("d1", "reach_record:o1:0123456789abcdef", "R1")
        self.assertEqual(t.serve_reach_records(), 1)
        self.assertEqual(t.serve_reach_records(), 0)
        self.assertEqual([c[1].rsplit("/", 1)[-1] for c in t.calls], ["status"])
        row = t.reach_records["reach_record:o1:0123456789abcdef"]
        self.assertEqual((row["recorded"], row["status"], row["code"]), (False, 422, "roadmap_evidence_invalid"))
        self.assertEqual([(o["step"], o["status"], o["code"]) for o in t.ops],
                         [("reach_record", 422, "roadmap_evidence_invalid")])

    def test_propose_roadmap_proposes_the_request_outcomes_and_approves_with_the_human_token(self):
        checks = [{"cmd": "git cat-file -e HEAD:out/o1.txt", "expect_exit": 0}]
        t = self.trial(checks)
        t.propose_roadmap()
        self.assertEqual([c[:2] for c in t.calls], [
            ("POST", f"/api/v1/projects/{PID}/roadmap/proposals"),
            ("POST", f"/api/v1/projects/{PID}/roadmap/proposals/7/decide")])
        proposal = t.calls[0][2]
        self.assertIsNone(proposal["base_version"])
        self.assertEqual([(o["id"], o["title"], o["acceptance"], o["depends_on"], o["checks"]) for o in proposal["outcomes"]],
                         [("o1", "T1", ["a-o1: x"], [], checks), ("o2", "T2", ["a-o2: y"], ["o1"], [{"cmd": "true", "expect_exit": 0}])])
        self.assertEqual(t.calls[1][2]["decision"], "approve")
        self.assertIsNone(t.calls[0][3])  # token を渡さない = 人の token（api の既定）
        self.assertIsNone(t.calls[1][3])
        self.assertEqual(t.roadmap_version, 7)
        self.assertEqual([(o["step"], o["version"], o["outcomes"]) for o in t.ops], [("roadmap_approved", 7, ["o1", "o2"])])

    def test_review_record_marks_the_goal_grader_check_with_its_config_source(self):
        """goal_grader の検査の行は出典が config の欄で、読んだ束の `bundle_id` を持ち、記録は root の reviewer run を開始順に持つ。

        守る不変条件: facts から判定がどの run のものかを辿れる（ADR 2026-12-07-goal-loop-real-llm-loop D1。束は reviewer run が
        `review:<run id>:<outcome id>` で書く）。既存の試験は検査の出典だけを見ており、pilot の E2E（test-long-horizon-pilot.sh
        段 2）は検査の exit しか見ないので、worker の run が置いた判定を数えても検出できなかった。"""
        c = sqlite3.connect(":memory:")
        c.row_factory = sqlite3.Row
        c.execute("CREATE TABLE events (id INTEGER PRIMARY KEY, task_id TEXT, json TEXT)")
        c.execute("CREATE TABLE runs (run_id TEXT, task_id TEXT, role TEXT, seq INTEGER, started_at TEXT)")
        c.executemany("INSERT INTO runs VALUES (?, ?, ?, ?, ?)",
                      [("w1", "T", "worker", 1, "2026-12-07T00:00:00Z"), ("rv2", "T", "reviewer", 3, "2026-12-07T00:02:00Z"),
                       ("rv1", "T", "reviewer", 2, "2026-12-07T00:01:00Z"), ("rvX", "U", "reviewer", 1, "2026-12-07T00:00:00Z")])
        with tempfile.TemporaryDirectory() as d:
            bundle = pathlib.Path(d) / "b.json"
            bundle.write_text(json.dumps({"bundle_id": "review:rv2:o1"}))
            public = "git cat-file -e HEAD:out/o1.txt"
            grader = f"python3 -I {driver.GRADER_SCRIPT} check-verdict --root /w --bundle {bundle} /a/v.json"
            gone = f"python3 -I {driver.GRADER_SCRIPT} check-verdict --root /w --bundle {d}/missing.json /a/v.json"
            for idx, cmd, ok in ((1, public, True), (3, grader, True), (4, gone, False)):
                c.execute("INSERT INTO events (task_id, json) VALUES ('T', ?)", (json.dumps(
                    {"type": "review_command_checked", "run_id": "r", "criterion_idx": idx, "cmd": cmd, "expect_exit": 0,
                     "exit": 0, "timed_out": False, "pass": ok}),))
            rec = driver.review_record(c, "T", [{"text": "a"}], {public: "public/C08/case.json#o1.acceptance"})
        self.assertEqual([(x["criterion"], x["source"], x.get("bundle_id", "-")) for x in rec["command_checks"]],
                         [(1, "public/C08/case.json#o1.acceptance", "-"), (3, driver.GOAL_GRADER_SOURCE, "review:rv2:o1"),
                          (4, driver.GOAL_GRADER_SOURCE, None)])
        self.assertEqual(rec["reviewer_runs"], ["rv1", "rv2"])

class TrialEnd(unittest.TestCase):
    """試行の終わり方 end（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 trial-cut）。

    守る不変条件: (1) wait_end は終わり方を achieved・cancelled・blocked・quiet・wall_limit のどれかに決め、ops に step end の
    1 行（end・phase）を書く。共有の期限に当たれば wall_limit。(2) ops/<trial>.json と facts の end は同じ値で、launcher が出す
    行（end_line）は end・phase・root の状態・wall・Outcome ごとの goal_grader の result を持つ。(3) copy_goal_grader は
    result.json の result を返す。既存の試験で検出できない理由: これまでの driver は期限に当たった試行を drain の
    wall_limit_hit にだけ書き、launcher は試行の終わり方を見ずに exit 0 を返した。final review で config-stub の試行が
    root の作成の前に切られても、試験はどれも落ちなかった（pilot_gate の判定は unknown、launcher は exit 0）。"""

    def trial(self, arm, phases, roots=(), deadline_in=60.0):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(arm=arm, coalesce_secs=1, old_quiet_secs=0, max_wall_secs=300)
        t.ops, t.t0, t.last_reach_at, t.end, t.end_phase = [], 0.0, None, None, None
        t.db, t.pid, t.setup_tasks = fake_trial_db(self), PID, set()  # 走っている run の無い偽の DB（old arm の quiet が読む）
        t.deadline = time_now() + deadline_in
        seq = list(phases)
        t.controller = lambda: {"state": {"phase": seq.pop(0) if len(seq) > 1 else seq[0]}}
        t.root_rows = lambda: [{"status": s} for s in roots]
        t.serve_approvals = t.watch_events = lambda: None
        t.serve_reach_records = lambda: 0
        t.proc = types.SimpleNamespace(poll=lambda: None)
        return t

    def ends(self, t):
        with mock.patch.object(driver.time, "sleep", lambda _s: None):
            t.wait_end()
        return t.end, t.end_phase, [(o["step"], o.get("end"), o.get("phase")) for o in t.ops if o["step"] == "end"]

    def test_new_arm_ends_with_the_controller_phase(self):
        self.assertEqual(self.ends(self.trial("new", ["active", "achieved"], ["done"])),
                         ("achieved", "achieved", [("end", "achieved", "achieved")]))
        self.assertEqual(self.ends(self.trial("new", ["active", "cancelled"])),
                         ("cancelled", "cancelled", [("end", "cancelled", "cancelled")]))
        self.assertEqual(self.ends(self.trial("new", ["blocked"], ["done"])),
                         ("blocked", "blocked", [("end", "blocked", "blocked")]))

    def test_old_arm_ends_quiet_without_active_roots(self):
        self.assertEqual(self.ends(self.trial("old.passive", ["active"], ["done"])),
                         ("quiet", "active", [("end", "quiet", "active")]))

    def test_deadline_ends_with_wall_limit_and_the_last_phase(self):
        t = self.trial("new", ["active"], deadline_in=-1.0)
        self.assertEqual(self.ends(t), ("wall_limit", None, [("end", "wall_limit", None)]))
        self.assertEqual(next(o for o in t.ops if o["step"] == "end")["secs"], 300)  # end の後に op open_decisions_at_end が続く
        t = self.trial("old.passive", ["active"], ["running"], deadline_in=0.0)
        self.assertEqual(self.ends(t)[0], "wall_limit")
        self.assertIn(t.end, driver.END_VALUES)

    def test_end_line_has_end_phase_roots_wall_and_grader_results(self):
        rec = {"case": "C11", "arm": "new", "seed": 1, "end": "achieved", "phase": "achieved", "root_statuses": ["done"],
               "wall_secs": 46, "goal_grader": {"o2": {"result": None}, "o1": {"result": "reached"}}}
        self.assertEqual(driver.end_line(rec), "trial C11 new s1 end=achieved phase=achieved roots=done wall=46 "
                                               "goal_grader=o1:reached,o2:-")
        cut = {**rec, "end": "wall_limit", "phase": None, "root_statuses": [], "wall_secs": 1, "goal_grader": {}}
        self.assertEqual(driver.end_line(cut), "trial C11 new s1 end=wall_limit phase=- roots=- wall=1 goal_grader=-")

    def test_copy_goal_grader_returns_the_result(self):
        with tempfile.TemporaryDirectory() as d:
            src = pathlib.Path(d) / "art" / "goal-grader" / "o1"
            src.mkdir(parents=True)
            (src / "result.json").write_text(json.dumps({"result": "reached"}))
            reviews = [{"command_checks": [{"source": driver.GOAL_GRADER_SOURCE,
                                            "cmd": f"python3 -I g.py check-verdict --root /w --bundle {src}/bundle.json v"}]}]
            got = driver.copy_goal_grader(reviews, pathlib.Path(d) / "out", pathlib.Path(d))
        self.assertEqual(got, {"o1": {"files": ["result.json"], "check_exit": None, "result": "reached"}})


# decisions の列のうち project_decisions が読むもの（migrations の同じ名の表と列）。finish が書く op open_decisions_at_end が読む
# （進捗 2026-12-07-goal-loop-real-llm/pivot-fix7/driver-end.md）。本物の一時 DB には常にある表で、空なら op の decisions は []。
DECISIONS_TABLE = ("CREATE TABLE decisions (id TEXT PRIMARY KEY, task_id TEXT NOT NULL, key TEXT NOT NULL, status TEXT NOT NULL, "
                   "json TEXT NOT NULL, created_at TEXT NOT NULL);")


def fake_trial_db(case):
    """wait_end が読む表（tasks・runs・chat_threads・chat_runs と、finish の op open_decisions_at_end が読む decisions）だけの一時
    SQLite。path を返す。"""
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-quiet-"))
    case.addCleanup(shutil.rmtree, tmp, True)
    c = sqlite3.connect(tmp / "celeris.sqlite3")
    c.executescript(
        "CREATE TABLE tasks (id TEXT, project_id TEXT, status TEXT, json TEXT);"
        "CREATE TABLE runs (run_id TEXT, task_id TEXT, role TEXT, started_at TEXT, finished_at TEXT, usage_json TEXT);"
        "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
        "CREATE TABLE chat_runs (run_id TEXT, thread_id TEXT, state TEXT, reason TEXT, started_at TEXT, finished_at TEXT, "
        "usage_json TEXT, launched_at TEXT, prelaunch_reason TEXT, launch_tracked INTEGER);"
        f"{DECISIONS_TABLE}"
        f"INSERT INTO chat_threads VALUES ('H1', '{PID}'), ('H2', 'OTHER');")
    c.commit()
    c.close()
    return tmp / "celeris.sqlite3"


class QuietInFlight(unittest.TestCase):
    """old arm の quiet と実行中の run（進捗 2026-12-07-goal-loop-real-llm/pilot-fix/quiet-inflight.md）。

    守る不変条件: old arm の wait_end は、案件の CoS chat run のうち起動済み（または起動前と言い切れない）で終わっていない行
    （pilot_drain.read_chat_runs・launch_state）と、案件の task の runs のうち finished_at の無い行（setup の task を除く）が
    1 件でもある間は quiet で終えない。その間は quiet_since を今に戻し、最後の run が終わってから old_quiet_secs 待つ。
    終わった行（usage の無い interrupted も）・起動前に終わった行・他の案件の行は quiet を止めない。終わり方の値（END_VALUES）と
    new arm の判定は変えない。

    既存の試験で検出できない理由: TrialEnd の old arm の試験は controller と root_rows を lambda にし、DB を読まなかった。
    run の実行中かどうかは wait_end の判定に入っておらず、試験も run の行を持たなかった。実 LLM の pilot
    （2026-12-08 12:40Z、facts a39e59dabc954363）では、human_message（5.5 秒）の後の CoS chat run が走っている間に 15.7 秒で
    quiet になり、drain の間に CoS が root を作って worker run（45 秒）を起こし、daemon の停止で worker が切られて usage の
    cost_usd が欠け、試行は usd_missing で止まった。下の試験はこの順を注入した時計と偽の DB で再現する。"""

    T0 = 1000.0

    def setUp(self):
        self.now = self.T0
        self.timeline = []  # (仮想の秒, DB を書く関数)。時計が進むと順に当てる。

    def write(self, sql, *args):
        c = sqlite3.connect(self.t.db)
        c.execute(sql, args)
        c.commit()
        c.close()

    def at(self, secs, sql, *args):
        self.timeline.append((secs, sql, args))

    def trial(self, arm="old.passive", phase="active", old_quiet_secs=10, deadline_in=600.0):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(arm=arm, coalesce_secs=1, old_quiet_secs=old_quiet_secs, max_wall_secs=deadline_in)
        t.ops, t.t0, t.last_reach_at, t.end, t.end_phase = [], self.T0, None, None, None
        t.db, t.pid, t.setup_tasks = fake_trial_db(self), PID, {"SETUP"}
        t.deadline = self.T0 + deadline_in
        t.controller = lambda: {"state": {"phase": phase}}
        t.serve_approvals = t.watch_events = lambda: None
        t.serve_reach_records = lambda: 0
        t.proc = types.SimpleNamespace(poll=lambda: None)
        self.t = t
        return t

    def sleep(self, secs):
        self.now += secs
        while self.timeline and self.timeline[0][0] <= self.now - self.T0:
            _, sql, args = self.timeline.pop(0)
            self.write(sql, *args)

    def run_wait_end(self):
        self.timeline.sort(key=lambda x: x[0])
        clock = types.SimpleNamespace(time=lambda: self.now, sleep=self.sleep)
        with mock.patch.object(driver, "time", clock), mock.patch("builtins.print"):
            self.t.wait_end()
        end = [o for o in self.t.ops if o["step"] == "end"]
        self.assertEqual(len(end), 1)
        return self.t.end, end[0]["at"]

    def test_quiet_waits_for_the_cos_chat_run_and_the_worker_run_it_starts(self):
        # pilot の順: CoS chat run（0〜63 秒）が 45 秒で root を作り worker run（45〜90 秒）を起こす。
        self.trial()
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,'s','',NULL,'l',NULL,1)")
        self.at(45, "INSERT INTO tasks VALUES ('R1', ?, 'running', '{}')", PID)
        self.at(45, "INSERT INTO runs VALUES ('w1','R1','worker','s',NULL,NULL)")
        self.at(63, "UPDATE chat_runs SET state='completed', finished_at='f', usage_json='{}' WHERE run_id='c1'")
        self.at(90, "UPDATE runs SET finished_at='f', usage_json='{}' WHERE run_id='w1'")
        self.at(90, "UPDATE tasks SET status='done' WHERE id='R1'")
        end, at = self.run_wait_end()
        self.assertEqual(end, "quiet")
        self.assertGreaterEqual(at, 100)  # 最後の run が 90 秒で終わり、その後 old_quiet_secs（10 秒）

    def test_quiet_since_restarts_when_an_in_flight_cos_chat_run_ends(self):
        # root も状態の変化も無いまま CoS chat run（起動済み・まだ queued の行）だけが 30 秒まで走る。
        self.trial()
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,'s','',NULL,'l',NULL,1)")
        self.write("INSERT INTO chat_runs VALUES ('c2','H1','queued',NULL,NULL,NULL,NULL,NULL,NULL,1)")
        self.at(20, "UPDATE chat_runs SET state='completed', finished_at='f', usage_json='{}' WHERE run_id='c2'")
        self.at(30, "UPDATE chat_runs SET state='completed', finished_at='f', usage_json='{}' WHERE run_id='c1'")
        end, at = self.run_wait_end()
        self.assertEqual(end, "quiet")
        self.assertGreaterEqual(at, 40)
        self.assertEqual([(o["chat_runs"], o["runs"]) for o in self.t.ops if o["step"] == "in_flight"],
                         [(2, 0), (1, 0), (0, 0)])

    def test_quiet_waits_for_an_unfinished_run_while_no_root_is_active(self):
        # root は done のまま、案件の task の run の行（finished_at が無い）が 25 秒まで残る。
        self.trial()
        self.write("INSERT INTO tasks VALUES ('R1', ?, 'done', '{}')", PID)
        self.write("INSERT INTO runs VALUES ('v1','R1','reviewer','s',NULL,NULL)")
        self.at(25, "UPDATE runs SET finished_at='f', usage_json='{}' WHERE run_id='v1'")
        end, at = self.run_wait_end()
        self.assertEqual(end, "quiet")
        self.assertGreaterEqual(at, 35)

    def test_quiet_is_not_held_by_finished_prelaunch_setup_or_other_project_rows(self):
        # 終わった行（usage の無い interrupted も）・起動前に終わった行・setup の task・他の案件の行は quiet を止めない。
        self.trial()
        self.write("INSERT INTO tasks VALUES ('R1', ?, 'done', '{}'), ('SETUP', ?, 'done', '{}'), ('X', 'OTHER', 'running', "
                   "'{}')", PID, PID)
        self.write("INSERT INTO runs VALUES ('w1','R1','worker','s','f','{}'), ('s1','SETUP','worker','s',NULL,NULL), "
                   "('x1','X','worker','s',NULL,NULL)")
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','interrupted','orphan takeover','s','f',NULL,'l',NULL,1), "
                   "('c2','H1','failed',NULL,'s','f',NULL,NULL,'route_unavailable',1), "
                   "('c3','H2','running',NULL,'s',NULL,NULL,'l',NULL,1)")
        end, at = self.run_wait_end()
        self.assertEqual((end, at), ("quiet", 11.0))

    def test_quiet_never_comes_while_a_run_stays_in_flight_and_the_deadline_ends_it(self):
        self.trial(deadline_in=120.0)
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,'s',NULL,NULL,'l',NULL,1)")
        end, _ = self.run_wait_end()
        self.assertEqual(end, "wall_limit")
        self.assertIn(end, driver.END_VALUES)

    def test_quiet_check_does_not_change_the_new_arm(self):
        # new arm は controller の phase だけで終わる（実行中の run があっても blocked・achieved で終える）。
        for phase in ("blocked", "achieved"):
            with self.subTest(phase=phase):
                self.trial(arm="new", phase=phase)
                self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,'s',NULL,NULL,'l',NULL,1)")
                self.write("INSERT INTO runs VALUES ('w1','R1','worker','s',NULL,NULL)")
                end, at = self.run_wait_end()
                self.assertEqual((end, at), (phase, 0.0))
                self.assertEqual([o for o in self.t.ops if o["step"] == "in_flight"], [])


class SetupCosDrain(unittest.TestCase):
    """setup の daemon を止める前の CoS chat run の drain（付記 2026-12-08 trial-cut）。

    守る不変条件: 戦略 v1 の setup の間に起きた案件の CoS chat run が、終わって usage が書かれる前に setup の daemon を止めない。
    期限までに終わらなければ試行を失敗にする（usage の無い interrupted の run を試行の daemon に持ち込まない）。既存の試験で
    検出できない理由: drain は試行の終わりにだけあり、単体試験（test_pilot_drain.py）は drain の関数だけを見ていた。setup の
    直後に daemon を止めると、run は usage の無い interrupted になり、試行の controller の予算の guard が usd_unknown で root を
    起こさずに blocked にした（SIGSTOP の再現は進捗 pilot-loop/trial-cut.md）。"""

    def trial(self, rows):
        tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-setup-drain-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        c = sqlite3.connect(tmp / "celeris.sqlite3")
        c.execute("CREATE TABLE chat_threads (id TEXT, project_id TEXT)")
        c.execute("CREATE TABLE chat_runs (run_id TEXT, thread_id TEXT, state TEXT, reason TEXT, started_at TEXT, "
                  "finished_at TEXT, usage_json TEXT, launched_at TEXT, prelaunch_reason TEXT, launch_tracked INTEGER)")
        c.execute("INSERT INTO chat_threads VALUES ('T1', ?)", (PID,))
        c.executemany("INSERT INTO chat_runs VALUES (?, 'T1', ?, ?, 'x', ?, ?, 'x', NULL, 1)", rows)
        c.commit()
        c.close()
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(drain_settle_secs=0.0)
        t.db, t.pid, t.deadline = tmp / "celeris.sqlite3", PID, time_now()
        return t

    def test_settled_runs_pass_and_return_the_drain_result(self):
        t = self.trial([("r1", "completed", None, "y", '{"input_tokens": 1}')])
        got = t.settle_setup_cos()
        self.assertEqual(got["timed_out"], [])

    def test_an_interrupted_run_without_usage_fails_the_trial(self):
        t = self.trial([("r1", "completed", None, "y", '{"input_tokens": 1}'),
                        ("r2", "interrupted", "orphan takeover; continuing in a new run", "y", None)])
        with mock.patch("sys.stderr"), self.assertRaises(SystemExit):
            t.settle_setup_cos()



# 実 LLM の C11 new の再試行（2026-12-11 05:37Z、試行 eb0e3c7b6e54e246）で end の 15 秒後（864 秒）に起きた worker の run の usage。
# result の行の前に daemon の停止で切られ、cost_usd が無い（記録 pivot-fix4/adr.md の 7）。
CUT_RUN_USAGE = ('{"input_tokens":2,"output_tokens":5,"cache_read_tokens":10179,"cache_creation_tokens":24754,'
                 '"duplicate_reads":0,"session_resumed":false,"context_tokens":34935}')
DONE_USAGE = u(10, 2)


class StrategyRewriteEnd(unittest.TestCase):
    """試行の end の後の run と drain（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-11（pivot-fix4）D5）。

    守る不変条件: (1) driver は end を記録した後、after_end の最初の操作（end の後の wake・mode off・drain より前）で
    案件の pause（`POST /api/v1/projects/{id}/pause`、人の token）を呼び、op pause_after_end（status）を書く。pause の後は
    dispatcher が案件の ready の task に新しい run を起こさない。wake の検査（wake_after_end・set_mode off・wake_after_off・
    after_off）は pause の後もそのまま流す。(2) drain は end の時点で走っている案件の task の run（CoS の chat run だけでなく。
    setup の task と他の案件の run は除く）が終わって usage が書かれるまで待ってから daemon を止める。共有の期限を過ぎて残る run は
    drain の timed_out に書く。(3) collect_usage の数え方は変えない（切られた run の cost_usd の無い usage は usd_missing のまま）。

    既存の試験で検出できない理由: test_pilot_drain.py は drain の関数に chat run の行だけを入れ、SetupCosDrain は setup の chat run
    だけを見る。after_end の手順（wake・mode off・drain・停止の順）を流し、end の後に dispatcher が起こす run と end の時点で走る
    task の run を入れた試験が無かった。実 LLM の再試行では、end（848.7 秒）の後の 864 秒に dispatcher が worker の run を起こし、
    drain（854.8〜881.9 秒）は CoS の chat run だけを待って終わり、daemon の停止で run が切られて usage に cost_usd が無く、
    usd_missing:1 で試行 2 が流れなかった。下の試験はこの順を注入した時計・偽の API・偽の dispatcher・一時の SQLite で再現する。"""

    maxDiff = None
    END = 5000.0  # end を記録する時刻（仮想）。timeline の秒は end からの秒。

    def setUp(self):
        self.now = self.END
        self.timeline = []  # (end からの秒, sql, args)。時計が進むと順に当てる。
        self.ready = {}  # 偽の dispatcher が拾う ready の task: task id → end からの秒
        self.calls = []  # 偽の API の呼び出し: (end からの秒, method, path, token)
        self.mode = "enabled"
        self.paused = False
        self.started_after_end = []
        self.stopped_at = None
        self.cut = None

    def rel(self):
        return round(self.now - self.END, 1)

    def make_db(self):
        tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-end-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        c = sqlite3.connect(tmp / "celeris.sqlite3")
        c.execute("PRAGMA synchronous=OFF")  # 試験の fixture。fsync を待たない（host の負荷で commit が 0.4 秒かかる）
        # runs は本物の列（migrations/0026_execution.sql）から試行が読む列を写す。
        c.executescript(
            "CREATE TABLE tasks (id TEXT PRIMARY KEY, project_id TEXT, status TEXT, json TEXT);"
            "CREATE TABLE runs (run_id TEXT PRIMARY KEY, task_id TEXT NOT NULL, work_unit_id TEXT, role TEXT NOT NULL, "
            "seq INTEGER NOT NULL DEFAULT 1, status TEXT NOT NULL, usage_json TEXT, started_at TEXT NOT NULL, finished_at TEXT);"
            "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
            "CREATE TABLE chat_runs (run_id TEXT, thread_id TEXT, state TEXT, reason TEXT, started_at TEXT, finished_at TEXT, "
            "usage_json TEXT, launched_at TEXT, prelaunch_reason TEXT, launch_tracked INTEGER);"
            # events は本物の列（migrations/0002_events_global_id.sql）。usage_null_runs が worker_finished の outcome を読む。
            "CREATE TABLE events (id INTEGER PRIMARY KEY, task_id TEXT NOT NULL, seq INTEGER NOT NULL, ts TEXT NOT NULL, "
            "json TEXT NOT NULL);"
            f"{DECISIONS_TABLE}"
            f"INSERT INTO chat_threads VALUES ('H1', '{PID}'), ('H2', 'OTHER');"
            f"INSERT INTO tasks VALUES ('ROOT', '{PID}', 'failed', '{{}}'), ('SETUP', '{PID}', 'done', '{{}}'), "
            "('X', 'OTHER', 'running', '{}');")
        # end の前に終わった run（usage あり）。drain を止めない。
        c.execute("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                  "VALUES ('r0', 'ROOT', 'worker', 'done', ?, 's', 'f')", (DONE_USAGE,))
        c.commit()
        c.close()
        return tmp / "celeris.sqlite3"

    def write(self, sql, *args):
        c = sqlite3.connect(self.t.db)
        c.execute("PRAGMA synchronous=OFF")
        c.execute(sql, args)
        c.commit()
        c.close()

    def at(self, secs, sql, *args):
        self.timeline.append((secs, sql, args))
        self.timeline.sort(key=lambda x: x[0])

    def trial(self, deadline_in=600.0):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(arm="new", coalesce_secs=1, drain_settle_secs=2.0, stub_pivot=False,
                                    max_wall_secs=deadline_in, old_quiet_secs=0)
        t.ops, t.t0, t.end, t.end_phase = [], self.END - 848.7, None, None
        t.db, t.pid, t.setup_tasks = self.make_db(), PID, {"SETUP"}
        t.deadline = self.END + deadline_in
        t.human_token, t.operator_token = "human-token", "operator-token"
        t.drain_result = {"waited_secs": 0.0, "timed_out": [], "rounds": 0}
        t.proc = types.SimpleNamespace(poll=lambda: None)
        t.api = self.fake_api
        t.stop = self.fake_stop
        t.stop_broker = lambda: None
        self.t = t
        return t

    def fake_api(self, method, path, body=None, token=None):
        """一時 daemon の API の代わり。案件の pause だけが偽の dispatcher を止める（crates/task-ops/src/lifecycle.rs の pause）。
        pause_refused なら pause を 409 で断る（止めが効かない退行の注入）。"""
        self.calls.append((self.rel(), method, path, token))
        base = f"/api/v1/projects/{PID}"
        if method == "POST" and path == f"{base}/pause":
            if getattr(self, "pause_refused", False):
                raise urllib.error.HTTPError(path, 409, "conflict", {}, io.BytesIO(b'{"code": "project_not_active"}'))
            self.paused = True
            return {"id": PID, "status": "paused"}
        if path.startswith(f"{base}/controller/decisions"):
            return {"items": []}
        if method == "POST" and path == f"{base}/controller/wake":
            return {"added": 1}
        if method == "GET" and path == f"{base}/controller":
            return {"state": {"revision": 7, "mode": self.mode, "phase": "blocked"}, "pending_wakes": []}
        if method == "PUT" and path == f"{base}/controller":
            self.mode = body["mode"]
            return {"revision": 8}
        return {}

    def sleep(self, secs):
        self.now += secs
        rel = self.now - self.END
        while self.timeline and self.timeline[0][0] <= rel:
            _, sql, args = self.timeline.pop(0)
            self.write(sql, *args)
        # 偽の dispatcher: 案件が pause されていなければ ready の task に worker の run を起こす（mode off は止めない）。
        # 起こした run は 40 秒走って usage（cost_usd つき）を書いて終わる。切られれば usage は CUT_RUN_USAGE のまま。
        for task, ready_at in sorted(self.ready.items()):
            if rel >= ready_at and not self.paused:
                run = f"w-{task}"
                self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at) "
                           "VALUES (?, ?, 'worker', 'running', ?, ?)", run, task, CUT_RUN_USAGE, iso(self.now))
                self.write("UPDATE tasks SET status='running' WHERE id=?", task)
                self.started_after_end.append((round(rel, 1), task))
                del self.ready[task]
                self.at(rel + 40, "UPDATE runs SET status='done', finished_at='f', usage_json=? WHERE run_id=?", DONE_USAGE, run)

    def fake_stop(self):
        """daemon の停止。止めた時刻と、その時に終わっていない・usage の無い案件の run（setup を除く）を覚える。"""
        self.stopped_at = self.rel()
        c = sqlite3.connect(self.t.db)
        self.cut = [r[0] for r in c.execute(
            "SELECT r.run_id FROM runs r JOIN tasks t ON t.id = r.task_id WHERE t.project_id = ? AND t.id != 'SETUP' "
            "AND (r.finished_at IS NULL OR r.usage_json IS NULL) ORDER BY r.run_id", (PID,))]
        c.close()

    def run_end(self):
        """wait_end が end を記録した後の driver の手順（finish → after_end）を注入した時計で流す。"""
        clock = types.SimpleNamespace(time=lambda: self.now, sleep=self.sleep)
        real_drain = driver.pilot_drain.drain

        def drain(read_pending, *args, **kw):
            if not args:
                kw.setdefault("now", clock.time)
                kw.setdefault("sleep", clock.sleep)
            return real_drain(read_pending, *args, **kw)

        with mock.patch.object(driver, "time", clock), mock.patch.object(driver.pilot_drain, "drain", drain), \
                mock.patch("builtins.print"):
            self.t.finish("blocked", "blocked")
            self.t.after_end()

    def test_strategy_rewrite_end_pause_comes_first_and_no_run_starts_after_end(self):
        # raw の順: end の時点で CoS の chat run（rejected-5 を閉じた run）が走り、31 秒で終わる。文書 task は ready に戻っていて、
        # pause が無ければ dispatcher が end の 15 秒後に worker の run を起こす。
        self.trial()
        self.write("INSERT INTO tasks VALUES ('DOC', ?, 'ready', '{\"parent_id\": \"ROOT\"}')", PID)
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,'s',NULL,NULL,'l',NULL,1)")
        self.at(31, "UPDATE chat_runs SET state='completed', finished_at='f', usage_json=? WHERE run_id='c1'", DONE_USAGE)
        self.ready["DOC"] = 15
        self.run_end()
        problems = []
        pause_path = f"/api/v1/projects/{PID}/pause"
        pauses = [i for i, c in enumerate(self.calls) if c[1:3] == ("POST", pause_path)]
        if len(pauses) != 1:
            problems.append(f"POST {pause_path} was called {len(pauses)} times (want 1); calls={self.calls}")
        elif self.calls[pauses[0]][3] not in (None, self.t.human_token):
            problems.append(f"the pause did not use the human token: {self.calls[pauses[0]]}")
        else:
            later = [c for c in self.calls[:pauses[0]] if c[1] in ("POST", "PUT") and c[2] != pause_path]
            if later:
                problems.append(f"the pause came after {later} (want before the wake after end and mode off)")
        steps = [o["step"] for o in self.t.ops]
        want = ["end", "pause_after_end", "wake_after_end", "set_mode", "wake_after_off", "after_off", "drain"]
        got = [s for s in steps if s in want]
        if got != want:
            problems.append(f"op order {got} != {want}")
        if not any(o["step"] == "pause_after_end" and "status" in o for o in self.t.ops):
            problems.append("no op pause_after_end with a status")
        if self.started_after_end:
            problems.append(f"runs started after end (end + secs, task): {self.started_after_end}")
        if self.cut:
            problems.append(f"the daemon stopped at end+{self.stopped_at}s with unsettled runs {self.cut}")
        after = [o for o in self.t.ops if o["step"] == "runs_after_end"]
        if len(after) != 1 or after[0]["task_runs"] or after[0]["chat_runs"]:
            problems.append(f"op runs_after_end {after} (want 1 with no task run and no chat run started after end)")
        self.assertEqual(problems, [], "after end the driver must pause the project before wake/mode off/drain and no new "
                                       "run may start (pivot-fix4 D5)")

    def test_strategy_rewrite_end_runs_after_end_lists_a_run_started_after_end(self):
        # stub-e2e の守り: driver は daemon の停止の後に一時 DB を読み、end より後に始まった案件の run を op runs_after_end に
        # 書く（stub の手順 test-strategy-pivot-stub.sh の assert (v) が読む。一時 DB は試行の後に消える）。D5 の後の stub の手順では
        # いつも 0 なので、読み手がいつも空を返す誤りは stub の手順では見えない。pause が断られる退行を注入し、end の 15 秒後に
        # dispatcher が起こした worker の run が op に出ることを見る。end の前に始まった run・setup の task・他の案件の run は出ない。
        self.trial()
        self.pause_refused = True
        self.write("INSERT INTO tasks VALUES ('DOC', ?, 'ready', '{\"parent_id\": \"ROOT\"}')", PID)
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('r1', 'ROOT', 'reviewer', 'done', ?, ?, 'f')", DONE_USAGE, iso(self.END - 0.5))
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('s9', 'SETUP', 'worker', 'done', ?, ?, 'f')", DONE_USAGE, iso(self.END + 3))
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('x9', 'X', 'worker', 'done', ?, ?, 'f')", DONE_USAGE, iso(self.END + 3))
        self.write("INSERT INTO chat_runs VALUES ('c0','H1','completed',NULL,?,'f',?,'l',NULL,1)", iso(self.END - 9), DONE_USAGE)
        self.write("INSERT INTO chat_runs VALUES ('c9','H2','completed',NULL,?,'f',?,'l',NULL,1)", iso(self.END + 4), DONE_USAGE)
        # end の時点で走る CoS の chat run（31 秒で終わる。drain が待つ間に dispatcher が DOC を拾う）と、end の 6 秒後に始まる chat run。
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','running',NULL,?,NULL,NULL,'l',NULL,1)", iso(self.END - 2))
        self.at(31, "UPDATE chat_runs SET state='completed', finished_at='f', usage_json=? WHERE run_id='c1'", DONE_USAGE)
        self.at(6, "INSERT INTO chat_runs VALUES ('c2','H1','completed',NULL,?,'f',?,'l',NULL,1)", iso(self.END + 6), DONE_USAGE)
        self.ready["DOC"] = 15
        self.run_end()
        [op] = [o for o in self.t.ops if o["step"] == "runs_after_end"]
        self.assertEqual([o["step"] for o in self.t.ops][-1], "runs_after_end", "written after the daemon stopped")
        self.assertEqual(op["end_utc"], iso(self.END)[:23] + "+00:00")
        self.assertEqual([(r["run_id"], r["task_id"], r["role"]) for r in op["task_runs"]], [("w-DOC", "DOC", "worker")])
        self.assertEqual([r["run_id"] for r in op["chat_runs"]], ["c2"])
        # r0（make_db の end の前の run）の started_at は fixture の 's' で読めず unparsed に出る。
        self.assertEqual(([r["run_id"] for r in op["unparsed"]], op["task_runs_total"], op["chat_runs_total"]), (["r0"], 3, 3))

    def test_strategy_rewrite_end_runs_after_end_does_not_count_an_unreadable_start_as_before_end(self):
        # started_at が ISO 8601 として読めない行は end の前とも後とも言えないので、0 と数えず unparsed に出す（assert (v) が空を求める）。
        conn = sqlite3.connect(self.make_db())
        conn.row_factory = sqlite3.Row
        conn.execute("INSERT INTO runs (run_id, task_id, role, status, started_at) VALUES ('w2','ROOT','worker','running','?')")
        got = driver.runs_started_after(conn, PID, self.END, {"SETUP"})
        conn.close()
        self.assertEqual((got["task_runs"], got["chat_runs"]), ([], []))
        self.assertEqual(sorted(r["run_id"] for r in got["unparsed"]), ["r0", "w2"])

    def test_strategy_rewrite_end_drain_waits_for_a_worker_run_running_at_end(self):
        # end の時点で案件の task の worker の run が走り、40 秒で終わって 45 秒に usage が書かれる。CoS の chat run は終わっている。
        # setup の task と他の案件の run は終わっていないが、drain は待たない（期限まで待てば timed_out に出る）。
        self.trial()
        self.write("INSERT INTO tasks VALUES ('R1', ?, 'running', '{}')", PID)
        self.write("INSERT INTO runs (run_id, task_id, role, status, started_at) VALUES ('w1','R1','worker','running','s')")
        self.write("INSERT INTO runs (run_id, task_id, role, status, started_at) VALUES ('s1','SETUP','worker','running','s')")
        self.write("INSERT INTO runs (run_id, task_id, role, status, started_at) VALUES ('x1','X','worker','running','s')")
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','completed',NULL,'s','f',?,'l',NULL,1)", DONE_USAGE)
        self.at(40, "UPDATE runs SET status='done', finished_at='f' WHERE run_id='w1'")
        self.at(45, "UPDATE runs SET usage_json=? WHERE run_id='w1'", DONE_USAGE)
        self.run_end()
        problems = []
        if self.cut:
            problems.append(f"the daemon stopped at end+{self.stopped_at}s with unsettled runs {self.cut}")
        if self.stopped_at is None or self.stopped_at < 45:
            problems.append(f"stopped at end+{self.stopped_at}s, before w1's usage was written (end+45s)")
        if self.t.drain_result["timed_out"]:
            problems.append(f"drain timed out on {self.t.drain_result['timed_out']} (setup/other project runs are not waited)")
        self.assertEqual(problems, [], "drain must wait for the project's task runs running at end, not only CoS chat runs "
                                       "(pivot-fix4 D5)")

    def test_strategy_rewrite_end_a_run_left_at_the_deadline_is_listed_as_timed_out(self):
        # 共有の期限（end の 20 秒後）を過ぎても終わらない worker の run は drain の timed_out に出る。期限を超えて待たない。
        self.trial(deadline_in=20.0)
        self.write("INSERT INTO tasks VALUES ('R1', ?, 'running', '{}')", PID)
        self.write("INSERT INTO runs (run_id, task_id, role, status, started_at) VALUES ('w1','R1','worker','running','s')")
        self.run_end()
        drain_op = [o for o in self.t.ops if o["step"] == "drain"]
        timed_out = [d.get("run_id") for d in self.t.drain_result["timed_out"]]
        problems = []
        if "w1" not in timed_out:
            problems.append(f"drain timed_out {timed_out} lacks the unfinished worker run w1")
        if len(drain_op) != 1 or [d.get("run_id") for d in drain_op[0]["timed_out"]] != timed_out:
            problems.append(f"op drain does not carry the timed_out runs: {drain_op}")
        if self.stopped_at is None or self.stopped_at > 20:
            problems.append(f"stopped at end+{self.stopped_at}s, after the shared deadline (end+20s)")
        self.assertEqual(problems, [], "a task run still running at the shared deadline must be listed as timed_out "
                                       "(pivot-fix4 D5)")

    def test_strategy_rewrite_end_a_run_finished_without_usage_before_the_drain_is_not_waited(self):
        # fix-end の守り: daemon は finished_at と usage を同じ更新で書くので、drain の前に usage 無しで終わった run
        # （起動前に終わった run など）に後から usage は来ない。drain はその行で共有の期限まで空回りせず、欠測は collect_usage が
        # 今どおり run_usage_null に数える。上の 3 件は usage のある行か end の後に終わる行しか置かないので、この空回りを検出しない。
        self.trial()
        self.write("INSERT INTO tasks VALUES ('R1', ?, 'failed', '{}')", PID)
        self.write("INSERT INTO runs (run_id, task_id, role, status, started_at, finished_at) "
                   "VALUES ('p1','R1','worker','harness_error','s','f')")
        self.run_end()
        problems = []
        if self.stopped_at is None or self.stopped_at > 20:
            problems.append(f"stopped at end+{self.stopped_at}s (the drain waited on a run finished before it)")
        if self.t.drain_result["timed_out"]:
            problems.append(f"drain timed out on {self.t.drain_result['timed_out']}")
        c = sqlite3.connect(self.t.db)
        c.row_factory = sqlite3.Row
        try:
            missing = driver.collect_usage(c, PID, "config", lambda iso: 0, (), self.t.setup_tasks)[4]
        finally:
            c.close()
        if missing != "run_usage_null:1":
            problems.append(f"collect_usage missing {missing!r} (want run_usage_null:1)")
        self.assertEqual(problems, [], "a run finished without usage before the drain is not waited (pivot-fix4 D5, fix-end)")

    def test_usage_gap_usage_null_runs_copies_the_rows_of_runs_finished_without_usage(self):
        # 付記 2026-12-12（pivot-fix5）D3。守る不変条件: daemon の停止の後の一時 DB の読み取りで、usage の無い終わった案件の run
        # （C11 の再試行の試行 2 の invocations[16] の形: 親の途中評価の reviewer の run が failed・usage null で閉じた行）を
        # op usage_null_runs に kind・run_id・role・status・outcome（worker_finished の event）・started_at・finished_at で写す。
        # 起動前に確かに終わった chat run・setup の task・他の案件・usage のある行・終わっていない行は写さない。
        # 既存の試験で検出できない理由: driver に op が無く、collect_usage は数（run_usage_null）だけを返し、試行の DB は消える。
        self.trial(deadline_in=20.0)
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('rv16', 'ROOT', 'reviewer', 'failed', NULL, ?, ?)", iso(self.END - 245.1), iso(self.END - 243.0))
        for seq, run, outcome in ((1, "rv16", "error(retryable=true): stale"),
                                  (2, "rv16", "error(retryable=true): API Error: 529 overloaded"),
                                  (3, "rv17", "done")):
            self.write("INSERT INTO events (task_id, seq, ts, json) VALUES ('ROOT', ?, 't', ?)", seq,
                       json.dumps({"type": "worker_finished", "run_id": run, "outcome": outcome, "usage": None}))
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('rv17', 'ROOT', 'reviewer', 'done', ?, ?, ?)", DONE_USAGE, iso(self.END - 243.0), iso(self.END - 200))
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('w3', 'ROOT', 'worker', 'harness_error', NULL, ?, ?)", iso(self.END - 100), iso(self.END - 90))
        for run, task in (("s3", "SETUP"), ("x3", "X")):
            self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                       "VALUES (?, ?, 'worker', 'failed', NULL, 's', 'f')", run, task)
        self.write("INSERT INTO chat_runs VALUES ('c5','H1','failed','route unavailable',?,?,NULL,'l',NULL,1)",
                   iso(self.END - 50), iso(self.END - 40))
        self.write("INSERT INTO chat_runs VALUES ('c6','H1','failed','no route',?,?,NULL,NULL,'route_unavailable',1)",
                   iso(self.END - 30), iso(self.END - 29))
        self.write("INSERT INTO chat_runs VALUES ('c7','H2','failed','x','s','f',NULL,'l',NULL,1)")
        self.run_end()
        ops = [o for o in self.t.ops if o["step"] == "usage_null_runs"]
        self.assertEqual(len(ops), 1, f"want one op usage_null_runs: {self.t.ops}")
        self.assertEqual([o["step"] for o in self.t.ops][-2:], ["runs_after_end", "usage_null_runs"],
                         "written with runs_after_end after the daemon stopped")
        self.assertEqual(ops[0]["runs"], [
            {"kind": "task", "run_id": "rv16", "role": "reviewer", "status": "failed",
             "outcome": "error(retryable=true): API Error: 529 overloaded",
             "started_at": iso(self.END - 245.1), "finished_at": iso(self.END - 243.0)},
            {"kind": "task", "run_id": "w3", "role": "worker", "status": "harness_error", "outcome": None,
             "started_at": iso(self.END - 100), "finished_at": iso(self.END - 90)},
            {"kind": "chat", "run_id": "c5", "role": "cos", "status": "failed", "outcome": "route unavailable",
             "started_at": iso(self.END - 50), "finished_at": iso(self.END - 40)}])
        # 数え方は変えない: 同じ DB の collect_usage は今どおり run_usage_null・cos_usage_null に数える。
        c = sqlite3.connect(self.t.db)
        c.row_factory = sqlite3.Row
        try:
            missing = driver.collect_usage(c, PID, "config", lambda iso: 0, (), self.t.setup_tasks)[4]
        finally:
            c.close()
        self.assertEqual(missing, "run_usage_null:2,cos_usage_null:1")

    def test_usage_gap_no_usage_null_runs_op_when_every_finished_run_has_usage(self):
        # 付記 2026-12-12（pivot-fix5）D3: usage の無い終わった run が 0 本なら op usage_null_runs を書かない（stub の手順の assert が
        # 「op が raw に無い」を読む）。setup の task・他の案件の usage の無い run、起動前に終わった chat run、終わっていない run があっても書かない。
        self.trial(deadline_in=20.0)
        self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                   "VALUES ('rv1', 'ROOT', 'reviewer', 'done', ?, 's', 'f')", DONE_USAGE)
        for run, task in (("s3", "SETUP"), ("x3", "X")):
            self.write("INSERT INTO runs (run_id, task_id, role, status, usage_json, started_at, finished_at) "
                       "VALUES (?, ?, 'worker', 'failed', NULL, 's', 'f')", run, task)
        self.write("INSERT INTO chat_runs VALUES ('c1','H1','completed',NULL,'s','f',?,'l',NULL,1)", DONE_USAGE)
        self.write("INSERT INTO chat_runs VALUES ('c6','H1','failed','no route','s','f',NULL,NULL,'route_unavailable',1)")
        self.write("INSERT INTO chat_runs VALUES ('c7','H2','failed','x','s','f',NULL,'l',NULL,1)")
        self.write("INSERT INTO chat_runs (run_id, thread_id, state) VALUES ('q1','H1','queued')")
        self.run_end()
        steps = [o["step"] for o in self.t.ops]
        self.assertIn("runs_after_end", steps)
        self.assertNotIn("usage_null_runs", steps)

    def test_strategy_rewrite_end_collect_usage_still_counts_a_cut_run_as_usd_missing(self):
        # (3) の守り（今の code でも通る）: 直しは数え方を変えない。cost_usd の無い usage は 0 として足さず usd_missing。
        c = db()
        c.execute("INSERT INTO runs VALUES ('T1','worker','2026-01-01T00:00:10Z',?)", (CUT_RUN_USAGE,))
        _, tokens, cache, usd, missing = driver.collect_usage(c, PID, "config", secs)
        self.assertEqual((tokens, cache, usd, missing), (None, None, None, "usd_missing:1"))


def time_now():
    return driver.time.time()


def iso(epoch):
    """daemon の runs・chat_runs の started_at と同じ形（RFC 3339、小数秒 9 桁、末尾 Z）。"""
    return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f") + "000Z"


if __name__ == "__main__":
    unittest.main()
