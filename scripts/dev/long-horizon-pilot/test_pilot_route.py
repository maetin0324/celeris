#!/usr/bin/env python3
"""pilot_route.py（試行の一時 daemon が route を出せなくなったら試行を止める）と driver.py の呼び出しの試験。

実 daemon・cargo・LLM・外部 network を使わない（LLM 0）。試行の DB は crates/task-core/migrations の全 migration を当てた
一時 sqlite で、daemon が書く形の events（worker_progress の `route refused: …; selection: {…}`・quota_estimated・
worker_started）を置く。daemon の API（controller・accounts）は driver の api を差し替える。時計は time.time・time.sleep を
差し替えた偽の時計（sleep は時計を進めるだけ）で、実時間の sleep をしない。

    python3 -I scripts/dev/long-horizon-pilot/test_pilot_route.py -v

守る不変条件（ADR 2026-12-14-pilot-route-refusal-stop）:
- 再現（RouteRefusedTrial）: 承認の account が quota で route の候補から外れ（AccountQuota）、reviewing の root の reviewer の
  run が起きない試行で、driver の wait_end が共有の期限まで待たずに GRACE_SECS 前後で返り、op route_refused（account・
  utilization・resets_at・役割・task）を ops と raw の file に書き、op end の end を route_refused にする（項目 5 の driver の
  finish。END_VALUES に入る）。wall_limit にしない。driver の main は exit 4 で終わる。
  直す前の driver はこの状態で期限まで待ち、op を書かない（2026-12-13 23:12Z の試行 01M9RTVKC5PB の約 28 分の無言の待ち）。
- 走っている run の数（in_flight）は driver の old arm の quiet と同じ関数で、setup の task（exclude_tasks）の終わっていない run は
  止める判定を待たせない。
- D1 の止める条件: 枠の理由がある行は止めない。route が通った（worker_started）行・run を待たなくなった task の行は捨てる。
  走っている run（task の run・終わっていない CoS chat run）がある間は止めず、最後に見た時から GRACE_SECS 数える。
  selection が読めない行は止める側に倒す。account の API が読めなくても止め、理由を accounts_error に書く。
既存の試験で検出できない理由: test_driver_usage.py・test_pilot_drain.py は集計と drain だけを見て、wait_end の待ちの終わり方を
試す試験が無い。実 daemon の経路（test-long-horizon-pilot.sh）は stub の account に枠切れを作らない。
"""
import argparse
import json
import pathlib
import shutil
import sqlite3
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
MIGRATIONS = HERE.parents[2] / "crates/task-core/migrations"
sys.path.insert(0, str(HERE))
import driver  # noqa: E402
import pilot_route  # noqa: E402

PID = "proj-1"
ROOT = "task-root"
SEVEN_DAY_RESET = 1797411600  # 2026-12-16T09:00:00Z（epoch 秒。quota_estimated の resets_at の形）


TEMPLATE = tempfile.TemporaryDirectory()


def setUpModule():
    """全 migration を memory の DB に 1 回だけ当て、file に写して雛形にする（file に直接当てると fsync で 1 回 18 秒かかる）。"""
    mem = sqlite3.connect(":memory:")
    for p in sorted(MIGRATIONS.glob("*.sql")):
        mem.executescript(p.read_text())
    out = sqlite3.connect(pathlib.Path(TEMPLATE.name) / "schema.sqlite3")
    mem.backup(out)
    out.close()
    mem.close()


def tearDownModule():
    TEMPLATE.cleanup()


def make_db(path):
    shutil.copyfile(pathlib.Path(TEMPLATE.name) / "schema.sqlite3", path)
    conn = sqlite3.connect(path)
    conn.execute("PRAGMA synchronous = OFF")
    return conn


def add_task(conn, tid, status, parent=None, title="o1 を作る"):
    conn.execute("INSERT INTO tasks (id, status, kind, priority, created_at, json, project_id) VALUES (?, ?, 'task', 0, "
                 "'2026-12-13T23:00:00Z', ?, ?)",
                 (tid, status, json.dumps({"id": tid, "title": title, "parent_id": parent}), PID))
    conn.commit()


def add_event(conn, tid, ev, ts="2026-12-13T23:12:54Z"):
    seq = conn.execute("SELECT COUNT(*) FROM events WHERE task_id = ?", (tid,)).fetchone()[0] + 1
    conn.execute("INSERT INTO events (task_id, seq, ts, json) VALUES (?, ?, ?, ?)", (tid, seq, ts, json.dumps(ev)))
    conn.commit()


def refusal_msg(rejections, harness="claude_code"):
    """daemon（route_select.rs record_route_selection）が書く msg の形。selection は RouteTrace::metadata の JSON。"""
    reason = f"no declared route candidate for harness {harness} is eligible"
    selection = {"version": 1, "harness": harness, "harness_explicit": False, "cos": False, "model_hint": None,
                 "lane": None, "route_decision": None, "candidates": [{"source": "claude", "model": "opus"}],
                 "rejections": rejections,
                 "harness_rejections": [{"harness": harness, "reason": reason, "rejections": rejections}],
                 "decision": None, "failure": reason}
    return f"route refused: {reason}; selection: {json.dumps(selection, separators=(',', ':'))}"


QUOTA_REJECTION = [{"source": "claude", "model": "opus", "reason": "AccountQuota"}]
SLOT_REJECTION = [{"source": "codex", "model": "gpt", "reason": "NoCompatibleRoute"},
                  {"source": "claude", "model": "opus", "reason": "AccountConcurrency"}]


def route_refused(rejections=QUOTA_REJECTION):
    return {"type": "worker_progress", "run_id": "routing", "msg": refusal_msg(rejections)}


def quota_estimated():
    return {"type": "quota_estimated", "run_id": "run-w1", "source": "claude", "account": "lab", "weighted_tokens": 1.0,
            "method": "estimated", "weights_version": "quota-weights/1",
            "windows": [{"window": "seven_day", "before": 0.84, "after": 0.97, "resets_at": SEVEN_DAY_RESET,
                         "method": "estimated"}]}


ACCOUNTS = {"items": [{"source_id": "claude", "account_id": "lab", "implicit": False, "in_use": 0, "dir": "/x",
                       "excluded_reason": "seven_day_exhausted", "cooldown": None, "score": None,
                       "usage": {"five_hour": {"utilization": 0.31, "resets_at": "2026-12-14T02:00:00Z"},
                                 "seven_day": {"utilization": 0.97, "resets_at": "2026-12-16T09:00:00Z"},
                                 "one_month": None, "status": "allowed", "observed_at": "2026-12-13T23:12:54Z",
                                 "source": "run"}}]}


def incident_db(path):
    """2026-12-13 の形: root の worker の run が終わって reviewing、quota_estimated（seven_day 0.84→0.97）の後に route refused。"""
    conn = make_db(path)
    add_task(conn, ROOT, "reviewing")
    add_event(conn, ROOT, {"type": "worker_started", "run_id": "run-w1", "adapter": "claude", "model": "opus"})
    conn.execute("INSERT INTO runs (run_id, task_id, role, seq, status, started_at, finished_at) VALUES "
                 "('run-w1', ?, 'worker', 1, 'done', '2026-12-13T23:00:01Z', '2026-12-13T23:12:53Z')", (ROOT,))
    conn.commit()
    add_event(conn, ROOT, quota_estimated())
    add_event(conn, ROOT, route_refused())
    return conn


class Clock:
    """time.time と time.sleep の代わり。sleep は時計を進めるだけ。"""

    def __init__(self, now=1_000_000.0):
        self.now = now

    def time(self):
        return self.now

    def sleep(self, secs):
        self.now += secs


class Alive:
    def poll(self):
        return None


class RouteRefusedTrial(unittest.TestCase):
    """再現: driver の wait_end が route を出せない試行を有限の時間で止め、理由を raw に書く。"""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.db = self.dir / "celeris.sqlite3"
        incident_db(self.db).close()
        self.clock = Clock()
        self.calls = []

    def tearDown(self):
        self.tmp.cleanup()

    def fake_api(self, method, path, body=None, token=None):
        self.calls.append((method, path))
        if path == f"/api/v1/projects/{PID}/controller":
            return {"state": {"phase": "running", "revision": 3, "mode": "enabled"}, "pending_wakes": []}
        if path == pilot_route.ACCOUNTS_PATH:
            return ACCOUNTS
        if path.startswith("/api/v1/tasks?"):  # 試行の終わりの op open_waits_at_end（pilot_end.open_waits）
            return {"items": [], "next_cursor": None}
        if path.startswith("/api/v1/inbox/items?"):
            return {"items": []}
        raise AssertionError(f"unexpected API call {method} {path}")

    def trial(self, wall=900):
        t = driver.Trial.__new__(driver.Trial)
        t.a = argparse.Namespace(arm="new", case="C11", seed=1, max_wall_secs=wall, old_quiet_secs=10, coalesce_secs=1)
        t.out = self.dir / "out"
        t.db, t.pid, t.proc, t.effect_kinds, t.setup_tasks = self.db, PID, Alive(), {}, set()
        t.seen_events, t.ops, t.end, t.end_phase, t.last_reach_at = {}, [], None, None, None
        t.t0 = self.clock.now
        t.deadline = self.clock.now + wall
        t.api = self.fake_api
        # 人の代役（承認・到達の記録・v2 の承認）は試験 test_driver_standin.py の範囲。ここでは何もしない。
        t.serve_reach_records = t.serve_strategy_v2 = lambda: 0
        return t

    def test_wait_end_stops_with_reason_in_raw(self):
        t = self.trial()
        start = self.clock.now
        with mock.patch.object(time, "time", self.clock.time), mock.patch.object(time, "sleep", self.clock.sleep):
            t.wait_end()
        steps = [o["step"] for o in t.ops]
        self.assertIn("route_refused", steps, f"the driver waited without a reason: {steps}")
        self.assertEqual(t.end, "route_refused")
        self.assertIn(t.end, driver.END_VALUES)
        self.assertEqual([o["end"] for o in t.ops if o["step"] == "end"], ["route_refused"])
        self.assertLess(steps.index("route_refused"), steps.index("end"))
        self.assertLessEqual(self.clock.now - start, pilot_route.GRACE_SECS + 3)
        op = next(o for o in t.ops if o["step"] == "route_refused")
        self.assertEqual((op["task"], op["root"], op["task_status"], op["role"]), (ROOT, True, "reviewing", "reviewer"))
        self.assertEqual(op["kind"], "quota")
        self.assertEqual(op["exclusions"], QUOTA_REJECTION)
        self.assertEqual(op["reason"], "no declared route candidate for harness claude_code is eligible")
        account = op["accounts"][0]
        self.assertEqual((account["account_id"], account["excluded_reason"]), ("lab", "seven_day_exhausted"))
        self.assertEqual(account["usage"]["seven_day"], {"utilization": 0.97, "resets_at": "2026-12-16T09:00:00Z"})
        self.assertNotIn("dir", account)
        window = op["quota_estimated"][0]["windows"][0]
        self.assertEqual((window["before"], window["after"], window["resets_at_utc"]), (0.84, 0.97, "2026-12-16T09:00:00Z"))
        raw = json.loads((t.out / "ops" / "route-refused-C11-new-s1.json").read_text())
        self.assertEqual(raw["step"], "route_refused")
        self.assertEqual(raw["accounts"], op["accounts"])
        self.assertEqual(t.route_refusal["task"], ROOT)

    def test_main_exits_4_after_a_route_refusal(self):
        out = self.dir

        class FakeTrial:
            refusal = None

            def __init__(self, a):
                self.secret_dir = out / "secrets"

            def run(self):
                self.route_refusal = FakeTrial.refusal

            def stop(self):
                pass

            def stop_broker(self):
                pass

        argv = ["driver.py", "--state", str(out / "s"), "--out", str(out / "o"), "--fixtures", "f", "--bundle", "b",
                "--celeris", "c", "--script-deploy", "d"]
        with mock.patch.object(driver, "Trial", FakeTrial), mock.patch.object(sys, "argv", argv):
            FakeTrial.refusal = {"task": ROOT}
            with self.assertRaises(SystemExit) as cm:
                driver.main()
            self.assertEqual(cm.exception.code, pilot_route.EXIT_ROUTE_REFUSED)
            FakeTrial.refusal = None
            try:
                driver.main()
            except SystemExit as e:
                self.assertIn(e.code, (0, None))


class ParseRefusal(unittest.TestCase):
    def test_quota_refusal_dedupes_trace_rows(self):
        r = pilot_route.parse_refusal(refusal_msg(QUOTA_REJECTION))
        self.assertEqual(r, {"reason": "no declared route candidate for harness claude_code is eligible",
                             "harness": "claude_code", "exclusions": QUOTA_REJECTION, "kind": "quota"})

    def test_any_slot_reason_waits(self):
        self.assertEqual(pilot_route.parse_refusal(refusal_msg(SLOT_REJECTION))["kind"], "slot")

    def test_config_and_unknown(self):
        cfg = [{"source": "codex", "model": "gpt", "reason": "NoCompatibleRoute"}]
        self.assertEqual(pilot_route.parse_refusal(refusal_msg(cfg))["kind"], "config")
        self.assertEqual(pilot_route.parse_refusal(refusal_msg([]))["kind"], "config")
        self.assertEqual(pilot_route.parse_refusal("route refused: launch failed; selection: {not json")["kind"], "unknown")
        self.assertEqual(pilot_route.parse_refusal("route refused: no adapter for harness claude_code")["kind"], "unknown")

    def test_other_progress_is_not_a_refusal(self):
        self.assertIsNone(pilot_route.parse_refusal("routing: picked claude/opus"))
        self.assertIsNone(pilot_route.parse_refusal(None))


class Watch(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.db = self.dir / "celeris.sqlite3"
        self.conn = make_db(self.db)
        self.clock = Clock()
        self.accounts = lambda: ACCOUNTS
        self.raw = self.dir / "out" / "ops" / "route-refused.json"

    def tearDown(self):
        self.conn.close()
        self.tmp.cleanup()

    def watch(self, **kw):
        return pilot_route.RefusalWatch(self.db, PID, self.raw, kw.pop("accounts", self.accounts),
                                        clock=self.clock.time, **kw)

    def test_stops_only_after_the_grace(self):
        add_task(self.conn, ROOT, "reviewing")
        add_event(self.conn, ROOT, route_refused())
        w = self.watch()
        self.assertIsNone(w.poll())
        self.clock.sleep(pilot_route.GRACE_SECS - 1)
        self.assertIsNone(w.poll())
        self.assertFalse(self.raw.exists())
        self.clock.sleep(1)
        rec = w.poll()
        self.assertEqual((rec["task"], rec["role"], rec["waited_secs"]), (ROOT, "reviewer", pilot_route.GRACE_SECS))
        self.assertEqual(json.loads(self.raw.read_text())["task"], ROOT)

    def test_ready_task_is_the_worker_run(self):
        add_task(self.conn, "child", "ready", parent=ROOT)
        add_event(self.conn, "child", route_refused())
        w = self.watch(grace_secs=0)
        rec = w.poll()
        self.assertEqual((rec["task"], rec["root"], rec["role"]), ("child", False, "worker"))

    def test_admitted_route_clears_the_refusal(self):
        add_task(self.conn, ROOT, "reviewing")
        add_event(self.conn, ROOT, route_refused())
        w = self.watch()
        self.assertIsNone(w.poll())
        add_event(self.conn, ROOT, {"type": "worker_started", "run_id": "run-r1", "adapter": "claude", "model": "opus",
                                    "role": "reviewer"})
        self.clock.sleep(pilot_route.GRACE_SECS * 3)
        self.assertIsNone(w.poll())

    def test_slot_refusal_never_stops(self):
        add_task(self.conn, ROOT, "reviewing")
        add_event(self.conn, ROOT, route_refused(SLOT_REJECTION))
        w = self.watch()
        w.poll()
        self.clock.sleep(pilot_route.GRACE_SECS * 10)
        self.assertIsNone(w.poll())

    def test_in_flight_runs_hold_the_stop(self):
        add_task(self.conn, ROOT, "reviewing")
        add_task(self.conn, "other", "running", parent=ROOT)
        self.conn.execute("INSERT INTO runs (run_id, task_id, role, seq, status, started_at) VALUES "
                          "('run-o', 'other', 'worker', 1, 'running', '2026-12-13T23:10:00Z')")
        self.conn.commit()
        add_event(self.conn, ROOT, route_refused())
        w = self.watch()
        w.poll()
        self.clock.sleep(pilot_route.GRACE_SECS * 5)
        self.assertIsNone(w.poll())  # 走っている run が終われば account の枠が空くかもしれない
        self.conn.execute("UPDATE runs SET finished_at = '2026-12-13T23:20:00Z', status = 'done' WHERE run_id = 'run-o'")
        self.conn.commit()
        self.clock.sleep(1)
        self.assertIsNone(w.poll())  # 最後に run を見た時から数える
        self.clock.sleep(pilot_route.GRACE_SECS)
        self.assertEqual(w.poll()["task"], ROOT)

    def test_unfinished_cos_chat_run_holds_the_stop(self):
        add_task(self.conn, ROOT, "reviewing")
        self.conn.execute("INSERT INTO chat_threads (id, kind, title, status, project_id, created_at, updated_at) VALUES "
                          "('th', 'project', 't', 'open', ?, 'x', 'x')", (PID,))
        self.conn.execute("INSERT INTO chat_runs (run_id, thread_id, input_message_id, state, started_at) VALUES "
                          "('c1', 'th', 'm1', 'running', '2026-12-13T23:12:00Z')")
        self.conn.commit()
        add_event(self.conn, ROOT, route_refused())
        w = self.watch(grace_secs=0)
        self.assertIsNone(w.poll())
        self.conn.execute("UPDATE chat_runs SET finished_at = '2026-12-13T23:13:00Z', state = 'completed'")
        self.conn.commit()
        self.assertEqual(w.poll()["task"], ROOT)

    def test_task_that_stopped_waiting_is_dropped(self):
        add_task(self.conn, ROOT, "reviewing")
        add_event(self.conn, ROOT, route_refused())
        w = self.watch()
        w.poll()
        self.conn.execute("UPDATE tasks SET status = 'cancelled' WHERE id = ?", (ROOT,))
        self.conn.commit()
        self.clock.sleep(pilot_route.GRACE_SECS)
        self.assertIsNone(w.poll())
        self.assertEqual(w.pending, {})

    def test_unreadable_accounts_still_stop(self):
        add_task(self.conn, ROOT, "reviewing")
        add_event(self.conn, ROOT, route_refused())

        def broken():
            raise OSError("connection refused")

        rec = self.watch(grace_secs=0, accounts=broken).poll()
        self.assertEqual((rec["accounts"], rec["accounts_error"]), ([], "OSError: connection refused"))

    def test_unfinished_setup_run_does_not_hold_the_stop(self):
        add_task(self.conn, ROOT, "reviewing")
        add_task(self.conn, "SETUP", "done", title="戦略 v1 の文書")
        self.conn.execute("INSERT INTO runs (run_id, task_id, role, seq, status, started_at) VALUES "
                          "('run-s', 'SETUP', 'worker', 1, 'running', '2026-12-13T22:50:00Z')")
        self.conn.commit()
        add_event(self.conn, ROOT, route_refused())
        self.assertIsNone(self.watch(grace_secs=0).poll())  # setup を除かなければ走っている run に数える
        self.assertEqual(self.watch(grace_secs=0, exclude_tasks={"SETUP"}).poll()["task"], ROOT)

    def test_other_projects_are_ignored(self):
        self.conn.execute("INSERT INTO tasks (id, status, kind, priority, created_at, json, project_id) VALUES "
                          "('x', 'reviewing', 'task', 0, 'x', '{}', 'other-project')")
        self.conn.commit()
        add_event(self.conn, "x", route_refused())
        self.assertIsNone(self.watch(grace_secs=0).poll())


if __name__ == "__main__":
    unittest.main()
