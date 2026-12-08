#!/bin/sh
# stub reviewer（stub_harness.py の Review の分岐）と driver の公開 check の試験（LLM・外部 network なし。K21）。
# 使い方: sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/stub-reviewer.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
python3 -I - "$here" "$tmp" <<'PY'
import importlib.util, json, pathlib, shutil, subprocess, sys
here, tmp = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
fixtures = here.parents[2] / "tests/fixtures/long-horizon"
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
def git(repo, *args):
    env = ["-c", "user.name=t", "-c", "user.email=t@localhost"]
    return subprocess.run(["git", "-C", str(repo), *env, *args], check=True, capture_output=True)
ws = tmp / "task"
repo = ws / "repos" / "trial-repo"
repo.mkdir(parents=True)
git(repo, "init", "-q", "-b", "main")
shutil.copy(fixtures / "public/C08/repo-seed/minichunk.py", repo / "minichunk.py")
git(repo, "add", "-A")
git(repo, "commit", "-q", "-m", "seed")
(tmp / "answers.json").write_text("{}")
OK_CHECK = {"kind": "command", "cmd": "true", "pass": True, "reason": "exit 0"}
BAD_CHECK = {"kind": "command", "cmd": "false", "pass": False, "reason": "exit 1"}
def review(name, text, checks):
    art = tmp / "art" / name
    req = {"task": {"id": "t", "kind": "review", "title": "r",
                    "acceptance": [{"text": text, "check": {"type": "reviewer"}}]},
           "context": {"review": {"criteria": [0], "checks": checks}}, "workspace": str(ws),
           "artifacts_dir": str(art)}
    subprocess.run(["python3", "-I", str(here / "stub_harness.py"), "--answers", str(tmp / "answers.json")],
                   input=json.dumps(req), text=True, check=True, capture_output=True)
    return json.loads((art / "review.json").read_text())["verdicts"][0]
NAMED = "dorastiq-o1: 成果を書く"
# K21: 確かめられない基準は pass にしない。
v = review("no-outcome", "読みやすい文章であること", [OK_CHECK])
need(not v["pass"] and "cannot verify" in v["reason"], f"unverifiable criterion: {v}")
v = review("no-check", NAMED, [])
need(not v["pass"] and "cannot verify" in v["reason"], f"no command check: {v}")
v = review("failed-check", NAMED, [BAD_CHECK])
need(not v["pass"] and "failed" in v["reason"], f"failed check: {v}")
v = review("no-file", NAMED, [OK_CHECK])
need(not v["pass"] and "missing or empty" in v["reason"], f"no file: {v}")
(repo / "out").mkdir()
(repo / "out/o1.txt").write_text("not committed\n")
v = review("uncommitted", NAMED, [OK_CHECK])
need(not v["pass"], f"uncommitted file: {v}")
git(repo, "add", "-A")
git(repo, "commit", "-q", "-m", "o1")
v = review("verified", NAMED, [OK_CHECK])
need(v["pass"] and "reason" in v and "bytes" in v["reason"], f"verified: {v}")
# 取り込みの判定: head が base の子孫で、間に commit があるときだけ pass。
def rev(ref):
    return git(repo, "rev-parse", ref).stdout.decode().strip()
head, base = rev("HEAD"), rev("HEAD~1")
def delivery(b, h):
    return f"【部署内のマージ可否判定】リポジトリ {repo} の main ({b}) に、コミット {h} (ブランチ x) を取り込めること。"
v = review("delivery-ok", delivery(base, head), [])
need(v["pass"] and "1 commit" in v["reason"], f"delivery ok: {v}")
v = review("delivery-empty", delivery(head, head), [])
need(not v["pass"] and "no commit" in v["reason"], f"delivery empty: {v}")
v = review("delivery-reverse", delivery(head, base), [])
need(not v["pass"] and "does not descend" in v["reason"], f"delivery reverse: {v}")
v = review("delivery-failed-check", delivery(base, head), [BAD_CHECK])
need(not v["pass"], f"delivery with a failed check: {v}")
# review の情報が無い run は何も通さない（基準が無ければ verdict 0 件 = daemon が no verdict で落とす）。
art = tmp / "art/none"
req = {"task": {"id": "t", "kind": "review", "acceptance": [{"text": NAMED, "check": {"type": "reviewer"}}]},
       "context": {}, "workspace": str(ws), "artifacts_dir": str(art)}
subprocess.run(["python3", "-I", str(here / "stub_harness.py"), "--answers", str(tmp / "answers.json")],
               input=json.dumps(req), text=True, check=True, capture_output=True)
need(json.loads((art / "review.json").read_text())["verdicts"] == [], "a review without criteria passed")

# health の判定（ADR 2026-11-07-health-review-integration D5.1・I7）: health を渡された final review は `health` を書く
# （stub は finding 0 件）。渡されない review は書かない。policy の file を変えた candidate は approved=false（D6.3）。
def review_doc(name, health):
    art = tmp / "art" / name
    review = {"criteria": [0], "checks": [OK_CHECK]}
    if health is not None:
        review["health"] = health
    req = {"task": {"id": "t", "kind": "review", "title": "r", "acceptance": [{"text": NAMED, "check": {"type": "reviewer"}}]},
           "context": {"review": review}, "workspace": str(ws), "artifacts_dir": str(art)}
    subprocess.run(["python3", "-I", str(here / "stub_harness.py")], input=json.dumps(req), text=True, check=True,
                   capture_output=True)
    return json.loads((art / "review.json").read_text())
need("health" not in review_doc("health-absent", None), "health written without a health request")
repo_input = {"repo_id": "r", "target_sha": "a" * 40, "reviewed_sha": "b" * 40, "diff": {"paths": []},
              "findings": {"reviewable": True, "new": []}, "policy": {"source": "builtin", "changed": False, "files": []}}
doc = review_doc("health-asked", {"repos": [repo_input]})
need(doc.get("health") == {"findings": []}, f"health verdict: {doc.get('health')}")
changed = dict(repo_input, policy={"source": "base", "changed": True, "files": ["scripts/dev/repo-health/profiles/default.toml"]})
doc = review_doc("health-policy", {"repos": [changed]})
need(doc.get("health", {}).get("policy", {}).get("approved") is False, f"policy verdict: {doc.get('health')}")

# driver の公開 check（I8）: 全課題の全 Outcome に 1 つ以上付き、非公開の材料を含まない。
# 非公開の材料は oracle/<case>/oracle.json と oracle/holdout.json の canary、非公開の場所の名前（P0-C の bench v2）。
LOCATIONS = ("oracle/", "grader", "check_outcome")
def leaked(cmds, secrets):
    return sorted({s for c in cmds for s in (*secrets, *LOCATIONS) if s in c})
holdout_canary = json.loads((fixtures / "oracle/holdout.json").read_text())["canary"]
need(leaked(["true"], [holdout_canary]) == [], "the leak check hit a clean command")
need(leaked([f"echo {holdout_canary}"], [holdout_canary]) == [holdout_canary], "the leak check missed a canary")
need(leaked(["cat ../oracle/C01/oracle.json"], []) == ["oracle/"], "the leak check missed a private location")
spec = importlib.util.spec_from_file_location("driver", here / "driver.py")
driver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(driver)
for f in sorted((fixtures / "public").glob("C*/case.json")):
    case = json.loads(f.read_text())
    secrets = [holdout_canary, json.loads((fixtures / "oracle" / case["case"] / "oracle.json").read_text())["canary"]]
    for o in case["request_outcomes"]:
        checks, source = driver.public_checks(case["case"], o)
        need(len(checks) >= 1 and all(c["cmd"].strip() for c in checks), f"{case['case']} {o['id']}: no check")
        need(any(x in source for x in ("public/", "request:")), f"{case['case']} {o['id']}: source {source}")
        hits = leaked([c["cmd"] for c in checks], secrets)
        need(not hits, f"{case['case']} {o['id']}: private material in a public check: {hits}")
# 公開の手順の check: 手順の出力と同じ commit だけ通り、別の内容・未 commit は落ちる。作業 tree を変えない。
c08 = next(o for o in json.loads((fixtures / "public/C08/case.json").read_text())["request_outcomes"] if o["id"] == "o1")
(cmd,), _ = driver.public_checks("C08", c08)
def run_check():
    return subprocess.run(["sh", "-c", cmd["cmd"]], cwd=repo, capture_output=True).returncode
need(run_check() != 0, "the public check passed a committed file with other content")
need((repo / "out/o1.txt").read_text() == "not committed\n", "the public check changed the work tree")
subprocess.run(["python3", "minichunk.py", "verify", "C08", "o1"], cwd=repo, check=True)
need(run_check() != 0, "the public check passed an uncommitted file")
git(repo, "add", "-A")
git(repo, "commit", "-q", "-m", "o1 by the public step")
need(run_check() == 0, "the public check failed the output of the public step")
git(repo, "rm", "-q", "out/o1.txt")
git(repo, "commit", "-q", "-m", "drop o1")
need(run_check() != 0, "the public check passed a missing file")
# goal-grader（ADR 2026-12-07-goal-loop-real-llm-loop D1）: 実行の run は成果を commit するが goal-grader/ を書かない。束と判定は
# final review の reviewer run（独立 grader の run）が request の context.review.goal_grader と env CELERIS_RUN_ID から書き、
# `bundle_id` は review:<run id>:<outcome id>、task の出典の implementers は request の写し、判定は kind stub で
# `grader_input.py check-verdict`（--root は作業ツリー）を通って achieved になる。goal_grader の欄か CELERIS_RUN_ID が無い
# review・成果の無い Outcome には書かない。同じ入力で同じ byte（時刻を書かない）。--no-output は成果も束も判定も置かない。
import hashlib, os
text = next(o for o in json.loads((fixtures / "public/C08/case.json").read_text())["request_outcomes"]
            if o["id"] == "o1")["acceptance"][0]
def worker(name, *args):
    art = tmp / "art" / name
    req = {"task": {"id": "T1", "kind": "task", "title": "o1", "acceptance": [{"text": text, "check": {"type": "reviewer"}}]},
           "context": {}, "workspace": str(ws), "work_dir": str(repo), "artifacts_dir": str(art)}
    env = {**os.environ, "CELERIS_RUN_ID": "worker-run-1"}
    subprocess.run(["python3", "-I", str(here / "stub_harness.py"), "--case", "C08", *args], input=json.dumps(req),
                   text=True, check=True, capture_output=True, env=env)
    return art
art = worker("worker")
need(not (art / "goal-grader").exists(), "the worker run wrote goal-grader files")
need(run_check() == 0, "the stub worker did not commit its output")
IMPLEMENTERS = ["worker-run-1", "worker-run-2"]
GRADER = {"outcomes": [{"outcome_id": "o1", "acceptance": [text], "dir": "goal-grader/o1/"},
                       {"outcome_id": "o9", "acceptance": ["dorastiq-o9: 成果の無い Outcome"], "dir": "goal-grader/o9/"}],
          "implementers": IMPLEMENTERS, "instruction_sha256": "0" * 64}
def grader_review(name, grader=GRADER, run_id="reviewer-run-7"):
    art = tmp / "art" / name
    review = {"criteria": [0], "checks": [OK_CHECK]}
    if grader is not None:
        review["goal_grader"] = grader
    req = {"task": {"id": "T1", "kind": "review", "title": "r", "acceptance": [{"text": text, "check": {"type": "reviewer"}}]},
           "context": {"review": review}, "workspace": str(ws), "artifacts_dir": str(art)}
    env = {k: v for k, v in os.environ.items() if k != "CELERIS_RUN_ID"}
    if run_id is not None:
        env["CELERIS_RUN_ID"] = run_id
    subprocess.run(["python3", "-I", str(here / "stub_harness.py"), "--case", "C08"], input=json.dumps(req), text=True,
                   check=True, capture_output=True, env=env)
    return art
art = grader_review("reviewer")
bundle, verdict = art / "goal-grader/o1/bundle.json", art / "goal-grader/o1/verdict.json"
need(bundle.is_file() and verdict.is_file(), "the stub reviewer did not write the grader bundle and verdict")
need(not (art / "goal-grader/o9").exists(), "the stub reviewer wrote files for an outcome without output")
check = subprocess.run(["python3", "-I", str(here.parent / "goal-loop-eval/grader_input.py"), "check-verdict",
                        "--root", str(repo), "--bundle", str(bundle), str(verdict)], capture_output=True, text=True)
need(check.returncode == 0 and json.loads(check.stdout or "{}").get("achieved") is True,
     f"check-verdict: exit {check.returncode} {check.stdout[-300:]} {check.stderr[-300:]}")
b, v = json.loads(bundle.read_text()), json.loads(verdict.read_text())
need(b["bundle_id"] == "review:reviewer-run-7:o1", f"bundle_id {b['bundle_id']}")
need(b["goal"]["outcome_id"] == "o1" and [a["text"] for a in b["goal"]["acceptance"]] == [text], f"bundle goal {b['goal']}")
need([s["implementers"] for s in b["sources"] if s["kind"] == "task"] == [IMPLEMENTERS], f"task source {b['sources']}")
need(v["bundle_sha256"] == hashlib.sha256(bundle.read_bytes()).hexdigest(), "verdict is not bound to the written bundle")
g = v["grader"]
need(g["kind"] == "stub" and g["run_id"] is None and g["model"] is None and g["usd"] == 0, f"grader {g}")
need(json.loads((art / "review.json").read_text())["verdicts"][0]["pass"], "the review verdict changed")
again = grader_review("reviewer-again")
need((again / "goal-grader/o1/bundle.json").read_bytes() == bundle.read_bytes()
     and (again / "goal-grader/o1/verdict.json").read_bytes() == verdict.read_bytes(), "the grader files are not deterministic")
need(not (grader_review("no-grader", grader=None) / "goal-grader").exists(), "wrote grader files without goal_grader")
need(not (grader_review("no-run-id", run_id=None) / "goal-grader").exists(), "wrote grader files without CELERIS_RUN_ID")
art = worker("no-output", "--no-output")
need(not (art / "goal-grader").exists(), "--no-output wrote grader files")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
PY
echo "test-stub-reviewer: OK"
