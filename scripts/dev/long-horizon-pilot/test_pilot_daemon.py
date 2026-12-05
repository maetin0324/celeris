#!/usr/bin/env python3
"""pilot_daemon.py（2 つの pilot の driver が共有する一時 daemon の手順）の単体試験。

実 daemon・cargo・LLM・外部 network を使わない。daemon と script-deploy は一時 dir の偽の sh、API は loopback の
http.server、DB は crates/task-core/migrations の script 領域の migration を当てた一時 sqlite。

    python3 -I scripts/dev/long-horizon-pilot/test_pilot_daemon.py -v

守る不変条件（driver から移す前の手順と同じ）:
- start: daemon は `<celeris> --config <home>/config.toml --log-format text --release <名>` を cwd=home・stdin なしで起こし、
  環境から CELERIS_*・CLAUDECODE・CLAUDE_CODE_SESSION_ID を除く。token の file は 0600 で起動の間だけ置き、成否によらず消す。
  GET /api/v1/script/domains が答えたら process を返す。daemon が先に終われば die（"the daemon exited"）。起動に失敗したら
  起こした daemon を止めてから失敗を伝える（driver の finally の stop が process を持たなくても daemon が残らない）。
- stop: SIGTERM で止める。None・終了済みの process では何もしない。
- api: Bearer の token と JSON の本文で呼び、JSON を返す（空なら None）。HTTP の誤りは log の接頭辞つきで stderr に出して投げ直す。
- deploy_ts: script-deploy を `--dist <bundle> --state-dir <state>` で呼び、POST /api/v1/script/generations に sha256 を渡し、
  daemon を止めてから一時 DB の project_controller を mode ts・世代・version+1・updated_by に、世代を active にする。
  project_controller の行が無ければ die し、世代を active にしない（commit しない）。
既存の試験で検出できない理由: この手順は 2 つの driver の method の写しで、どちらにも試験が無く（test_driver_usage.py と
parent-eval-blind/test_driver.py は集計・引数・出力だけを見る）、実 daemon の経路（test-long-horizon-pilot.sh）でしか通らなかった。
"""
import contextlib
import http.server
import io
import json
import os
import pathlib
import signal
import sqlite3
import stat
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.error
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
MIGRATIONS = HERE.parents[2] / "crates/task-core/migrations"
# script_generations・script_domain_modes を作り、project_controller の行を置く migration（順に当てる）。
SCRIPT_MIGRATIONS = ("0103_script_domains.sql", "0104_script_cos_digest.sql", "0105_script_generations_s5.sql",
                     "0109_script_execution_gate.sql", "0111_script_project_controller.sql")
sys.path.insert(0, str(HERE))
import pilot_daemon  # noqa: E402


class Died(Exception):
    pass


def die(msg):
    raise Died(msg)


def write_exe(path, body):
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)
    return path


def pid_alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


class Env(unittest.TestCase):
    def test_clean_env_drops_celeris_and_claude_session(self):
        env = {"CELERIS_RUN_ID": "r", "CELERIS_WU_BASE": "b", "CLAUDECODE": "1", "CLAUDE_CODE_SESSION_ID": "s",
               "KEEP": "k", "PATH": os.environ.get("PATH", "")}
        with mock.patch.dict(os.environ, env, clear=True):
            self.assertEqual(pilot_daemon.clean_env(), {"KEEP": "k", "PATH": env["PATH"]})

    def test_put_secret_is_0600_and_replaces(self):
        with tempfile.TemporaryDirectory() as d:
            f = pathlib.Path(d) / "t.token"
            pilot_daemon.put_secret(f, "first-long-token")
            pilot_daemon.put_secret(f, "second")
            self.assertEqual(f.read_text(), "second\n")
            self.assertEqual(stat.S_IMODE(f.stat().st_mode), 0o600)


class Handler(http.server.BaseHTTPRequestHandler):
    seen = []

    def log_message(self, *args):
        pass

    def _serve(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else None
        Handler.seen.append((self.command, self.path, self.headers.get("Authorization"),
                             self.headers.get("Content-Type"), body))
        if self.path == "/missing":
            data, code = b"no such thing", 404
        elif self.path == "/empty":
            data, code = b"", 200
        else:
            data, code = json.dumps({"ok": True, "path": self.path}).encode(), 200
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = _serve


class Api(unittest.TestCase):
    def setUp(self):
        Handler.seen = []
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.base = f"http://127.0.0.1:{self.server.server_address[1]}"

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()

    def test_bearer_token_json_body_and_reply(self):
        got = pilot_daemon.api(self.base, "tok", "POST", "/api/v1/script/generations", {"bundle_sha256": "abc"})
        self.assertEqual(got, {"ok": True, "path": "/api/v1/script/generations"})
        self.assertEqual(Handler.seen, [("POST", "/api/v1/script/generations", "Bearer tok", "application/json",
                                         b'{"bundle_sha256": "abc"}')])

    def test_empty_reply_is_none_and_get_has_no_body(self):
        self.assertIsNone(pilot_daemon.api(self.base, "tok", "GET", "/empty"))
        self.assertEqual(Handler.seen[0][4], None)

    def test_http_error_is_logged_with_prefix_and_raised(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err), self.assertRaises(urllib.error.HTTPError) as cm:
            pilot_daemon.api(self.base, "tok", "GET", "/missing", log="blind")
        self.assertEqual(cm.exception.code, 404)
        self.assertEqual(err.getvalue(), "blind: HTTP 404 GET /missing: no such thing\n")


class StartStop(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = pathlib.Path(self.tmp.name)
        self.home = root / "home"
        self.home.mkdir()
        self.secret = root / "secret"
        self.secret.mkdir()
        self.tokens = [(self.secret / "human.token", "human-tok"), (self.secret / "operator.token", "op-tok")]
        # 偽の daemon: 引数・cwd・環境・pid を home に書いてから眠る（exec なので pid は sleep と同じ）。
        self.daemon = write_exe(root / "celeris", 'printf "%s\\n" "$@" > argv; pwd > cwd; env > env; echo $$ > pid.tmp; '
                                'mv pid.tmp pid; exec sleep 60\n')
        self.procs = []

    def tearDown(self):
        for p in self.procs:
            pilot_daemon.stop(p)
        pid = self.home / "pid"
        if pid.exists() and pid_alive(int(pid.read_text())):
            os.kill(int(pid.read_text()), signal.SIGKILL)
        self.tmp.cleanup()

    def ready_when_recorded(self, seen):
        """偽の daemon が記録を書き終えるまでは接続できない API（URLError）として振る舞う。呼ばれた時の token の file を記録する。"""
        def call(method, path):
            seen.append((method, path, [(f.exists() and stat.S_IMODE(f.stat().st_mode), f.exists() and f.read_text())
                                        for f, _ in self.tokens]))
            if not (self.home / "pid").exists():
                raise urllib.error.URLError("connection refused")
            return {"items": []}
        return call

    def test_start_args_env_tokens_and_ready_probe(self):
        seen = []
        env = {"CELERIS_RUN_ID": "r", "CLAUDECODE": "1", "CLAUDE_CODE_SESSION_ID": "s", "PILOT_DAEMON_TEST": "kept"}
        with mock.patch.dict(os.environ, env):
            proc = pilot_daemon.start(str(self.daemon), self.home, "pilot", self.tokens, self.ready_when_recorded(seen), die)
        self.procs.append(proc)
        self.assertIsNone(proc.poll())
        self.assertEqual((self.home / "argv").read_text().splitlines(),
                         ["--config", str(self.home / "config.toml"), "--log-format", "text", "--release", "pilot"])
        self.assertEqual(pathlib.Path((self.home / "cwd").read_text().strip()).resolve(), self.home.resolve())
        names = {line.split("=", 1)[0] for line in (self.home / "env").read_text().splitlines() if "=" in line}
        self.assertIn("PILOT_DAEMON_TEST", names)
        self.assertFalse({n for n in names if n.startswith("CELERIS_")} | ({"CLAUDECODE", "CLAUDE_CODE_SESSION_ID"} & names))
        # probe は GET /api/v1/script/domains。その間 token の file は 0600 で在り、返った後は無い。
        self.assertTrue(seen)
        self.assertTrue(all(m == "GET" and p == "/api/v1/script/domains" for m, p, _ in seen))
        self.assertTrue(all(files == [(0o600, "human-tok\n"), (0o600, "op-tok\n")] for _, _, files in seen))
        self.assertFalse(any(f.exists() for f, _ in self.tokens))
        pilot_daemon.stop(proc)
        self.assertEqual(proc.returncode, -signal.SIGTERM)

    def test_daemon_that_exits_dies_and_removes_tokens(self):
        exiting = write_exe(pathlib.Path(self.tmp.name) / "exits", "echo boom-from-daemon; exit 3\n")
        err = io.StringIO()
        with contextlib.redirect_stderr(err), self.assertRaises(Died) as cm:
            pilot_daemon.start(str(exiting), self.home, "blind", self.tokens[:1],
                               self.ready_when_recorded([]), die)
        self.assertEqual(str(cm.exception), "the daemon exited")
        self.assertIn("boom-from-daemon", err.getvalue())
        self.assertFalse(self.tokens[0][0].exists())

    def test_failed_start_stops_the_daemon_it_started(self):
        def call(method, path):
            if not (self.home / "pid").exists():
                raise urllib.error.URLError("connection refused")
            raise RuntimeError("probe broke")
        with self.assertRaises(RuntimeError):
            pilot_daemon.start(str(self.daemon), self.home, "pilot", self.tokens, call, die)
        self.assertFalse(pid_alive(int((self.home / "pid").read_text())))
        self.assertFalse(any(f.exists() for f, _ in self.tokens))

    def test_stop_ignores_none_and_finished(self):
        pilot_daemon.stop(None)
        done = subprocess.Popen(["true"])
        done.wait()
        pilot_daemon.stop(done)
        self.assertEqual(done.returncode, 0)


class DeployTs(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = pathlib.Path(self.tmp.name)
        self.db = root / "celeris.sqlite3"
        conn = sqlite3.connect(self.db)
        for name in SCRIPT_MIGRATIONS:
            conn.executescript((MIGRATIONS / name).read_text())
        conn.commit()
        conn.close()
        self.state = root / "state"
        self.sha = "ab" * 32
        self.deploy = write_exe(root / "script-deploy", f'printf "%s\\n" "$@" > "{root}/deploy-argv"; echo {self.sha}\n')
        self.root = root
        self.calls = []

    def tearDown(self):
        self.tmp.cleanup()

    def rows(self):
        conn = sqlite3.connect(self.db)
        modes = {r[0]: r[1:] for r in conn.execute(
            "SELECT domain, mode, generation_id, version, updated_by FROM script_domain_modes")}
        gens = dict(conn.execute("SELECT id, state FROM script_generations"))
        conn.close()
        return modes, gens

    def register(self, method, path, body):
        """daemon の POST /api/v1/script/generations の代わりに、世代の行（loaded）を置く。"""
        self.calls.append((method, path, body))
        conn = sqlite3.connect(self.db)
        conn.execute("INSERT INTO script_generations (id, bundle_sha256, host_api, schema_sha256, manifest_json, state, "
                     "created_at, updated_at) VALUES ('G1', ?, 'h', 's', '{}', 'loaded', 't', 't')", (body["bundle_sha256"],))
        conn.commit()
        conn.close()

    def stop_daemon(self):
        # 止める時点では、まだ DB を書き換えていない（daemon が止まってから UPDATE する）。
        self.calls.append(("stop", self.rows()))

    def test_registers_stops_then_sets_ts_and_activates(self):
        before, _ = self.rows()
        sha = pilot_daemon.deploy_ts(str(self.deploy), "/dist/bundle", self.state, self.db, "human:test",
                                     self.register, self.stop_daemon, die)
        self.assertEqual(sha, self.sha)
        self.assertEqual((self.root / "deploy-argv").read_text().splitlines(),
                         ["--dist", "/dist/bundle", "--state-dir", str(self.state)])
        self.assertEqual(self.calls[0], ("POST", "/api/v1/script/generations", {"bundle_sha256": self.sha}))
        self.assertEqual(self.calls[1], ("stop", (before, {"G1": "loaded"})))
        modes, gens = self.rows()
        self.assertEqual(modes["project_controller"], ("ts", "G1", 1, "human:test"))
        self.assertEqual({k: v for k, v in modes.items() if k != "project_controller"},
                         {k: v for k, v in before.items() if k != "project_controller"})
        self.assertEqual(gens, {"G1": "active"})
        conn = sqlite3.connect(self.db)
        (updated_at,) = conn.execute("SELECT updated_at FROM script_domain_modes WHERE domain='project_controller'").fetchone()
        conn.close()
        self.assertRegex(updated_at, r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")

    def test_missing_project_controller_row_dies_without_activating(self):
        conn = sqlite3.connect(self.db)
        conn.execute("DELETE FROM script_domain_modes WHERE domain='project_controller'")
        conn.commit()
        conn.close()
        with self.assertRaises(Died) as cm:
            pilot_daemon.deploy_ts(str(self.deploy), "/dist/bundle", self.state, self.db, "human:test",
                                   self.register, self.stop_daemon, die)
        self.assertEqual(str(cm.exception), "script_domain_modes has no project_controller row")
        del cm
        self.assertEqual(self.rows()[1], {"G1": "loaded"})


if __name__ == "__main__":
    unittest.main()
