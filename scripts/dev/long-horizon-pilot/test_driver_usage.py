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
import sqlite3
import sys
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


if __name__ == "__main__":
    unittest.main()
