#!/usr/bin/env python3
"""driver.collect_usage の単体試験（ADR 2026-11-05-phase3-p0f-usage-counting）。一時 SQLite だけを使う。

    python3 -I scripts/dev/long-horizon-pilot/test_driver_usage.py -v

DaemonDelegation: Trial の start・stop・api・deploy_ts は pilot_daemon.py（parent-eval-blind の driver と共有）を呼ぶだけで、
この driver の値（--release pilot・人と operator の token の file・既定の token は人・log の接頭辞 pilot・updated_by
human:pilot・操作の記録 deploy_ts）を渡す。手順そのものは test_pilot_daemon.py が見る。既存の試験は start 等を呼ばないので、
helper に移したときに driver の値が入れ替わっても検出できなかった。
"""
import json
import pathlib
import shutil
import sqlite3
import sys
import tempfile
import types
import unittest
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
        self.assertEqual(t.ops[-1]["secs"], 300)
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


def fake_trial_db(case):
    """wait_end が読む表（tasks・runs・chat_threads・chat_runs）だけの一時 SQLite。path を返す。"""
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-quiet-"))
    case.addCleanup(shutil.rmtree, tmp, True)
    c = sqlite3.connect(tmp / "celeris.sqlite3")
    c.executescript(
        "CREATE TABLE tasks (id TEXT, project_id TEXT, status TEXT, json TEXT);"
        "CREATE TABLE runs (run_id TEXT, task_id TEXT, role TEXT, started_at TEXT, finished_at TEXT, usage_json TEXT);"
        "CREATE TABLE chat_threads (id TEXT, project_id TEXT);"
        "CREATE TABLE chat_runs (run_id TEXT, thread_id TEXT, state TEXT, reason TEXT, started_at TEXT, finished_at TEXT, "
        "usage_json TEXT, launched_at TEXT, prelaunch_reason TEXT, launch_tracked INTEGER);"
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


def time_now():
    return driver.time.time()


if __name__ == "__main__":
    unittest.main()
