"""pilot の driver が共有する一時 daemon の手順（long-horizon-pilot と parent-eval-blind の driver.py が呼ぶ）。

一時 home（loopback・一時 DB）の daemon の起動・停止・API の呼び出しと、本物の bundle の配備で一時 DB の領域
project_controller を ts にする手順を 1 か所に持つ。driver ごとに違うのは引数（`--release` の名・token の file・
`updated_by`・log の接頭辞・失敗の報告 `die`）だけ。本番の DB・daemon・config には触れない（呼ぶ側が home を検査する）。
"""
import json
import os
import signal
import sqlite3
import subprocess
import sys
import time
import urllib.error
import urllib.request

READY_PATH = "/api/v1/script/domains"
GENERATIONS_PATH = "/api/v1/script/generations"


def clean_env():
    """worker の run の環境（CELERIS_*・Claude Code の session）を除いた環境。一時 daemon と seed の子 process に渡す。"""
    return {k: v for k, v in os.environ.items() if not k.startswith("CELERIS_") and k not in
            ("CLAUDECODE", "CLAUDE_CODE_SESSION_ID")}


def put_secret(path, value):
    """token を 0600 の file に書く（既にあれば中身を置き換える）。"""
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(value + "\n")


def api(base, token, method, path, body=None, log="pilot"):
    """daemon の API を token で呼び、JSON を返す（本文が空なら None）。HTTP の誤りは log の接頭辞つきで stderr に出して投げ直す。"""
    req = urllib.request.Request(base + path, method=method,
                                 data=None if body is None else json.dumps(body).encode(),
                                 headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            data = r.read()
    except urllib.error.HTTPError as e:
        print(f"{log}: HTTP {e.code} {method} {path}: {e.read().decode(errors='replace')[:600]}", file=sys.stderr, flush=True)
        raise
    return json.loads(data) if data else None


def start(celeris, home, release, secrets, call, die):
    """home の config.toml で daemon を起こし、`call("GET", READY_PATH)` が答えるまで待って process を返す。

    secrets は (path, token) の列。token の file は起動の間だけ置き（daemon は起動時に読む。worker の run が始まる前に
    消す）、成否によらず消す。daemon が先に終わったら daemon.log の末尾を出して die、120 秒答えなければ die。
    起動に失敗したら（die を含む）、起こした daemon を stop と同じ手順で止めてから失敗を伝える。"""
    for path, token in secrets:
        put_secret(path, token)
    try:
        log = open(home / "daemon.log", "ab")
        proc = subprocess.Popen(
            [celeris, "--config", str(home / "config.toml"), "--log-format", "text", "--release", release],
            stdout=log, stderr=log, stdin=subprocess.DEVNULL, env=clean_env(), cwd=home)
        try:
            for _ in range(600):
                if proc.poll() is not None:
                    print((home / "daemon.log").read_text()[-3000:], file=sys.stderr)
                    die("the daemon exited")
                try:
                    call("GET", READY_PATH)
                    return proc
                except (urllib.error.URLError, ConnectionError):
                    time.sleep(0.2)
            die("the daemon API did not answer in 120 s")
        except BaseException:
            stop(proc)
            raise
    finally:
        for path, _ in secrets:
            path.unlink(missing_ok=True)


def stop(proc):
    """daemon に SIGTERM を送り、60 秒で終わらなければ kill する（None・終了済みなら何もしない）。"""
    if proc is not None and proc.poll() is None:
        proc.send_signal(signal.SIGTERM)
        try:
            proc.wait(timeout=60)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def deploy_ts(script_deploy, bundle, state_dir, db, updated_by, call, stop_daemon, die):
    """本物の bundle を配備し、一時 DB の領域 project_controller を ts にして bundle の sha256 を返す。

    compare→canary の昇格の計数は本番の compare が持つので、一時 DB では行を直接置く（synthetic）。daemon に世代を
    登録させてから stop_daemon で止め、止まった DB の script_domain_modes と script_generations を UPDATE する。"""
    sha = subprocess.run([script_deploy, "--dist", bundle, "--state-dir", str(state_dir)],
                         check=True, capture_output=True, text=True).stdout.strip()
    call("POST", GENERATIONS_PATH, {"bundle_sha256": sha})
    stop_daemon()
    conn = sqlite3.connect(db)
    gen = conn.execute("SELECT id FROM script_generations WHERE bundle_sha256 = ?", (sha,)).fetchone()[0]
    now = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    conn.execute("UPDATE script_domain_modes SET mode='ts', generation_id=?, version=version+1, updated_at=?, "
                 "updated_by=? WHERE domain='project_controller'", (gen, now, updated_by))
    if conn.total_changes != 1:
        die("script_domain_modes has no project_controller row")
    conn.execute("UPDATE script_generations SET state='active' WHERE id=?", (gen,))
    conn.commit()
    conn.close()
    return sha
