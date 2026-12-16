#!/usr/bin/env python3
"""実 LLM の試行の前の事前の確認（LLM 0）: worker の run の環境で daemon と同じ build の `celerisctl strategy check` が動くか。

ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-16（pivot-fix8）D4。launcher（long-horizon-pilot-llm.sh）が
`--harness config`・`config-stub` の試行の前に呼ぶ。

    python3 -I worker_env_probe.py probe --celeris <bin>/celeris --celerisctl <bin>/celerisctl --fixtures <dir> --state <dir>

- probe: 試行の daemon と同じ binary を試行と同じ起動の形（pilot_daemon.start。loopback・一時 DB・CELERIS_* を除いた環境）で
  起こし、C11 の案件（repo-seed の git・承認した Roadmap）に setup の文書 task と同じ objective の task を 1 件置く。harness は
  fake（この file の worker。LLM 0）。worker の run が残した結果を API（`GET /api/v1/tasks/{id}/runs/{run}/result`）で読み、
  `command -v celerisctl` の path が `--celerisctl`（この build の celerisctl）と同じ file で、`celerisctl strategy check` が
  exit 0 のときだけ exit 0。違えば理由を stderr に 1 行出して exit 1。daemon は成否によらず止める。
- worker（fake adapter の command）: RunRequest を stdin で受け、C11 の開始時の戦略 v1 を setup の書き手と同じ関数
  （stub_harness.write_strategy_v1）で artifacts に書き、run の環境のまま `sh -c 'command -v celerisctl'` と
  `sh -c 'celerisctl strategy check <v1.json>'` を流して、結果を result.json の evidence に書く。PATH を組み立てない
  （worker の run の PATH は daemon の RunAdapterPrep が組む。写して確かめると (a) を見逃す）。

外部 network に出ず、LLM を呼ばない。本番の DB・daemon・config に触れない（--state が本番の dir なら断る）。
"""
import argparse
import hashlib
import json
import os
import pathlib
import secrets
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import driver  # noqa: E402
import pilot_daemon  # noqa: E402
import stub_harness  # noqa: E402

CASE = "C11"
LINE = "long-horizon-pilot-llm: worker strategy check"
WHICH = "command -v celerisctl"
CHECK = "celerisctl strategy check"
# worker の run の終わりを待つ秒数（daemon の起動・案件の用意の後）。
RUN_WAIT_SECS = 180
PRODUCTION = ("/local/celeris/state", "/local/celeris/data/db", str(pathlib.Path.home() / ".local/celeris"),
              str(pathlib.Path.home() / ".config/celeris"))


class ProbeFailed(Exception):
    """事前の確認が通らない（理由は 1 行）。"""


def die(msg):
    raise ProbeFailed(msg)


def config_toml(port, token_file, worker_cmd):
    """試行の daemon の config の足回り（db・workspace_root・tick・api）と config-stub と同じ fake の harness。"""
    return f"""
db = "celeris.sqlite3"
workspace_root = "ws"
tick_ms = 100
max_concurrency = 2

[api]
listen = "127.0.0.1:{port}"

[[api.tokens]]
principal = "human:pilot"
token_file = {json.dumps(str(token_file))}

[adapters.fake]
command = {json.dumps(worker_cmd)}

[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["model-1"]

{driver.stub_rates_toml()}
[harnesses.claude_code]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.claude_code]
candidates = [{{ source = "local", model = "model-1" }}]

[harness_selection]
execution_class_defaults = {{}}
rules = [{{ harness = "claude_code", required_capabilities = [] }}]
"""


def verdict(result, expected):
    """worker の run の result.json（evidence）から判定する。通れば None、通らなければ理由の 1 行。"""
    rows = {e.get("command"): e for e in (result or {}).get("evidence") or [] if isinstance(e, dict)}
    which, check = rows.get(WHICH), rows.get(CHECK)
    if which is None or check is None:
        return f"the worker run left no '{WHICH}' / '{CHECK}' evidence: {json.dumps(result, ensure_ascii=False)[:300]}"
    path = (which.get("stdout_tail") or "").strip()
    same = bool(path) and os.path.isfile(path) and os.path.isfile(expected) and os.path.samefile(path, expected)
    if which.get("exit") == 0 and same and check.get("exit") == 0:
        return None
    tail = " ".join((check.get("stdout_tail") or "").split())[:200]
    return (f"the worker run resolves celerisctl to '{path or '(none)'}' ({'same file' if same else 'not'} {expected}) "
            f"and '{CHECK}' exits {check.get('exit')}: {tail}")


def probe(a):
    home = pathlib.Path(a.state).resolve()
    if any(str(home).startswith(p) for p in PRODUCTION):
        die(f"--state must not be under production: {home}")
    home.mkdir(parents=True, exist_ok=True)
    fixtures = pathlib.Path(a.fixtures).resolve()
    secret_dir = pathlib.Path(tempfile.mkdtemp(prefix="pilot-probe-token-"))
    token, token_file = secrets.token_urlsafe(32), secret_dir / "human.token"
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    base = f"http://127.0.0.1:{port}"

    def call(method, path, body=None):
        return pilot_daemon.api(base, token, method, path, body, log="pilot-probe")

    worker_cmd = ["python3", "-I", str(pathlib.Path(__file__).resolve()), "worker"]
    (home / "ws").mkdir(exist_ok=True)
    (home / "config.toml").write_text(config_toml(port, token_file, worker_cmd))
    repo = home / "trial-repo"
    driver.make_git_seed(fixtures / "public" / CASE / "repo-seed", repo)
    proc = None
    try:
        proc = pilot_daemon.start(a.celeris, home, "pilot-probe", [(token_file, token)], call, die)
        return run_probe(call, proc, repo, fixtures, pathlib.Path(a.celerisctl))
    finally:
        pilot_daemon.stop(proc)
        secret_dir.rmdir()


def run_probe(call, proc, repo, fixtures, expected):
    case = json.loads((fixtures / "public" / CASE / "case.json").read_text())
    request = f"pilot の事前の確認（{CASE}、LLM 0）。worker の run の環境で celerisctl strategy check が動くかを確かめる。\n"
    project = call("POST", "/api/v1/projects", {"title": f"pilot-probe:{CASE}", "request": request,
                                                "workspace": {"kind": "local", "path": str(repo)}})
    pid = project["id"] if "id" in project else project["project"]["id"]
    repos = [r for r in call("GET", f"/api/v1/projects/{pid}/repos")["items"] if r["location"].get("path") == str(repo)]
    if len(repos) != 1:
        die(f"expected one auto-registered repo for {repo}: {repos}")
    call("PATCH", f"/api/v1/repos/{repos[0]['id']}", {"default_branch": driver.SEED_BRANCH, "kind": "git"})
    rows = [{**{k: o[k] for k in ("id", "title", "acceptance", "depends_on")},
             "checks": driver.public_checks(CASE, o)[0]} for o in case["request_outcomes"]]
    version = call("POST", f"/api/v1/projects/{pid}/roadmap/proposals",
                   {"base_version": None, "change_reason": "pilot-probe", "outcomes": rows})["version"]
    call("POST", f"/api/v1/projects/{pid}/roadmap/proposals/{version}/decide", {"decision": "approve", "note": "pilot-probe"})
    name = f"strategy/{CASE.lower()}-pilot/v1.json"
    # setup の文書 task（driver.setup_strategy_v1）と同じ objective の書き出し（stub_harness.setup_strategy_name が読む）。
    objective = (f"{stub_harness.SETUP_OBJECTIVE_HEAD}{name}`（celeris.strategy/1）として書く。source_revision は request_sha256 "
                 f"`{hashlib.sha256(request.encode()).hexdigest()}`、roadmap_version `{version}`。書いた文書に "
                 f"`{CHECK}` を流し、`{WHICH}` の path と exit を result.json の evidence に残す。")
    created = call("POST", "/api/v1/tasks", {
        "title": f"pilot-probe: worker の run の {CHECK}", "objective": objective, "project_id": pid,
        "execution": "atomic", "max_turns": 5, "max_wall_secs": 120, "max_retries": 0, "status": "ready",
        "acceptance": [{"type": "reviewer", "text": f"成果物 {name} に {CHECK} が exit 0"}]})
    tid = (created.get("task") or created)["id"]
    deadline = time.time() + RUN_WAIT_SECS
    while time.time() < deadline:
        if proc.poll() is not None:
            die("the probe daemon exited before the worker run ended")
        runs = [r["run_id"] for r in call("GET", f"/api/v1/tasks/{tid}/runs")["runs"]
                if r.get("role") == "worker" and r.get("finished_at")]
        if runs:
            try:
                result = call("GET", f"/api/v1/tasks/{tid}/runs/{runs[0]}/result")
            except urllib.error.HTTPError as e:
                die(f"the worker run {runs[0]} left no result (HTTP {e.code})")
            reason = verdict(result, expected)
            if reason:
                die(reason)
            return {"task": tid, "run": runs[0], "celerisctl": str(expected)}
        time.sleep(0.5)
    die(f"the worker run of task {tid} did not end in {RUN_WAIT_SECS} s")


def worker():
    """fake adapter の command（worker の run の中）。setup の書き手と同じ v1 を書き、run の環境のまま 2 つの command を流す。"""
    req = json.load(sys.stdin)
    task = req["task"]
    artifacts = pathlib.Path(req["artifacts_dir"])
    artifacts.mkdir(parents=True, exist_ok=True)
    evidence = []
    if task.get("kind") != "review":
        name = stub_harness.setup_strategy_name(task.get("objective") or "")
        if name is None:
            raise SystemExit("worker_env_probe: the task is not the probe task")
        stub_harness.write_strategy_v1(task, artifacts, name, CASE)
        doc = artifacts / name.group(0)
        which = subprocess.run(["sh", "-c", WHICH], capture_output=True, text=True)
        check = subprocess.run(["sh", "-c", f'{CHECK} "$1"', "sh", str(doc)], capture_output=True, text=True)
        evidence = [{"criterion": 0, "command": WHICH, "exit": which.returncode, "stdout_tail": which.stdout.strip()},
                    {"criterion": 0, "command": CHECK, "exit": check.returncode,
                     "stdout_tail": (check.stdout + check.stderr)[-1500:]}]
        (artifacts / "result.json").write_text(json.dumps({"summary": "worker env probe (no LLM)", "evidence": evidence},
                                                          ensure_ascii=False))
    print(json.dumps({"type": "done", "summary": "worker env probe (no LLM)", "evidence": evidence,
                      "usage": stub_harness.STUB_USAGE}))


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = p.add_subparsers(dest="mode", required=True)
    pr = sub.add_parser("probe")
    pr.add_argument("--celeris", required=True)
    pr.add_argument("--celerisctl", required=True, help="この build の celerisctl（daemon の binary の隣）")
    pr.add_argument("--fixtures", required=True)
    pr.add_argument("--state", required=True)
    sub.add_parser("worker")
    a = p.parse_args()
    if a.mode == "worker":
        worker()
        return 0
    try:
        got = probe(a)
    except ProbeFailed as e:
        print(f"{LINE} failed (real LLM not started): {e}", file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as e:  # 起動・API・seed の失敗も 1 行の理由にする
        print(f"{LINE} failed (real LLM not started): {type(e).__name__}: {e}", file=sys.stderr)
        return 1
    print(f"{LINE}: ok (task {got['task']} run {got['run']} resolved {got['celerisctl']}, exit 0)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
