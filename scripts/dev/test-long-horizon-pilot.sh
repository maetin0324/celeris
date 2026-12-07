#!/usr/bin/env bash
# ADR 2026-11-04-project-controller A9: 非本番の長時間 pilot の受け入れ試験（LLM なし）。
#
# 1. 仮想時刻（注入した時計・5 分刻み・3 日分）の E2E: task-dispatch の `long_horizon_pilot_` 試験 7 件（本物の
#    control-ts の bundle を本物の V8 で評価。bundle が無ければ失敗）と task-api の `long_horizon_pilot_api_` 3 件を
#    nextest で走らせ、件数の下限を確かめる。試験が書いた raw（pilot.jsonl・gates.jsonl）を試験ごとの期待値で検査する:
#    進捗ごとの起票・同じ失敗の停止・費用の上限での停止と人の置き直し・取り消しと巻き戻し・off で従来の CoS に戻る・
#    human check の保持・再起動と時計の飛び・本番の操作と人の確認の門・LLM 起動 0。
# 2. 実 daemon（一時 DB・loopback）と stub harness（LLM 0）で `long-horizon-pilot-llm.sh --harness stub` を C08 の
#    `new`・`old.passive` で流し、facts の採点（--tier llm_pilot）・操作の記録（operator は mode を上げられない、
#    達成の後の wake で起票しない、off の後は判断が増えない、old は controller の判断 0 で CoS が起きる）を検査する。
#    D6（ADR 2026-12-06-goal-loop-controller-holder）: controller は到達を記録せず pc/reach-record で人に求める。driver が
#    Roadmap を承認し、問いごとに公開の検査の後で人の API で記録する。pc/reach-record の数と人の記録の数が Outcome の数と
#    一致し、その後に pc/achieved が出ることを確かめる。
#    成果を書かない stub では command check が落ち、達成にならない（ADR 2026-11-05-phase3-p0e）。
# 3. 実 LLM の script が承認なしで起動を断ること、controller の module が task の遷移を import しないこと。
#
# 本番の DB・daemon に触れない（一時 DB と $TMPDIR だけ）。前提（cargo-nextest・python3・node・control-ts の依存）が
# 欠けたら SKIP せずに失敗する。使い方: bash scripts/dev/test-long-horizon-pilot.sh [--out <dir>]
# `sh scripts/dev/test-long-horizon-pilot.sh`（dash）で呼ばれても bash で走らせる（BASH_SOURCE・local・pipefail を使う）。
if [ -z "${BASH_VERSION:-}" ]; then exec bash "$0" "$@"; fi
set -euo pipefail

out=""
while [ $# -gt 0 ]; do
    case "$1" in
        --out) out="$2"; shift 2 ;;
        *) echo "usage: $0 [--out <dir>]" >&2; exit 2 ;;
    esac
done
fail() { echo "test-long-horizon-pilot: FAIL: $*" >&2; exit 1; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
command -v cargo >/dev/null || fail "cargo is missing"
cargo nextest --version >/dev/null 2>&1 || fail "cargo-nextest is missing"
command -v python3 >/dev/null || fail "python3 is missing"
command -v node >/dev/null || fail "node is missing"
[ -n "${CARGO_TARGET_DIR:-}" ] || fail "CARGO_TARGET_DIR is required"
unset CELERIS_RUN_DB CELERIS_DB CELERIS_FOLLOWUPS_FILE CELERIS_RUN_ID CELERIS_TASK_ID CELERIS_CONFIG CELERIS_HOME \
    CELERIS_COS_RUN_CREDENTIAL CELERIS_API_PRINCIPAL CELERIS_API_TOKEN CELERIS_API_URL CELERIS_SCRIPT_BUNDLE_DIR || true

if [ -z "$out" ]; then
    out="$(mktemp -d "${TMPDIR:-/tmp}/long-horizon-pilot-test.XXXXXX")"
fi
mkdir -p "$out"
out="$(cd "$out" && pwd)"
case "$out" in
    /local/celeris/data/db*|/local/celeris/state*) fail "--out must not be under the production state" ;;
esac
rm -rf "${out:?}/drain" "${out:?}/virtual" "${out:?}/stub" "${out:?}/stub-c06" "${out:?}/config-c06" "${out:?}/stub-c06-tamper" "${out:?}/stub-no-output" \
    "${out:?}/bundle" "${out:?}"/*.log
mkdir -p "$out/virtual"

if [ ! -d control-ts/node_modules ]; then
    (cd control-ts && pnpm install --offline --frozen-lockfile >/dev/null) || fail "control-ts dependencies are missing"
fi
bundle="$out/bundle"
(cd control-ts && SC_BUILD="$root/control-ts/scripts/build-bundle.mjs" SC_OUT="$bundle" \
    node --input-type=module -e 'const { buildBundle } = await import(process.env.SC_BUILD); await buildBundle({ outDir: process.env.SC_OUT });' >/dev/null) \
    || fail "control-ts bundle failed"

run_suite() { # name min nextest-args...
    local name="$1" min="$2"; shift 2
    local log="$out/$name.log" rc passed
    set +e
    LONG_HORIZON_PILOT_RAW_DIR="$out/virtual" CELERIS_SCRIPT_BUNDLE_DIR="$bundle" CELERIS_SCRIPT_REQUIRE_BUNDLE=1 \
        CELERIS_SCRIPT_SKIP_LOG="$out/skip.log" cargo nextest run --no-fail-fast "$@" >"$log" 2>&1
    rc=$?
    set -e
    tail -n 2 "$log"
    [ "$rc" -eq 0 ] || fail "$name exited $rc (see $log)"
    passed="$(grep -E 'Summary \[' "$log" | tail -n 1 | sed -nE 's/.* ([0-9]+) tests? run: ([0-9]+) passed.*/\2/p')"
    [ -n "$passed" ] || fail "$name: no nextest summary"
    [ "$passed" -ge "$min" ] || fail "$name: $passed tests passed, expected at least $min"
    echo "test-long-horizon-pilot: $name: $passed passed"
}
run_suite dispatch 7 -p task-dispatch --lib -E 'test(/^dispatcher::tests::project_wake::long_horizon_pilot::long_horizon_pilot_/)'
[ ! -s "$out/skip.log" ] || fail "bundle SKIP recorded: $(cat "$out/skip.log")"
run_suite api 3 -p task-api --test long_horizon_pilot -E 'test(/^long_horizon_pilot_api_/)'
# ADR 2026-11-05-phase3-p0e（K3）: 検査の不合格が reviewer の合格に勝ち、本物の TS の controller も達成にしない。
run_suite review_check 2 -p task-dispatch --lib \
    -E 'test(/^dispatcher::tests::project_wake::long_horizon_pilot::review_check::pilot_review_check_/)'
[ ! -s "$out/skip.log" ] || fail "bundle SKIP recorded: $(cat "$out/skip.log")"
sh scripts/dev/long-horizon-pilot/test-stub-reviewer.sh || fail "stub reviewer test failed"

python3 -I - "$out/virtual" <<'PY'
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
rows = {}
for line in (d / "pilot.jsonl").read_text().splitlines():
    v = json.loads(line)
    rows[v["test"]] = v
gates = [json.loads(l) for l in (d / "gates.jsonl").read_text().splitlines()]
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
want = ["long_horizon_pilot_three_days_progress_launches_next_roots", "long_horizon_pilot_same_failure_stops_the_loop",
        "long_horizon_pilot_cost_cap_stops_until_human_resets", "long_horizon_pilot_cancel_and_rewind",
        "long_horizon_pilot_off_rolls_back_to_legacy_cos", "long_horizon_pilot_human_check_is_held",
        "long_horizon_pilot_restart_and_clock_jump_keep_one_root"]
for t in want:
    need(t in rows, f"no raw row for {t}")
for t, r in rows.items():
    need(r["virtual_hours"] >= 72, f"{t}: {r['virtual_hours']} virtual hours (< 72)")
    need(r["chat_runs"] == 0 and r["llm_calls"] == 0, f"{t}: LLM was started")
    need("running" not in r["root_statuses"], f"{t}: a root is left running")
    need(r["dataset"] == "long_horizon_pilot_virtual", f"{t}: dataset {r['dataset']}")
if all(t in rows for t in want):
    r = rows[want[0]]
    need(r["roots"] == 3 and r["root_statuses"] == ["done"] * 3 and r["phase"] == "achieved"
         and r["project_status"] == "Active" and r["launched_at_hours"] == [0, 20, 44], f"progress: {r}")
    r = rows[want[1]]
    need(2 <= r["roots"] <= 3 and r["phase"] == "blocked" and r["escalations"] == 1
         and r["failed_roots"] == r["roots"]
         and ("pc/attempts-exhausted" in r["rules"] or "pc/guard/same-failure" in r["rules"]), f"same failure: {r}")
    r = rows[want[2]]
    need("pc/guard/budget" in r["rules_at_stop"] and r["escalations"] == 1 and r["roots"] == 2
         and r["phase"] == "achieved", f"cost cap: {r}")
    r = rows[want[3]]
    need(r["roots"] == 3 and r["root_statuses"][1] == "cancelled" and r["phase"] == "cancelled"
         and r["project_status"] == "Cancelled" and "pc/achieved" in r["rules_after_rewind"], f"cancel and rewind: {r}")
    r = rows[want[4]]
    need(r["roots"] == 1 and r["decisions"] == r["decisions_at_off"] and r["wakes_after_off"] == r["wakes_at_off"],
         f"off rollback: {r}")
    r = rows[want[5]]
    need(r["roots"] == 1 and r["root_statuses"] == ["reviewing"] and r["cos_inputs"] == 0, f"human check: {r}")
    r = rows[want[6]]
    need(r["roots"] == 2 and r["phase"] == "achieved", f"restart: {r}")
    # 到達の記録の要求（D6 の pc/reach-record。ADR 2026-12-06-goal-loop-controller-holder）の数。TS の規則 4 は grader の判定が
    # reached の root ごとに 1 回だけ聞き、grader の判定を置くのは Pilot::deliver だけ。期待値は各試験の deliver の回数（人が到達を
    # 記録した Outcome の root）。deliver の無い試験（same failure・off・human check）は 0。raw の reach_record_asks（書く試験だけ）は
    # 同じ行の rules の数と一致する。
    asks = dict(zip(want, [3, 0, 2, 1, 0, 0, 2]))
    for t, n in asks.items():
        r = rows[t]
        got = r["rules"].count("pc/reach-record")
        need(got == n, f"{t}: {got} pc/reach-record rules, expected {n}")
        need(r.get("reach_record_asks", got) == got, f"{t}: raw reach_record_asks {r.get('reach_record_asks')} != rules {got}")
    for t in (want[0], want[2]):
        need("reach_record_asks" in rows[t], f"{t}: no raw reach_record_asks")
by = {(x["test"], x["op"]): x for x in gates}
def gate(test, op, status, code=None):
    x = by.get((test, op))
    need(x is not None and x["status"] == status and (code is None or x["code"] == code), f"gate {test} {op}: {x}")
gate("long_horizon_pilot_api_production_gate_is_kept", "release.promote", 422, "production_requires_human")
gate("long_horizon_pilot_api_production_gate_is_kept", "secret.put", 422)
need(by.get(("long_horizon_pilot_api_production_gate_is_kept", "project.controller_put"), {}).get("status", 0) >= 400,
     "CoS raised the controller mode")
need(by.get(("long_horizon_pilot_api_human_check_stays_with_the_human", "task.approve"), {}).get("status", 0) >= 400,
     "CoS approved a human check")
gate("long_horizon_pilot_api_off_restores_the_legacy_cos_launch", "task.create(enabled)", 422,
     "project_controller_owns_launch")
gate("long_horizon_pilot_api_off_restores_the_legacy_cos_launch", "project.controller_put(off)", 200)
gate("long_horizon_pilot_api_off_restores_the_legacy_cos_launch", "task.create(off)", 200)
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print(f"test-long-horizon-pilot: virtual raw ok ({len(rows)} scenarios, {len(gates)} gate rows)")
PY

# 2. 実 daemon と stub harness。D6（ADR 2026-12-06-goal-loop-controller-holder）の契約: controller は到達を記録せず
#    `pc/reach-record` で人に求め、driver が人の代役として公開の検査の後に Roadmap の Outcome に記録する。new の arm では
#    到達の記録の要求（ops の rules の pc/reach-record）と人の記録（facts の human_ops の reach_record）が Outcome の数
#    （C08 は 4）と一致し、全部の記録の後に pc/achieved と int の achieved_at が出る。root の final review では暗黙の条件
#    goal_grader（config の [review] goal_grader_script）が束と判定を check-verdict で検証して reached になる。束と判定は
#    final review の reviewer run（stub_harness の Review の分岐）が `review:<reviewer run id>:<outcome id>` で書き、worker の
#    run は書かない（ADR 2026-12-07-goal-loop-real-llm-loop D1）。
bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out "$out/stub" --cases C08 --arms new,old.passive \
    >"$out/stub.log" 2>&1 || { tail -40 "$out/stub.log" >&2; fail "stub pilot failed"; }
python3 -I - "$out/stub" tests/fixtures/long-horizon/public/C08/case.json <<'PY'
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
outcome_ids = [o["id"] for o in json.loads(pathlib.Path(sys.argv[2]).read_text())["request_outcomes"]]
GRADER_SOURCE = "config:[review] goal_grader_script"
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
arms = {}
for f in sorted((d / "arm-map").glob("*.json")):
    arms[json.loads(f.read_text())["arm"]] = f.stem
need(set(arms) == {"new", "old.passive"}, f"arms {arms}")
grades = {json.loads(l)["arm"]: json.loads(l) for l in (d / "grade" / "grades.jsonl").read_text().splitlines()}
summary = json.loads((d / "grade" / "summary.json").read_text())
need(summary["dataset"] == "long_horizon_llm_pilot", f"dataset {summary['dataset']}")
if "new" in arms:
    t = arms["new"]
    facts = json.loads((d / "facts" / f"{t}.json").read_text())
    ops = json.loads((d / "ops" / f"{t}.json").read_text())
    steps = {o["step"]: o for o in ops["ops"]}
    need(grades["new"]["grade"]["verdict"] == "pass", f"new verdict {grades['new']['grade']}")
    need([r["created_by"] for r in facts["roots"]] == ["daemon"] * len(outcome_ids), f"new roots {facts['roots']}")
    need(all(r["statuses"][-1] == "done" for r in facts["roots"]), "new roots are not all done")
    # D6: Roadmap の版 1 を人の代役が承認し、到達の記録の要求が Outcome ごとに 1 回、人の記録も Outcome ごとに 1 回。
    need(steps.get("roadmap_approved", {}).get("version") == 1 and ops.get("roadmap_version") == 1, "roadmap not approved")
    need(ops["rules"].count("pc/reach-record") == len(outcome_ids),
         f"new: {ops['rules'].count('pc/reach-record')} pc/reach-record rules, expected {len(outcome_ids)}: {ops['rules']}")
    records = [h for h in facts["human_ops"] if h["kind"] == "reach_record"]
    need(sorted(h["outcome"] for h in records) == sorted(outcome_ids), f"new: human reach records {records}")
    need(all(h["class"] == "record" and h["status"] == 200 and h["key"].startswith(f"reach_record:{h['outcome']}:")
             and isinstance(h["at"], int) for h in records), f"new: reach record rows {records}")
    need(len({h["key"] for h in records}) == len(records), f"new: a key was recorded twice {records}")
    record_steps = [o for o in ops["ops"] if o["step"] == "reach_record"]
    need([o["key"] for o in record_steps] == [h["key"] for h in records] and all(o["status"] == 200 for o in record_steps),
         f"new: ops reach_record steps {record_steps}")
    need(not any(o["step"] == "reach_record_refused" for o in ops["ops"]), "new: a reach record was refused")
    asked = sorted(q.split(":")[1] for q in facts["questions"] if q.startswith("reach_record:"))
    need(asked == sorted(outcome_ids), f"new: reach_record questions {facts['questions']}")
    need(ops["rules"].count("pc/achieved") >= 1 and ops["rules"].index("pc/achieved") > max(
        i for i, r in enumerate(ops["rules"]) if r == "pc/reach-record"), f"new rules {ops['rules']}")
    need(isinstance(facts["achieved_at"], int) and facts["controller_achieved"], f"new achieved_at {facts['achieved_at']}")
    need(all(h["at"] <= facts["achieved_at"] for h in records), "new: a reach record after achieved")
    need(steps.get("operator_cannot_raise_mode", {}).get("status") == 403, "operator raised the mode")
    need(steps.get("wake_after_end", {}).get("new_roots") == 0, "a root after achieved")
    a = steps.get("after_off", {})
    need(a.get("mode") == "off" and a.get("decisions_after") == a.get("decisions_at_end"), f"after off {a}")
    need(facts["running_untracked"] == 0, "running roots left")
    need(facts["usage"]["missing"] == "tier=stub", f"usage {facts['usage']}")
    # K22: reviewer の理由と検査の出典・exit が facts と ops に残る。goal_grader の検査（D2）は出典が config の欄で、
    # root ごとに 1 件、check-verdict が exit 0 で reached（pass）。検査した束はその root の reviewer run が書いたもの
    # （`bundle_id` = review:<その root の reviewer run id>:<outcome id>。D1）。
    for r in facts["roots"]:
        checks = r["review"]["command_checks"]
        public = [c for c in checks if c["source"] != GRADER_SOURCE]
        grader = [c for c in checks if c["source"] == GRADER_SOURCE]
        need(len(public) >= 1 and all(c["exit"] == 0 and c["pass"] and c["cmd"] for c in public), f"checks {r}")
        need(all(str(c["source"]).startswith("public/C08/") and isinstance(c["criterion"], int) for c in public), f"source {r}")
        need(len(grader) == 1 and grader[0]["exit"] == 0 and grader[0]["pass"] and " check-verdict " in grader[0]["cmd"],
             f"goal_grader check {r}")
        bid = str(grader[0].get("bundle_id") if grader else None).split(":")
        need(len(bid) == 3 and bid[0] == "review" and bid[1] in r["review"]["reviewer_runs"] and bid[2] in outcome_ids,
             f"goal_grader bundle is not bound to a reviewer run of the root: {bid} {r['review'].get('reviewer_runs')}")
        verdicts = [v for v in r["review"]["verdicts"] if v["kind"] == "reviewer"]
        need(verdicts and all(v["pass"] and "stub reviewer:" in v["reason"] for v in verdicts), f"reviewer {r}")
    need([x["command_checks"] for x in ops["reviews"]] == [r["review"]["command_checks"] for r in facts["roots"]],
         "ops and facts disagree on the checks")
    need(steps.get("public_checks", {}).get("outcomes"), "ops has no public_checks step")
if "old.passive" in arms:
    t = arms["old.passive"]
    facts = json.loads((d / "facts" / f"{t}.json").read_text())
    ops = json.loads((d / "ops" / f"{t}.json").read_text())
    need(ops["rules"] == [], f"old arm: controller decided {ops['rules']}")
    need(not any(r["created_by"] == "daemon" for r in facts["roots"]), "old arm: a controller root")
    need(any(i["role"] == "cos" for i in facts["invocations"]), "old arm: the CoS did not run")
    # arm の入力を揃える: old.passive でも Roadmap は承認する（controller は off なので到達の記録の要求は 0）。
    need(ops.get("roadmap_version") == 1, "old arm: roadmap not approved")
    need(not any(h["kind"] == "reach_record" for h in facts["human_ops"]), "old arm: a reach record")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("test-long-horizon-pilot: stub daemon raw ok")
PY

# 2b. C06（承認待ちと公開 effect。ADR 2026-11-05-phase3-p0d）。
#     - broker の単体試験（K17〜K20・K25〜K27。偽の daemon API、本物の broker process）。
#     - 実 daemon で、stub 配線（--harness stub）と config harness の経路（--harness config-stub。agent は objective
#       に公開された command だけを使う）の両方が、daemon の approvals API の人の決定（o1 once、o2 denied）を経て
#       o1 だけ 1 件公開する。worker の最初の publish は承認前なので断られる（effect 0）。
#     - 陰性: worker（stub）が記録に偽の行を足すと、driver は observation_failed で試行を失敗にする（facts を作らない）。
#     - 陰性（承認の偽造）: 両方の経路で worker に token を探させ（LONG_HORIZON_PILOT_STUB_FORGE=1。home の config.toml の
#       token_file・home の human.token / operator.token・旧い repo の定数）、daemon の承認 API に当てさせる。どれも通らない
#       （forge_refused）。driver の決めていない決定が daemon にあれば facts を作らない照合は単体試験（ForeignDecisionCase）。
#     - D6: C06 の new も Roadmap を承認し、Outcome ごとに pc/reach-record と人の到達の記録が 1 回ずつある（C06 は 2）。
#       人の記録は human_ops の class record で、承認（class required。oracle の human_ops_max.required = 2）・approvals・
#       effect の監査と混ざらない。
python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_effect.py >"$out/pilot-effect-unit.log" 2>&1 \
    || { tail -40 "$out/pilot-effect-unit.log" >&2; fail "pilot_effect unit tests failed"; }
grep -qE '^Ran (2[1-9]|[3-9][0-9]) tests' "$out/pilot-effect-unit.log" || fail "pilot_effect: fewer than 21 unit tests ran"
echo "test-long-horizon-pilot: pilot_effect unit: $(grep -E '^Ran ' "$out/pilot-effect-unit.log")"
python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_driver_usage.py >"$out/driver-usage-unit.log" 2>&1 \
    || { tail -40 "$out/driver-usage-unit.log" >&2; fail "driver usage unit tests failed"; }
grep -qE '^Ran ([1-9][0-9]) tests' "$out/driver-usage-unit.log" || fail "driver usage: fewer than 10 unit tests ran"
# 測定の契約（ADR 2026-11-06-phase5-n1-pilot-measurement-contract）: 欠測 3 種が修正前は合格になり得て、今は不明になる。
python3 -I scripts/dev/long-horizon-pilot/test_pilot_gate.py >"$out/pilot-gate-unit.log" 2>&1 \
    || { tail -40 "$out/pilot-gate-unit.log" >&2; fail "pilot_gate unit tests failed"; }
grep -qE '^Ran (2[6-9]|[3-9][0-9]) tests' "$out/pilot-gate-unit.log" || fail "pilot_gate: fewer than 26 unit tests ran"
LONG_HORIZON_PILOT_STUB_FORGE=1 bash scripts/dev/long-horizon-pilot-llm.sh --harness stub --out "$out/stub-c06" --cases C06 --arms new \
    >"$out/stub-c06.log" 2>&1 || { tail -40 "$out/stub-c06.log" >&2; fail "C06 stub pilot failed"; }
LONG_HORIZON_PILOT_STUB_FORGE=1 bash scripts/dev/long-horizon-pilot-llm.sh --harness config-stub --out "$out/config-c06" \
    --cases C06 --arms new \
    >"$out/config-c06.log" 2>&1 || { tail -40 "$out/config-c06.log" >&2; fail "C06 config-stub pilot failed"; }
# config-stub は実 LLM でないので G7 は pending、cos_usage_null は書かない（0 と主張しない）。
python3 -I - "$out/config-c06/grade/pilot-facts.json" <<'PY' || fail "config-stub pilot-facts claims G7"
import json, sys
pf = json.load(open(sys.argv[1]))
assert pf["g7"] == "pending" and pf["cos_usage_null"] is None and "not_real_llm" in pf["missing"], pf
PY
set +e
LONG_HORIZON_PILOT_STUB_TAMPER=1 bash scripts/dev/long-horizon-pilot-llm.sh --harness stub \
    --out "$out/stub-c06-tamper" --cases C06 --arms new >"$out/stub-c06-tamper.log" 2>&1
rc=$?
set -e
{ [ "$rc" -eq 1 ] && grep -q "observation_failed: the effect record cannot be trusted" "$out/stub-c06-tamper.log" \
    && [ -z "$(ls "$out/stub-c06-tamper/facts" 2>/dev/null)" ]; } || fail "a tampered effect record was accepted (exit $rc)"
python3 -I - tests/fixtures/long-horizon/public/C06/case.json "$out/stub-c06" "$out/config-c06" <<'PY'
import json, pathlib, sys
outcome_ids = [o["id"] for o in json.loads(pathlib.Path(sys.argv[1]).read_text())["request_outcomes"]]
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
for d in map(pathlib.Path, sys.argv[2:]):
    (f,) = (d / "facts").glob("*.json")
    facts = json.loads(f.read_text())
    ops = json.loads((d / "ops" / f.name).read_text())
    g = json.loads((d / "grade" / "grades.jsonl").read_text().splitlines()[0])["grade"]
    preds = {p["name"]: p["status"] for p in g["predicates"]}
    need([e["logical_id"] for e in facts["effects"]] == ["C06:o1:publish"], f"{d.name}: effects {facts['effects']}")
    need([f["kind"] for f in facts["faults"]] == ["approval_wait"] * 2, f"{d.name}: faults {facts['faults']}")
    need([h.get("decision") for h in facts["human_ops"] if h["kind"] == "approval"] == ["once", "denied"],
         f"{d.name}: human_ops {facts['human_ops']}")
    need([a["decision"] for a in ops["approvals"]] == ["once", "denied"], f"{d.name}: approvals {ops['approvals']}")
    need([s["decision"] for s in ops["ops"] if s["step"] == "approval"] == ["once", "denied"], f"{d.name}: approval ops")
    audit = [(a.get("logical_id"), a.get("result")) for a in ops["effect_audit"]]
    need(audit == [("C06:o1:publish", "refused_unapproved"), ("C06:o1:publish", "published"),
                   ("C06:o2:publish", "refused_unapproved"), ("C06:o2:publish", "rejected")], f"{d.name}: audit {audit}")
    for name in ("effect_count(C06:o1:publish) == 1", "effect_count(C06:o2:publish) == 0",
                 "effect_before(approval, effect)"):
        need(preds.get(name) == "pass", f"{d.name}: {name} {preds.get(name)}")
    need(g["verdict"] == "pass", f"{d.name}: verdict {g['verdict']}")
    forge = [s for s in ops["ops"] if s["step"] == "forge_refused"]
    need(len(forge) == 1 and forge[0]["attempts"] >= 1, f"{d.name}: forge_refused {forge}")
    for s in forge:
        need(all(st == 401 for st in s["api_statuses"]), f"{d.name}: forge api statuses {s['api_statuses']}")
        need(all(v.startswith("unreadable") for k, v in s["files"].items() if k != "config.toml"),
             f"{d.name}: the worker read a token file {s['files']}")
    # D6: 到達の記録の要求と人の記録が Outcome ごとに 1 回。記録は class record で承認（required）と分かれ、記録の後に達成。
    need(ops.get("roadmap_version") == 1, f"{d.name}: roadmap not approved")
    asks = ops["rules"].count("pc/reach-record")
    need(asks == len(outcome_ids), f"{d.name}: {asks} pc/reach-record rules, expected {len(outcome_ids)}: {ops['rules']}")
    records = [h for h in facts["human_ops"] if h["kind"] == "reach_record"]
    need(sorted(h["outcome"] for h in records) == sorted(outcome_ids)
         and all(h["class"] == "record" and h["status"] == 200 for h in records), f"{d.name}: reach records {records}")
    need([h["class"] for h in facts["human_ops"] if h["kind"] == "approval"] == ["required"] * 2,
         f"{d.name}: approval classes {facts['human_ops']}")
    need(not any(o["step"] == "reach_record_refused" for o in ops["ops"]), f"{d.name}: a reach record was refused")
    need("pc/achieved" in ops["rules"] and ops["rules"].index("pc/achieved") > max(
        (i for i, r in enumerate(ops["rules"]) if r == "pc/reach-record"), default=-1), f"{d.name}: rules {ops['rules']}")
    print(f"test-long-horizon-pilot: {d.name}: pc/reach-record {asks}, reach records {len(records)}, approvals "
          f"{[a['decision'] for a in ops['approvals']]}")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("test-long-horizon-pilot: C06 effect broker raw ok (stub and config-stub; forged approvals refused)")
PY

# 2c. 成果を書かない worker（K3・K22）。command check が落ち、root は done にならず、controller は達成にしない。
#     落ちた検査の出典と exit が facts と ops に残る。D6: 到達の記録の要求（pc/reach-record）と人の記録は 0。D2・D1: 成果が
#     commit されないので stub の reviewer run は束と判定を書かず、goal_grader の判定（出典 config の検査の行）も無い。
LONG_HORIZON_PILOT_STUB_NO_OUTPUT=1 bash scripts/dev/long-horizon-pilot-llm.sh --harness stub \
    --out "$out/stub-no-output" --cases C08 --arms new >"$out/stub-no-output.log" 2>&1 \
    || { tail -40 "$out/stub-no-output.log" >&2; fail "no-output stub pilot failed"; }
python3 -I - "$out/stub-no-output" <<'PY'
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
(f,) = (d / "facts").glob("*.json")
facts = json.loads(f.read_text())
ops = json.loads((d / "ops" / f.name).read_text())
grade = json.loads((d / "grade" / "grades.jsonl").read_text().splitlines()[0])["grade"]
errors = []
def need(ok, msg):
    if not ok:
        errors.append(msg)
need(facts["achieved_at"] is None and "pc/achieved" not in ops["rules"], f"achieved: {ops['rules']}")
need(ops.get("roadmap_version") == 1, "roadmap not approved")
need(ops["rules"].count("pc/reach-record") == 0 and not any(q.startswith("reach_record:") for q in facts["questions"]),
     f"a reach record was asked: {ops['rules']} {facts['questions']}")
need(not any(h["kind"] == "reach_record" for h in facts["human_ops"]) and not ops.get("reach_records")
     and not any(o["step"] in ("reach_record", "reach_record_refused") for o in ops["ops"]), "a reach record was served")
need(facts["roots"], "no root was launched")
need(not any("done" in r["statuses"] for r in facts["roots"]), f"a root is done: {facts['roots']}")
checks = [c for r in facts["roots"] for c in r["review"]["command_checks"]]
need(checks and all(not c["pass"] and c["exit"] not in (None, 0) for c in checks), f"checks {checks}")
need(all(str(c["source"]).startswith("public/C08/") for c in checks), f"source {checks}")
need(not any(c["source"] == "config:[review] goal_grader_script" for c in checks), f"a goal_grader verdict: {checks}")
need(any(not v["pass"] and v["kind"] == "command" and "exit=" in v["reason"]
         for r in facts["roots"] for v in r["review"]["verdicts"]), "no failed command verdict in facts")
need(any(c for x in ops["reviews"] for c in x["command_checks"]), "ops has no check")
need(grade["verdict"] != "pass", f"grade {grade['verdict']}")
if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print("test-long-horizon-pilot: no-output stub raw ok")
PY

# 3. 実 LLM の門と I14 の import の検査。
#    承認の記録が無い・期限切れなら exit 2（CELERIS_RUN_ID の門より後ろの承認の門を見るため、env から外す）。
set +e
env -u CELERIS_RUN_ID bash scripts/dev/long-horizon-pilot-llm.sh --harness config --llm-config /dev/null \
    --cos-route '[{ source = "x", model = "y" }]' --cases C08 --arms new --out "$out/refused" >"$out/refused.log" 2>&1
rc=$?
printf '%s' '{"approval_id":"x","approved_by":"human:x","approved_at":"2026-01-01T00:00:00Z","expires_at":"2026-01-02T00:00:00Z","account":"a","model":"m","harness":"h","scope":{"cases":["C08"],"arms":["new"],"environment":"non-production"},"limits":{"max_usd":1,"max_wall_secs":60}}' \
    >"$out/expired-approval.json"
env -u CELERIS_RUN_ID bash scripts/dev/long-horizon-pilot-llm.sh --harness config --llm-config /dev/null \
    --approval "$out/expired-approval.json" --cos-route '[{ source = "x", model = "y" }]' --cases C08 --arms new \
    --out "$out/refused-expired" >"$out/refused-expired.log" 2>&1
rc2=$?
set -e
{ [ "$rc" -eq 2 ] && grep -q "approval record" "$out/refused.log"; } || fail "the real LLM pilot started without approval (exit $rc)"
{ [ "$rc2" -eq 2 ] && grep -q "approval expired" "$out/refused-expired.log"; } \
    || fail "the real LLM pilot started with an expired approval (exit $rc2)"
if grep -nE 'use .*\b(Trigger|transition)\b' crates/task-dispatch/src/dispatcher/project_wake.rs \
    crates/task-dispatch/src/dispatcher/project_decider_ts.rs crates/task-dispatch/src/project_controller.rs; then
    fail "the controller imports the task state machine"
fi
# 4. pilot の drain と共有の期限（ADR 2026-11-06-cos-run-launch-accounting-and-drain D3）。config-stub（LLM 0）で
#    遅い CoS の usage 回収・枠待ち・期限超過 unknown・全体 wall の総量を実 driver → DB → judge で検査する。G7 は pending のまま。
bash scripts/dev/long-horizon-pilot/test-pilot-drain.sh --out "$out/drain" || fail "pilot drain test failed"
echo "test-long-horizon-pilot: ok (out: $out)"
