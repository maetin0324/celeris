#!/usr/bin/env bash
# ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08（unit strategy-root）(3) を LLM 0 で確かめる（WU stub-c11）。
# 使い方: bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <out-dir>
#
# stub の C11 new（`long-horizon-pilot-llm.sh --harness stub --cases C11 --arms new --seeds 1 --out <out-dir>`）を 1 試行流して
# exit 0 を確かめ、その試行で controller が起票した Outcome の root（冪等キー `pc:<project>:outcome:<o>:<n>` の task。setup の
# 戦略 v1 の文書 task ではない）の objective に、承認済みの戦略 v1 の selected の候補の id `raise-write-size`、版の参照
# `artifact:<setup の task>/strategy/<id>/v1.json`、反証の条件（stop_when）が入ることを assert する。root の id・key と objective の
# 戦略の段落を標準出力に出す。試行が end=achieved（controller の phase achieved）で終わり、Outcome o1 に到達した（driver の
# 人の代役が o1 の到達を記録し、goal-grader の o1 の result が reached）ことも assert する（stub_harness.py が戦略の段落を
# 持つ Outcome の root を setup の文書 task と取り違えないことの確認。unit stub-setup）。流す前に、stub_harness.py の setup の
# 判定の文字列 SETUP_OBJECTIVE_HEAD が driver.py の setup_strategy_v1 の objective の書き出しの文と同じであることを確かめる。
#
# 読み口: raw（<out-dir>）は root の objective を持たず、launcher は終わると試行の state を消す。そこでこの script は試行の
# state の置き場（launcher の既存の --state-root）を自分で作り、launcher が走る間、試行の一時 DB を読み取り専用（mode=ro）で
# 1 秒ごとに開いて controller の root の行を写す（DB には書かない）。期待値は raw の ops の op `strategy_v1`（selected・
# 成果物の名・setup の task）と public の strategy-v1.json（stop_when）から読み、写した root の集合が raw の root（reviews）と
# 同じことも確かめる。driver.py・case の fixtures・oracle・check_outcome.py・評価器の prompt は変えない。
# 実 LLM（--harness config）は流さない。
#
# 出力: <out-dir>/strategy-root-stub/roots.json（写した root の行）と launcher.log（launcher の stdout・stderr）。
# exit: 0 = 合格、1 = 失敗（launcher の exit が 0 でない、または assert の失敗）、2 = 使い方の誤り。
set -euo pipefail

[ $# -eq 1 ] || { sed -n '3p' "$0" >&2; exit 2; }
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
mkdir -p "$1"
out="$(cd "$1" && pwd)"
rec="$out/strategy-root-stub"
rm -rf "${rec:?}"
mkdir -p "$rec"
state="$(mktemp -d "${TMPDIR:-/tmp}/strategy-root-stub.XXXXXX")"
watch_pid=""
cleanup() {
    [ -z "$watch_pid" ] || kill "$watch_pid" 2>/dev/null || true
    chmod -R u+w "${state:?}" 2>/dev/null || true
    rm -rf "${state:?}"
}
trap cleanup EXIT

# stub の setup の判定の文字列（stub_harness.SETUP_OBJECTIVE_HEAD）は driver の setup の objective の書き出しと同じでなければ
# ならない（違えば setup の文書 task が版 v1 を書かず、試行は setup で落ちる）。driver.py の文の `{name}` の前までと照らす。
python3 -I - "$here" <<'PY'
import pathlib, sys
here = pathlib.Path(sys.argv[1])
sys.path.insert(0, str(here))
import stub_harness
want = 'objective = (f"' + stub_harness.SETUP_OBJECTIVE_HEAD + '{name}`'
if (here / "driver.py").read_text().count(want) != 1:
    sys.exit(f"test-strategy-root-stub: FAIL: driver.py has no setup objective starting with {want!r}")
print(f"test-strategy-root-stub: setup objective head {stub_harness.SETUP_OBJECTIVE_HEAD!r} matches driver.py")
PY

started=$(date +%s)
bash "$root/scripts/dev/long-horizon-pilot-llm.sh" --harness stub --cases C11 --arms new --seeds 1 --out "$out" \
    --state-root "$state" >"$rec/launcher.log" 2>&1 &
launcher=$!

# 試行の一時 DB を読み取り専用で 1 秒ごとに読み、controller の root（冪等キー pc:…:outcome:…）の行を roots.json に写す。
# 試行の home は launcher の work（<state>/long-horizon-pilot.*）の下の <case>-<arm>-s<seed>/。stop の file が現れたら最後に
# 1 度読んで終える。読めない回（DB がまだ無い・消えた・lock）は飛ばし、前に写した行を残す。
python3 -I - "$state" "$rec/roots.json" "$state/watch.stop" <<'PY' &
import glob, json, os, re, sqlite3, sys, time
state, dest, stop = sys.argv[1], sys.argv[2], sys.argv[3]
KEY = re.compile(r":(outcome:[a-z0-9_-]{1,32}:[1-9][0-9]*)$")
captured = {}
def read(db):
    try:
        conn = sqlite3.connect(f"file:{db}?mode=ro", uri=True, timeout=2)
        try:
            return conn.execute(
                "SELECT k.idempotency_key, k.task_id, k.result_json, k.created_at, t.json FROM task_idempotency_keys k "
                "JOIN tasks t ON t.id = k.task_id WHERE k.idempotency_key LIKE 'pc:%' "
                "ORDER BY k.created_at, k.idempotency_key").fetchall()
        finally:
            conn.close()
    except sqlite3.Error:
        return None
def poll():
    changed = False
    for db in sorted(glob.glob(os.path.join(state, "long-horizon-pilot.*", "*", "celeris.sqlite3"))):
        for key, tid, result_json, created_at, tjson in read(db) or []:
            m = KEY.search(key)
            if m is None:
                continue
            t = json.loads(tjson)
            try:
                meta = json.loads(result_json) if result_json else None
            except ValueError:
                meta = None
            row = {"db": os.path.relpath(db, state), "idempotency_key": key, "root_key": m.group(1), "task_id": tid,
                   "created_at": created_at, "title": t.get("title"), "objective": t.get("objective"),
                   "labels": t.get("labels") or [], "parent_id": t.get("parent_id"),
                   "launch_strategy": meta.get("strategy") if isinstance(meta, dict) else None}
            if captured.get(key) != row:
                captured[key] = row
                changed = True
    if changed:
        tmp = dest + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(sorted(captured.values(), key=lambda r: (r["created_at"], r["idempotency_key"])), f,
                      ensure_ascii=False, indent=1)
        os.replace(tmp, dest)
deadline = time.time() + 3 * 3600
while not os.path.exists(stop) and time.time() < deadline:
    poll()
    time.sleep(1)
poll()
if not os.path.exists(dest):
    with open(dest, "w", encoding="utf-8") as f:
        f.write("[]\n")
PY
watch_pid=$!

set +e
wait "$launcher"
rc=$?
set -e
: >"$state/watch.stop"
wait "$watch_pid" || true
watch_pid=""
wall=$(( $(date +%s) - started ))
echo "test-strategy-root-stub: launcher exit=$rc wall=${wall}s log=$rec/launcher.log"
sed -n 's/^long-horizon-pilot-llm: \(trial .*\)$/test-strategy-root-stub: \1/p' "$rec/launcher.log"
if [ "$rc" -ne 0 ]; then
    tail -40 "$rec/launcher.log" >&2
    echo "test-strategy-root-stub: FAIL: long-horizon-pilot-llm.sh exited $rc" >&2
    exit 1
fi

python3 -I - "$out" "$rec/roots.json" "$root/tests/fixtures/long-horizon/public/C11/strategy-v1.json" <<'PY'
import json, pathlib, re, sys
out, roots_file, public_file = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3])
CANDIDATE = "raise-write-size"
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
recs = [json.loads(p.read_text()) for p in sorted((out / "ops").glob("*.json"))]
recs = [r for r in recs if (r.get("case"), r.get("arm"), r.get("seed")) == ("C11", "new", 1)]
if len(recs) != 1:
    sys.exit(f"test-strategy-root-stub: FAIL: expected 1 raw trial record for C11 new s1 in {out}/ops, got {len(recs)}")
trial = recs[0]
setup = [o for o in trial["ops"] if o.get("step") == "strategy_v1"]
if len(setup) != 1:
    sys.exit(f"test-strategy-root-stub: FAIL: the raw trial record has {len(setup)} strategy_v1 ops (want 1)")
setup = setup[0]
artifact, setup_task = setup["artifact"], setup["task"]
need(setup.get("selected") == [CANDIDATE], f"raw strategy_v1 selected is {setup.get('selected')} (want [{CANDIDATE!r}])")
need(re.fullmatch(r"strategy/[a-z0-9][a-z0-9-]{0,39}/v1\.json", artifact or "") is not None,
     f"raw strategy_v1 artifact {artifact!r} is not strategy/<id>/v1.json")
public = json.loads(public_file.read_text())
stop_when = [c for c in public["candidates"] if c["id"] == CANDIDATE][0]["stop_when"]
strategy_ref = f"artifact:{setup_task}/{artifact}"
rows = json.loads(roots_file.read_text())
need(len(rows) >= 1, "no controller Outcome root was captured from the trial DB")
raw_roots = {rv["root"] for rv in trial.get("reviews", [])}
need({r["task_id"] for r in rows} == raw_roots,
     f"captured roots {sorted(r['task_id'] for r in rows)} != raw roots {sorted(raw_roots)}")
for r in rows:
    tid, obj = r["task_id"], r["objective"] or ""
    lines = obj.split("\n")
    need(tid != setup_task, f"{tid}: the captured root is the setup strategy task")
    need(r["parent_id"] is None, f"{tid}: the Outcome root has a parent {r['parent_id']}")
    need("project-controller" in r["labels"], f"{tid}: labels {r['labels']} lack project-controller")
    need(CANDIDATE in obj, f"{tid}: objective lacks the selected candidate {CANDIDATE}")
    need(artifact in obj, f"{tid}: objective lacks the strategy version ref {artifact}")
    need(strategy_ref in obj, f"{tid}: objective lacks the approved strategy ref {strategy_ref}")
    need("反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。" in obj,
         f"{tid}: objective lacks the stop instruction")
    need("反証の条件（stop_when）:" in lines and all(f"- {x}" in lines for x in stop_when),
         f"{tid}: objective lacks the stop_when lines {stop_when}")
    ls = r.get("launch_strategy") or {}
    need(ls.get("candidate") == CANDIDATE and ls.get("name") == artifact and ls.get("task_id") == setup_task,
         f"{tid}: the launch record's strategy is {ls}")
    start = next((i for i, x in enumerate(lines) if x.startswith("承認済みの戦略 ")), None)
    para = []
    if start is not None:
        for x in lines[start:]:
            if x == "":
                break
            para.append(x)
    print(f"root {tid} key={r['root_key']} created_at={r['created_at']} setup_strategy_task={setup_task}")
    for x in para:
        print(f"  objective: {x}")
    print(f"  launch_strategy: {json.dumps(ls, ensure_ascii=False)}")
print(f"raw: trial={trial['trial']} end={trial['end']} phase={trial['phase']} root_statuses={trial['root_statuses']} "
      f"rules={trial['rules']}")
# 試行の終わり: controller の phase achieved（end=achieved）、人の代役が記録した o1 の到達（reach_record、HTTP 200）、
# goal-grader の o1 の result reached。
need(trial["end"] == "achieved" and trial["phase"] == "achieved",
     f"the trial ended end={trial['end']} phase={trial['phase']} (want achieved)")
reached = [r for r in trial.get("reach_records", []) if r.get("outcome") == "o1" and r.get("recorded")]
need(len(reached) >= 1 and all(r["root"] in raw_roots for r in reached),
     f"o1 was not recorded reached for a captured root: {trial.get('reach_records')}")
need(((trial.get("goal_grader") or {}).get("o1") or {}).get("result") == "reached",
     f"the goal-grader result for o1 is {trial.get('goal_grader')} (want reached)")
print(f"raw: o1 reached by {[r['root'] for r in reached]} goal_grader={json.dumps(trial.get('goal_grader'), ensure_ascii=False)}")
if errors:
    for e in errors:
        print(f"test-strategy-root-stub: FAIL: {e}", file=sys.stderr)
    sys.exit(1)
print(f"test-strategy-root-stub: OK ({len(rows)} Outcome root(s) carry {CANDIDATE} and {strategy_ref}; end=achieved, o1 reached)")
PY
