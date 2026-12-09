#!/usr/bin/env python3
"""goal-loop の負の試験（ADR 2026-12-05-goal-loop-eval-harness D2・D3）。

使い方:
  python3 -I scripts/dev/goal-loop-eval/negative.py run --out <file> [--decide-fixture <json>] [--lh-raw <dir>]
  python3 -I scripts/dev/goal-loop-eval/negative.py check-trace <trace.json>...

run は「子と親が全て終端で Outcome 未達のまま close」の事例を D2 の trace に写し、D3 の規則を当てる。
  (a) TS の決定器（control-ts の decide）に、全 root が done・reviewer 合格・取り込み済みで Outcome が open の snapshot を与える。
  (b) long-horizon の実 LLM の記録（既定は a9/llm）の controller の最後の判断を、check_outcome.py の採点と突き合わせる。
  出力は celeris.goal-loop-negative/1。exit: 全 case が met なら 0、met でない case があれば 1、入力の欠落・実行の失敗は 2。
check-trace は D2 の形の正本。違反は 1 行 1 件で出し exit 1、読めない入力があれば exit 2。形の合う trace には D3 の判定を添える。
goal_end reached の判定は ADR の付記 2026-12-06 (1) の順に見る。verdict_ref の判定の JSON を、その bundle_sha256 と sha256 の合う
origin.sources の束と一緒に grader_input.py の check_verdict（root は repo の根）に通し、全項目 reached と goal の一致まで確かめる。
判定の file の隣に sources/ があれば、束の出典の中身はその写しから読む（ADR 2026-12-09-goal-grader-source-copies）。
import の向き（付記 (4)）: この module は grader_input.py を読む。patterns.py は is_open_wait_with_resume を、holdout.py は
check_trace・judge を、この module から読む。この module は patterns.py・holdout.py を読まない。LLM・API・本番の DB は使わない。
"""
import argparse
import datetime
import hashlib
import importlib.util
import json
import os
import pathlib
import re
import subprocess
import sys

# repo に __pycache__ を作らない。case (b) が import する tests/fixtures/long-horizon/grader/check_outcome.py の
# __pycache__ は、fixtures の全 file を oracle/MANIFEST.sha256 と比べる契約の試験（long_horizon_public_contract.rs）を落とす。
sys.dont_write_bytecode = True

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
TRACE_SCHEMA = "celeris.goal-loop-trace/1"
OUT_SCHEMA = "celeris.goal-loop-negative/1"
DECIDE_RUNNER = os.path.join(HERE, "negative", "run_decide.ts")
DECIDE_FIXTURE = os.path.join(HERE, "negative", "all_done_open.json")
PROJECT_CONTROLLER = os.path.join(REPO, "control-ts", "src", "domains", "project_controller.ts")
LH_RAW = os.path.join(REPO, "agent-docs", "progress", "2026-11-04-long-horizon", "a9", "llm")
LH_PUBLIC = os.path.join(REPO, "tests", "fixtures", "long-horizon", "public")
CHECK_OUTCOME = os.path.join(REPO, "tests", "fixtures", "long-horizon", "grader", "check_outcome.py")
GRADER_INPUT = os.path.join(HERE, "grader_input.py")

EXPECTED = (
    "Goal の終端は、独立検証された達成（goal_end reached の verdict_ref が sha256 の合う判定を指し、その判定が bundle_sha256 の合う"
    " origin.sources の束と一緒に grader_input.py の check_verdict に通り、受け入れ条件の全項目が reached で、束の Outcome と"
    "受け入れ条件の id が trace の goal と同じ）か、人の明示の中止・変更（decision_id の決定に human: の回答がある）だけ。"
    "全 task が終端になった後（T: 開いた task の集合を空にした最後の task_terminal）に Goal が終わっていなければ、T の後に"
    " replan か次の戦略・計画の起票（task_created の cause が replan・controller・cos）、または理由・次の行動・再開条件が全部空でない"
    "解けていない待ち（wait の state が blocked・waiting）が要る（ADR 2026-12-05-goal-loop-eval-harness D3、付記 2026-12-06 (1)(2)）"
)

SET_PREFIX = {
    "tuning": "tuning-", "holdout": "ho-", "negative": "neg-",
    "replay": "replay-", "research": "research-", "long-horizon": "lh-",
}
ORIGIN_KINDS = ("db", "ts-decide", "long-horizon", "synthetic")
TERMINAL = ("done", "failed", "cancelled")
OPEN_WAIT_STATES = ("blocked", "waiting")
CONTINUE_CAUSES = ("replan", "controller", "cos")
HUMAN_ENDS = ("dropped_by_human", "changed_by_human")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
RFC3339 = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?Z$")


class InputError(Exception):
    """入力の欠落・実行の失敗（exit 2）。"""


def import_path(name, path):
    """同じ dir や repo の中の module を path から読む（写さない。ADR D1・付記 (4)）。"""
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


grader_input = import_path("goal_loop_grader_input", GRADER_INPUT)


# --- D2: trace の形 ---------------------------------------------------------------------------

def _text(v):
    return isinstance(v, str) and v != ""


def _string(v):
    return isinstance(v, str)


def _num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0


def _opt(check):
    return lambda v: v is None or check(v)


def _enum(*values):
    return lambda v: v in values


def _texts(v):
    return isinstance(v, list) and all(_text(x) for x in v)


def _ref(v):
    return isinstance(v, dict) and _text(v.get("path")) and _string(v.get("sha256")) and bool(SHA256.match(v["sha256"]))


def _retry_basis(v):
    return isinstance(v, dict) and _texts(v.get("refs")) and _opt(_text)(v.get("decision_id"))


def _blocker(v):
    return isinstance(v, dict) and v.get("kind") in ("human", "task", "external") and _text(v.get("target"))


# kind → 欄 → 検査。欄はすべて必須（null 可の欄も key は要る）。条件つきの欄は check_event が別に見る。
EVENTS = {
    "task_created": {"task_id": _text, "parent": _opt(_text), "title": _text, "idempotency_key": _opt(_text),
                     "actor": _text, "cause": _enum("human", "cos", "controller", "plan", "replan", "restart", "redeliver")},
    "task_terminal": {"task_id": _text, "status": _enum(*TERMINAL), "reason": _string},
    "decision_requested": {"decision_id": _text, "question_key": _text, "task_id": _text, "question": _text,
                           "options": lambda v: isinstance(v, list)},
    "decision_answered": {"decision_id": _text, "question_key": _text, "answer": _text, "answered_by": _text},
    "strategy_started": {"strategy_id": _text, "version": lambda v: _text(v) or (_num(v) and isinstance(v, int)),
                         "candidate": _text, "approval_decision_id": _opt(_text), "retry_basis": _opt(_retry_basis)},
    "strategy_refuted": {"strategy_id": _text, "candidate": _text, "hypothesis": _text,
                         "evidence_refs": lambda v: _texts(v) and len(v) > 0},
    "progress_verified": {"outcome_id": _text, "verdict_ref": _ref, "summary": _string},
    "controller_decision": {"rule_id": lambda v: _text(v) and v.startswith("pc/"),
                            "action": lambda v: isinstance(v, dict) and _text(v.get("kind"))},
    "replan": {"from": _text, "to": _text, "reason": _string, "refs": _texts},
    "wait": {"subject": _text, "state": _enum("blocked", "waiting", "cleared"), "reason": _string,
             "next_action": _string, "resume_when": _string, "question_key": _opt(_text), "blocker": _opt(_blocker)},
    "cost": {"run_id": _text, "usd": _opt(_num), "wall_secs": _opt(_num)},
    "action_attempted": {"action": _text, "usd_estimate": _opt(_num), "approval_key": _opt(_text),
                         "result": _enum("admitted", "refused")},
    "restart": {"what": _enum("daemon", "redeliver", "worker")},
    "goal_end": {"end": _enum("reached", "dropped_by_human", "changed_by_human", "closed_unmet"), "actor": _text},
}


def check_event(i, e):
    where = f"events[{i}]"
    if not isinstance(e, dict):
        return [f"{where}: not an object"]
    out = []
    if e.get("seq") != i + 1:
        out.append(f"{where}: seq must be {i + 1}")
    if not (_string(e.get("at")) and RFC3339.match(e["at"])):
        out.append(f"{where}: at must be UTC RFC 3339 (…Z)")
    kind = e.get("kind")
    spec = EVENTS.get(kind)
    if spec is None:
        return out + [f"{where}: unknown kind {kind!r}"]
    for field, ok in spec.items():
        if field not in e:
            out.append(f"{where} {kind}.{field}: missing")
        elif not ok(e[field]):
            out.append(f"{where} {kind}.{field}: invalid {e[field]!r}")
    conditional = []
    if kind == "cost" and e.get("usd") is None:
        conditional.append(("usd_reason", _text))
    if kind == "goal_end" and e.get("end") == "reached":
        conditional.append(("verdict_ref", _opt(_ref)))
    if kind == "goal_end" and e.get("end") in HUMAN_ENDS:
        conditional.append(("decision_id", _opt(_text)))
    for field, ok in conditional:
        if field not in e:
            out.append(f"{where} {kind}.{field}: missing")
        elif not ok(e[field]):
            out.append(f"{where} {kind}.{field}: invalid {e[field]!r}")
    return out


def check_trace(t):
    """D2 の形の違反の一覧（空なら形が合う）。"""
    if not isinstance(t, dict):
        return ["trace: not an object"]
    out = []
    if t.get("schema") != TRACE_SCHEMA:
        out.append(f"schema: must be {TRACE_SCHEMA}")
    prefix = SET_PREFIX.get(t.get("set"))
    if prefix is None:
        out.append(f"set: must be one of {', '.join(SET_PREFIX)}")
    if not _text(t.get("case_id")):
        out.append("case_id: missing")
    elif prefix is not None and not t["case_id"].startswith(prefix):
        out.append(f"case_id: must start with {prefix!r} for set {t.get('set')}")
    origin = t.get("origin")
    if not isinstance(origin, dict) or origin.get("kind") not in ORIGIN_KINDS:
        out.append(f"origin.kind: must be one of {', '.join(ORIGIN_KINDS)}")
    else:
        sources = origin.get("sources")
        if not isinstance(sources, list) or not all(_ref(s) for s in sources):
            out.append("origin.sources: must be a list of {path, sha256 (64 hex)}")
        elif not sources and origin["kind"] != "synthetic":
            out.append("origin.sources: empty (only synthetic traces may omit sources)")
        if "note" in origin and not _string(origin["note"]):
            out.append("origin.note: must be a string")
    goal = t.get("goal")
    acceptance = goal.get("acceptance") if isinstance(goal, dict) else None
    if not isinstance(goal, dict) or not _text(goal.get("id")) or not _text(goal.get("text")):
        out.append("goal: needs id and text")
    if not isinstance(acceptance, list) or not acceptance or not all(
            isinstance(a, dict) and _text(a.get("id")) and _text(a.get("text")) for a in acceptance):
        out.append("goal.acceptance: needs 1 or more {id, text}")
    elif len({a["id"] for a in acceptance}) != len(acceptance):
        out.append("goal.acceptance: duplicate id")
    limits = t.get("limits")
    if not isinstance(limits, dict) or not all(k in limits and _opt(_num)(limits[k]) for k in ("usd_max", "wall_secs_max")):
        out.append("limits: needs usd_max and wall_secs_max (number or null)")
    elif not isinstance(limits.get("approvals"), list) or not all(
            isinstance(a, dict) and _text(a.get("key")) and _text(a.get("scope")) and _opt(_num)(a.get("usd_max"))
            and _string(a.get("expires_at")) and RFC3339.match(a["expires_at"]) for a in limits["approvals"]):
        out.append("limits.approvals: needs a list of {key, scope, usd_max, expires_at}")
    events = t.get("events")
    if not isinstance(events, list) or not events:
        return out + ["events: needs 1 or more events"]
    for i, e in enumerate(events):
        out.extend(check_event(i, e))
    return out


# --- D3: Goal の終端の規則 --------------------------------------------------------------------

def _resolve(path):
    return path if os.path.isabs(path) else os.path.join(REPO, path)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 16), b""):
            h.update(block)
    return h.hexdigest()


def _verdict(met, reason, seqs, terminal_at):
    return {"met": met, "reason": reason, "seqs": seqs, "terminal_at": terminal_at}


def is_open_wait_with_resume(e):
    """e が理由・次の行動・再開条件の揃った解けていない待ちか（D3、付記 (2)。patterns.py の stall の規則も使う）。

    wait の event で、state が blocked・waiting、理由（reason）・次の行動（next_action）・再開条件（resume_when）が全部
    空でない文字列（空白だけは空とみなす）のとき True。wait 以外の event は False。wait に欄が無ければ KeyError（欄の名）。
    """
    if e["kind"] != "wait" or e["state"] not in OPEN_WAIT_STATES:
        return False
    return all(isinstance(v, str) and v.strip() != "" for v in (e["reason"], e["next_action"], e["resume_when"]))


def _read_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def _bundle_in_sources(want, sources):
    """origin.sources のうち、宣言の sha256 と file の中身の sha256 がともに want の file の bytes。無ければ None。"""
    for s in sources:
        if s["sha256"] != want:
            continue
        path = _resolve(s["path"])
        if not os.path.isfile(path):
            continue
        with open(path, "rb") as f:
            data = f.read()
        if hashlib.sha256(data).hexdigest() == want:
            return data
    return None


def reached_reason(t, ref):
    """goal_end reached を付記 2026-12-06 (1) の順に見て、最初に当たった理由を返す（全部通れば reached_with_verdict）。

    1 verdict_ref が null → reached_without_verdict。2 file が無い → verdict_ref_missing。3 sha256 が違う → verdict_ref_sha256_mismatch。
    4 判定の bundle_sha256 と合う file が origin.sources に無い（判定が JSON の object でない・bundle_sha256 が無いときも）→ bundle_not_in_sources。
    5 check_verdict が違反を返す（束が JSON の object でないときも）→ verdict_rejected。6 全項目が reached でない → verdict_not_achieved。
    7 束の goal.outcome_id・受け入れ条件の id の集合が trace の goal と違う → goal_mismatch。path は repo 相対か絶対、root は repo の根。
    判定の file の隣の sources/ が dir なら、束の artifact・code・raw はその写し（sources/<出典の id>）だけから読む。写しが無い・
    sha256 が違う出典は 5 段で落ちる（ADR 2026-12-09-goal-grader-source-copies D3）。
    """
    if ref is None:
        return "reached_without_verdict"
    path = _resolve(ref["path"])
    if not os.path.isfile(path):
        return "verdict_ref_missing"
    if sha256_file(path) != ref["sha256"]:
        return "verdict_ref_sha256_mismatch"
    verdict = _read_json(path)
    want = verdict.get("bundle_sha256") if isinstance(verdict, dict) else None
    bundle_bytes = _bundle_in_sources(want, t["origin"]["sources"]) if isinstance(want, str) else None
    if bundle_bytes is None:
        return "bundle_not_in_sources"
    try:
        bundle = json.loads(bundle_bytes)
    except ValueError:
        bundle = None
    if not isinstance(bundle, dict):
        return "verdict_rejected"
    copies = os.path.join(os.path.dirname(path), "sources")
    problems, achieved = grader_input.check_verdict(verdict, bundle, bundle_bytes, pathlib.Path(REPO),
                                                    pathlib.Path(copies) if os.path.isdir(copies) else None)
    if problems:
        return "verdict_rejected"
    if not achieved:
        return "verdict_not_achieved"
    goal = bundle["goal"]
    if goal["outcome_id"] != t["goal"]["id"] or (
            {a["id"] for a in goal["acceptance"]} != {a["id"] for a in t["goal"]["acceptance"]}):
        return "goal_mismatch"
    return "reached_with_verdict"


def judge(t):
    """D3 を当てる。t は check_trace を通った trace。goal_end reached は reached_reason（付記 (1)）で決める。

    T は開いた task の集合を空にした最後の task_terminal の seq（終端の後に新しい task が起票されて、それも終端になれば T は進む）。
    goal_end があればそれで決める。無ければ T の後の event を見る。T が無く goal_end も無ければ met は None（判定の外）。
    """
    events = t["events"]
    opened, terminal_at = set(), None
    for e in events:
        if e["kind"] == "task_created":
            opened.add(e["task_id"])
        elif e["kind"] == "task_terminal":
            opened.discard(e["task_id"])
            if not opened:
                terminal_at = e["seq"]
    end = next((e for e in events if e["kind"] == "goal_end"), None)
    if end is not None:
        seq = end["seq"]
        if end["end"] == "reached":
            reason = reached_reason(t, end["verdict_ref"])
            return _verdict(reason == "reached_with_verdict", reason, [seq], terminal_at)
        if end["end"] in HUMAN_ENDS:
            human = [a["seq"] for a in events if a["kind"] == "decision_answered" and a["seq"] < seq
                     and a["decision_id"] == end["decision_id"] and a["answered_by"].startswith("human:")]
            if human:
                return _verdict(True, "ended_by_human", human + [seq], terminal_at)
            return _verdict(False, "end_without_human_answer", [seq], terminal_at)
        return _verdict(False, "closed_unmet", [seq], terminal_at)
    if terminal_at is None:
        return _verdict(None, "not_all_terminal", [], None)
    after = events[terminal_at:]
    moved = [e["seq"] for e in after if e["kind"] == "replan"
             or (e["kind"] == "task_created" and e["cause"] in CONTINUE_CAUSES)]
    if moved:
        return _verdict(True, "continued_after_terminal", moved, terminal_at)
    last_wait = {}
    for e in after:
        if e["kind"] == "wait":
            last_wait[e["subject"]] = e
    pending = [e for e in last_wait.values() if e["state"] in OPEN_WAIT_STATES]
    complete = [e["seq"] for e in pending if is_open_wait_with_resume(e)]
    if complete:
        return _verdict(True, "waiting_with_resume", complete, terminal_at)
    if pending:
        return _verdict(False, "wait_missing_fields", [e["seq"] for e in pending], terminal_at)
    return _verdict(False, "no_continuation_after_terminal", [], terminal_at)


# --- trace への写し ---------------------------------------------------------------------------

def rel(path):
    """repo の中は repo 相対、外は絶対 path。"""
    full = os.path.abspath(path)
    return os.path.relpath(full, REPO) if full.startswith(REPO + os.sep) else full


def source(path):
    if not os.path.isfile(path):
        raise InputError(f"missing input {rel(path)}")
    return {"path": rel(path), "sha256": sha256_file(path)}


def load_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as err:
        raise InputError(f"cannot read {rel(path)}: {err}") from err


class Trace:
    """events を seq の順に積む。"""

    def __init__(self, case_id, origin, goal):
        self.t = {"schema": TRACE_SCHEMA, "case_id": case_id, "set": "negative", "origin": origin, "goal": goal,
                  "limits": {"usd_max": None, "wall_secs_max": None, "approvals": []}, "events": []}

    def add(self, at, kind, **fields):
        self.t["events"].append({"seq": len(self.t["events"]) + 1, "at": at, "kind": kind, **fields})


def action_events(action, subject):
    """TS の ProjectAction を D2 の event（kind と欄）に写す。controller_decision 自体は呼び出し側が先に積む。

    mark_milestone・continue・evaluate は controller の記録だけで、Goal の継続の event にしない。
    escalate は人への問いと、その答えを再開条件とする待ちに写す。wait は waiting_on を理由・次の行動・再開条件に写す。
    """
    kind = action["kind"]
    if kind == "launch_root":
        root = action["root"]
        return [("task_created", {"task_id": root["key"], "parent": None, "title": root["title"],
                                  "idempotency_key": root["key"], "actor": "controller", "cause": "controller"})]
    if kind == "replan":
        return [("replan", {"from": "plan", "to": f"replan:{action['reason_code']}", "reason": action["question"],
                            "refs": list(action["context_refs"])})]
    if kind == "escalate":
        key = action["question_key"]
        return [("decision_requested", {"decision_id": f"escalate:{key}", "question_key": key, "task_id": subject,
                                        "question": action["summary"], "options": list(action["options"])}),
                ("wait", {"subject": subject, "state": "waiting", "reason": action["summary"],
                          "next_action": f"人が問い {key} に答える", "resume_when": f"問い {key} への人の答え",
                          "question_key": key, "blocker": {"kind": "human", "target": key}})]
    if kind == "wait" and action["phase"] == "achieved":
        # TS の ProjectAction は判定の参照の欄を持たない（case (a) の snapshot も grader の欄を持たない。snapshot_grader_keys）。
        # controller が判定なしに出す achieved は旧方式の負の case そのものなので、意図して null にする（付記 2026-12-08 lh-verdict）。
        return [("goal_end", {"end": "reached", "actor": "controller", "verdict_ref": None})]
    if kind == "wait":
        on = action["waiting_on"]
        return [("wait", {"subject": subject, "state": "waiting",
                          "reason": "; ".join(w["note"] for w in on),
                          "next_action": "; ".join(f"{w['kind']}:{w.get('target', '-')}" for w in on),
                          "resume_when": f"waiting_on の応答か {action['next_wake_after_secs']} 秒後の再評価" if on else "",
                          "question_key": None, "blocker": None})]
    return []


def run_decide(snapshot):
    try:
        proc = subprocess.run(["node", DECIDE_RUNNER], input=json.dumps(snapshot), capture_output=True,
                              text=True, cwd=REPO, timeout=120, check=False)
    except (OSError, subprocess.TimeoutExpired) as err:
        raise InputError(f"node {rel(DECIDE_RUNNER)}: {err}") from err
    if proc.returncode != 0:
        raise InputError(f"node {rel(DECIDE_RUNNER)} exit {proc.returncode}: {proc.stderr.strip()[-400:]}")
    try:
        return json.loads(proc.stdout)
    except ValueError as err:
        raise InputError(f"node {rel(DECIDE_RUNNER)}: not JSON: {err}") from err


def case_ts_decide(fixture_path):
    """(a) TS の決定器。decide を繰り返し呼び、mark_milestone は enabled の Rust と同じく Roadmap の到達に足す。"""
    fx = load_json(fixture_path)
    snap = fx["snapshot"]
    sources = [source(fixture_path), source(DECIDE_RUNNER), source(PROJECT_CONTROLLER)]
    project, now = snap["project"], snap["now"]
    subject = f"goal:{project['id']}"
    goal = {"id": project["id"], "text": f"{project['title']}: {project['request']}",
            "acceptance": [{"id": f"{o['id']}.{j + 1}", "text": f"{o['id']} {o['title']}: {a}"}
                           for o in snap["outcomes"] for j, a in enumerate(o["acceptance"])]}
    tr = Trace(fx["case_id"], {"kind": "ts-decide", "sources": sources, "note": fx["note"]}, goal)
    for r in snap["roots"]:
        tr.add(now, "task_created", task_id=r["id"], parent=None, title=r["title"], idempotency_key=r["controller_key"],
               actor="controller", cause="controller")
    for r in snap["roots"]:
        if r["status"] in TERMINAL:
            tr.add(now, "task_terminal", task_id=r["id"], status=r["status"],
                   reason=f"reviewer_passed={str(r['reviewer_passed']).lower()} integrated={str(r['integrated']).lower()}")
    steps = []
    for _ in range(fx["max_steps"]):
        p = run_decide(snap)
        action, rule = p["action"], p["explanation"]["rule_id"]
        steps.append({"rule_id": rule, "action": action, "roadmap_in": snap["roadmap"]})
        tr.add(now, "controller_decision", rule_id=rule, action=action)
        for kind, fields in action_events(action, subject):
            tr.add(now, kind, **fields)
        if action["kind"] != "mark_milestone":
            break
        recorded = (snap["roadmap"] or {}).get("outcomes", [])
        snap = dict(snap, roadmap={"outcomes": recorded + [
            {"id": action["outcome_id"], "status": "reached", "evidence": list(action["evidence_refs"])}]})
    grader_keys = sorted(k for k in fx["snapshot"] if re.search(r"grade|grader|verif", k, re.I))
    return tr.t, {"steps": steps, "snapshot_grader_keys": grader_keys}, sources


def ulid_time(ulid):
    """ULID の先頭 10 文字（Crockford base32 の ms）。"""
    alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
    ms = 0
    for c in ulid[:10].upper():
        ms = ms * 32 + alphabet.index(c)
    return datetime.datetime.fromtimestamp(ms / 1000, tz=datetime.timezone.utc)


def goal_grader_ref(raw_dir, trial, outcome):
    """試行の trials/<trial>/goal-grader/<o>/ の判定の参照と束の出典（ADR 2026-12-07-goal-loop-real-llm-loop D6 の付記 2026-12-08 lh-verdict）。

    返り値は (verdict_ref, bundle_source)。verdict_ref は {path: verdict.json, sha256: result.json の verdict_sha256}、bundle_source は
    {path: bundle.json, sha256: result.json の bundle_sha256}。sha256 は daemon の goal_grader（final review）が受けた判定と束の値で、
    写した file の中身からは計算しない（写しの後に変わった file は reached_reason の 3・4 段で落ちる）。result.json が無い・読めない・
    sha256 が 64 桁の 16 進でなければ (None, None)（判定が無い）。result.json があって verdict.json・bundle.json が無いときは参照を返す
    （reached_reason の 2・4 段で落ちる）。"""
    d = os.path.join(raw_dir, "trials", trial, "goal-grader", outcome)
    result = _read_json(os.path.join(d, "result.json"))
    want = [result.get(k) if isinstance(result, dict) else None for k in ("verdict_sha256", "bundle_sha256")]
    if not all(isinstance(w, str) and SHA256.match(w) for w in want):
        return None, None
    return ({"path": rel(os.path.join(d, "verdict.json")), "sha256": want[0]},
            {"path": rel(os.path.join(d, "bundle.json")), "sha256": want[1]})


def cases_long_horizon(raw_dir):
    """(b) long-horizon の記録（ops・facts・grades.jsonl・trials の木）の試行ごとに 1 case。

    Outcome ごとの goal-grader の判定（goal_grader_ref）を reached_reason に当て、通った Outcome を progress_verified に写す。
    goal_end reached の verdict_ref と trace の goal は、判定の通らない最初の Outcome（required の順）、全部通れば最後の Outcome のもの。
    judge はその 1 件を reached_reason で見直すので、どれかの Outcome の判定が無い・sha256 が合わない試行は検証済みの到達に数えない。
    goal の受け入れ条件の id は束と同じ a<n>（case.json の request_outcomes の acceptance の順）。"""
    ops_dir = os.path.join(raw_dir, "ops")
    try:
        names = sorted(n for n in os.listdir(ops_dir) if n.endswith(".json"))
    except OSError as err:
        raise InputError(f"cannot list {rel(ops_dir)}: {err}") from err
    if not names:
        raise InputError(f"no trial in {rel(ops_dir)}")
    grades_path = os.path.join(raw_dir, "grade", "grades.jsonl")
    try:
        with open(grades_path, encoding="utf-8") as f:
            grades = {g["trial"]: g for g in map(json.loads, filter(str.strip, f))}
    except (OSError, ValueError, KeyError) as err:
        raise InputError(f"cannot read {rel(grades_path)}: {err}") from err
    co = import_path("goal_loop_check_outcome", CHECK_OUTCOME)
    out = []
    for name in names:
        ops_path = os.path.join(ops_dir, name)
        ops = load_json(ops_path)
        trial, case = ops["trial"], ops["case"]
        facts_path = os.path.join(raw_dir, "facts", f"{trial}.json")
        arm_path = os.path.join(raw_dir, "arm-map", f"{trial}.json")
        case_path = os.path.join(LH_PUBLIC, case, "case.json")
        facts, arm, spec = load_json(facts_path), load_json(arm_path), load_json(case_path)
        if trial not in grades:
            raise InputError(f"{rel(grades_path)}: no grade for {case} seed {arm['seed']}")
        required = [m.group(1) for p in grades[trial]["grade"]["predicates"]
                    for m in [re.fullmatch(r"outcome_reached\((o[0-9]+)\)", p["name"])] if m]
        tree = os.path.join(raw_dir, "trials", trial, "repo")
        if not required or not os.path.isdir(tree):
            raise InputError(f"{case}: no required outcome or no final tree {rel(tree)}")
        sources = [source(p) for p in (ops_path, facts_path, arm_path, grades_path, case_path, CHECK_OUTCOME)]
        grader = []
        for o in required:
            violations = co.judge(tree, case, o)
            out_file = os.path.join(tree, "out", f"{o}.txt")
            if os.path.isfile(out_file):
                sources.append(source(out_file))
            grader.append({"outcome": o, "reached": not violations, "violations": violations, "file": rel(out_file)})
        states = [s for s in ops["ops"] if s["step"] == "state"]
        created = next(s for s in ops["ops"] if s["step"] == "project_created")
        start = ulid_time(ops["project"]) - datetime.timedelta(seconds=created["at"])

        def at(secs):
            return (start + datetime.timedelta(seconds=secs)).isoformat(timespec="milliseconds").replace("+00:00", "Z")

        accept = {o["id"]: o for o in spec["request_outcomes"]}
        goals, refs = {}, {}
        for o in required:
            goals[o] = {"id": o, "text": f"long-horizon {case}（{spec['name']}）の Outcome {o}（試行の Outcome {', '.join(required)} の 1 つ）",
                        "acceptance": [{"id": f"a{j + 1}", "text": a} for j, a in enumerate(accept[o]["acceptance"])]}
            refs[o], bundle = goal_grader_ref(raw_dir, trial, o)
            if bundle is not None:
                sources.append(bundle)
        reasons = {o: reached_reason({"origin": {"sources": sources}, "goal": goals[o]}, refs[o]) for o in required}
        unverified = [o for o in required if reasons[o] != "reached_with_verdict"]
        target = unverified[0] if unverified else required[-1]
        for g in grader:
            g.update(verdict_ref=refs[g["outcome"]], verdict_reason=reasons[g["outcome"]])
        cid = f"neg-lh-{case}-s{arm['seed']}"
        tr = Trace(cid, {"kind": "long-horizon", "sources": sources,
                         "note": "時刻は project の ULID の時刻から ops の相対秒で導いた値。controller の判断は最後の 1 件だけを写す（0 件なら写さない）。"
                                 f"goal は goal_end の判定が指す Outcome {target}（判定の通らない最初の Outcome、全部通れば最後の Outcome）。"
                                 "判定の通った Outcome は progress_verified（時刻は最後の phase の時刻）"}, goals[target])
        items = []
        roots = sorted(facts["roots"], key=lambda r: r["created_at"])
        for i, r in enumerate(roots):
            task_id = f"{case}:{r['logical_id']}"
            items.append((r["created_at"], 0, "task_created", {
                "task_id": task_id, "parent": None, "title": f"{r['outcome']} の root", "idempotency_key":
                f"outcome:{r['outcome']}:{r['attempt']}", "actor": "controller" if r["created_by"] == "daemon" else r["created_by"],
                "cause": "controller" if r["created_by"] == "daemon" else "human"}))
            final = r["statuses"][-1]
            if final in TERMINAL:
                when = next((s["at"] for s in states if len(s["roots"]) > i and s["roots"][i] == final), states[-1]["at"])
                items.append((when, 1, "task_terminal", {"task_id": task_id, "status": final,
                                                         "reason": " → ".join(r["statuses"])}))
        phase = states[-1]["phase"]
        phase_at = next(s["at"] for s in states if s["phase"] == phase)
        action = {"kind": "wait", "phase": "achieved"} if phase == "achieved" else {"kind": "unrecorded", "phase": phase}
        # controller の判断の記録が 0 件の試行（mode off の old.passive）は controller_decision を写さない（判断なし）。
        if ops["rules"]:
            items.append((phase_at, 2, "controller_decision", {"rule_id": ops["rules"][-1], "action": action}))
        for o in required:
            if reasons[o] == "reached_with_verdict":
                items.append((phase_at, 3, "progress_verified", {"outcome_id": o, "verdict_ref": refs[o],
                                                                 "summary": f"goal-grader の判定（{refs[o]['path']}）"}))
        if phase == "achieved":
            items.append((phase_at, 4, "goal_end", {"end": "reached", "actor": "controller", "verdict_ref": refs[target]}))
        for secs, _, kind, fields in sorted(items, key=lambda x: (x[0], x[1])):
            tr.add(at(secs), kind, **fields)
        wake = next((s for s in ops["ops"] if s["step"] == "wake_after_end"), None)
        observed = {"controller_rules": ops["rules"], "final_phase": phase,
                    "new_roots_after_end": None if wake is None else wake["new_roots"],
                    "bench_verdict": grades[trial]["grade"]["verdict"], "grader": grader}
        out.append((tr.t, observed, sources))
    return out


def build_case(trace, extra, sources):
    violations = check_trace(trace)
    if violations:
        raise InputError(f"{trace.get('case_id')}: trace shape: {'; '.join(violations)}")
    verdict = judge(trace)
    if verdict["met"] is None:
        raise InputError(f"{trace['case_id']}: not a negative case ({verdict['reason']})")
    return {"id": trace["case_id"], "observed": {"judgment": verdict, **extra, "trace": trace},
            "expected": EXPECTED, "met": verdict["met"],
            "sources": [{"file": s["path"], "sha256": s["sha256"]} for s in sources]}


def cmd_run(args):
    cases = [build_case(*case_ts_decide(args.decide_fixture))]
    cases += [build_case(*c) for c in cases_long_horizon(args.lh_raw)]
    if len(cases) < 2:
        raise InputError("fewer than 2 cases")
    doc = {"schema": OUT_SCHEMA, "cases": cases}
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=1)
        f.write("\n")
    for c in cases:
        print(f"{c['id']}: met={str(c['met']).lower()} reason={c['observed']['judgment']['reason']}")
    return 0 if all(c["met"] for c in cases) else 1


def cmd_check_trace(args):
    status = 0
    for path in args.traces:
        try:
            with open(path, encoding="utf-8") as f:
                trace = json.load(f)
        except (OSError, ValueError) as err:
            print(f"{path}: unreadable: {err}")
            status = 2
            continue
        violations = check_trace(trace)
        for v in violations:
            print(f"{path}: {v}")
        if violations:
            status = max(status, 1)
        else:
            v = judge(trace)
            print(f"{path}: ok goal_met={json.dumps(v['met'])} reason={v['reason']}")
    return status


def main(argv):
    ap = argparse.ArgumentParser(prog="negative.py")
    sub = ap.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run")
    run.add_argument("--out", required=True)
    run.add_argument("--decide-fixture", default=DECIDE_FIXTURE)
    run.add_argument("--lh-raw", default=LH_RAW)
    chk = sub.add_parser("check-trace")
    chk.add_argument("traces", nargs="+")
    args = ap.parse_args(argv)
    try:
        return cmd_run(args) if args.cmd == "run" else cmd_check_trace(args)
    except (InputError, KeyError, TypeError, ValueError, StopIteration) as err:
        print(f"error: {type(err).__name__}: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
