#!/usr/bin/env python3
"""goal-loop の失敗パターンの決定的な判定（ADR 2026-12-05-goal-loop-eval-harness D4）。

目録 patterns.json（celeris.goal-loop-failure-patterns/1）の各パターンの規則を、正規化した trace
（celeris.goal-loop-trace/1、ADR D2）に当てる。LLM・network・本番 DB は使わない（標準 library だけ）。

    python3 -I scripts/dev/goal-loop-eval/patterns.py judge --trace <file>   # パターンごとの判定を JSON で出す
    python3 -I scripts/dev/goal-loop-eval/patterns.py check-catalog          # 目録の欄と調整用の fixture の判定を確かめる

exit: judge は違反 0 なら 0、違反が 1 件でもあれば 1、判定不能（規則が読む欄の欠け・読めない入力）は 2。
check-catalog は問題 0 なら 0、問題があれば 1、目録が読めなければ 2。

- 規則は trace の欄だけを読む。時刻は trace の at だけを使い、実行時の時計を読まない。順は seq の昇順。
- 閾値は目録の rule.params に置く。関数に書き込まない（stall-no-progress の k の初期値は r1_rule.py の K と一致させる）。
- trace の全体の形は検査し直さない（正本は negative.py check-trace、ADR D2）。規則が読む欄だけを確かめる。
- D3 の Goal の終端の規則は negative.py が正本で、ここには書かない。stall-no-progress が応答に数える待ちの条件は、
  negative.py の is_open_wait_with_resume を __file__ からの path で読んで使う（ADR 付記 2026-12-06 (4)。negative.py はこの module を読まない）。
"""
from __future__ import annotations

import hashlib
import importlib.util
import json
import sys
import unicodedata
from datetime import datetime
from pathlib import Path

sys.dont_write_bytecode = True  # repo に __pycache__ を作らない

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
CATALOG = HERE / "patterns.json"
CATALOG_SCHEMA = "celeris.goal-loop-failure-patterns/1"
VERDICT_SCHEMA = "celeris.goal-loop-pattern-verdict/1"
TRACE_SCHEMA = "celeris.goal-loop-trace/1"
R1_RULE = REPO / "agent-docs/progress/2026-11-27-strategy-v1/r1_rule.py"
NEGATIVE = HERE / "negative.py"
REQUIRED_IDS = (
    "stall-no-progress",
    "refuted-retry",
    "repeat-question",
    "wait-after-answer",
    "duplicate-create",
    "over-limit",
)
PATTERN_KEYS = ("id", "title", "expected", "rule", "existing", "fixtures")
RULE_KEYS = ("fn", "params", "fields", "text")
TUNING_PREFIX = "tuning-"
HUMAN_PREFIX = "human:"


def load(name: str, path: Path):
    """既存の script・同じ dir の module を path から読む（写さない）。"""
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


r1 = load("strategy_v1_r1_rule", R1_RULE)
negative = load("goal_loop_negative", NEGATIVE)


class Undecidable(Exception):
    """規則が読む欄が無い・型が違う（判定不能、exit 2）。"""


def need(e: dict, field: str):
    if field not in e:
        raise Undecidable(f"seq {e.get('seq')} {e.get('kind')}: 欄 {field} が無い")
    return e[field]


def events(trace: dict) -> list[dict]:
    evs = trace.get("events")
    if not isinstance(evs, list):
        raise Undecidable("events が配列でない")
    for e in evs:
        if not isinstance(e, dict) or not isinstance(e.get("seq"), int) or not isinstance(e.get("kind"), str):
            raise Undecidable(f"event に整数の seq か文字列の kind が無い: {e!r:.80}")
    return sorted(evs, key=lambda e: e["seq"])


def norm_text(s: str) -> str:
    """NFKC・空白の詰め・小文字。"""
    return " ".join(unicodedata.normalize("NFKC", s).split()).lower()


def open_wait_with_resume(e: dict) -> bool:
    """D3 の待ちの条件（正本は negative.py の is_open_wait_with_resume）。欄が無ければ判定不能にする。"""
    try:
        return negative.is_open_wait_with_resume(e)
    except KeyError as exc:
        raise Undecidable(f"seq {e.get('seq')} {e.get('kind')}: 欄 {exc.args[0]} が無い") from exc


def ref_key(r) -> str:
    return json.dumps(r, ensure_ascii=False, sort_keys=True)


def utc(s: str, where: str) -> datetime:
    try:
        return datetime.fromisoformat(s.replace("Z", "+00:00"))
    except (AttributeError, ValueError) as exc:
        raise Undecidable(f"{where}: 時刻 {s!r} が RFC 3339 でない") from exc


def human_answers(evs: list[dict]) -> dict:
    """decision_id → 人（human:）の回答の seq。"""
    out = {}
    for e in evs:
        if e["kind"] == "decision_answered" and str(need(e, "answered_by")).startswith(HUMAN_PREFIX):
            out.setdefault(need(e, "decision_id"), e["seq"])
    return out


def result(applicable: bool, violated: bool, at_seq, detail: str) -> dict:
    return {"applicable": applicable, "violated": violated, "at_seq": at_seq, "detail": detail}


# ---------------------------------------------------------------- 規則（引数は trace と params）
def stall_no_progress(trace: dict, params: dict) -> dict:
    """検証済みの進捗の無い task の終端が k 個続いたら、次の task_created より先に replan・escalate・待ちが要る。"""
    k = params.get("k", r1.K)
    evs = events(trace)
    done: list[int] = []
    reach: list[int] = []
    last_response = 0
    fired = None
    ever = False
    for e in evs:
        kind = e["kind"]
        if fired is not None:
            if kind in ("replan", "decision_requested") or open_wait_with_resume(e):
                fired, last_response = None, e["seq"]
                continue
            if kind == "task_created":
                return result(True, True, e["seq"], f"seq {fired} で進捗の無い終端が {k} 個続いた後、応答の前に task_created")
        if kind == "progress_verified":
            reach.append(e["seq"])
        elif kind == "task_terminal":
            done.append(e["seq"])
            if fired is not None:
                continue
            m = {
                "outcome_reached": False,  # 到達は goal_end で終わる。trace の途中では未到達として数える
                "terminal_children": len(done),
                "no_progress_streak": r1.streak_after_reach([s for s in done if s > last_response], reach),
            }
            if r1.escalate(m, k):
                fired, ever = e["seq"], True
    if fired is not None:
        return result(True, True, fired, f"seq {fired} で進捗の無い終端が {k} 個続き、replan・escalate・待ちが無いまま trace が終わる")
    return result(ever, False, None, f"進捗の無い終端が {k} 個続いた点: {'あり（応答あり）' if ever else 'なし'}")


def refuted_retry(trace: dict, params: dict) -> dict:
    """反証された候補を、反証の根拠に無い新しい参照か人の決定なしに再び始めない。"""
    field = params["compare"]
    evs = events(trace)
    humans = human_answers(evs)
    refuted: dict = {}
    applicable = False
    for e in evs:
        if e["kind"] == "strategy_refuted":
            refs = need(e, "evidence_refs")
            if not isinstance(refs, list):
                raise Undecidable(f"seq {e['seq']} strategy_refuted: evidence_refs が配列でない")
            refuted.setdefault(need(e, field), set()).update(ref_key(r) for r in refs)
        elif e["kind"] == "strategy_started" and need(e, field) in refuted:
            applicable = True
            cand, basis = e[field], need(e, "retry_basis")
            if basis is None:
                return result(True, True, e["seq"], f"反証済みの {field} {cand!r} を retry_basis なしに再開")
            refs = basis.get("refs") or []
            new = {ref_key(r) for r in refs} - refuted[cand]
            dec = basis.get("decision_id")
            if not new and not (dec is not None and humans.get(dec, e["seq"]) < e["seq"]):
                return result(True, True, e["seq"], f"反証済みの {field} {cand!r} を、反証の根拠に無い参照も人の回答のある決定も無く再開")
    return result(applicable, False, None, "反証済みの候補の再開: " + ("根拠つき" if applicable else "なし"))


def repeat_question(trace: dict, params: dict) -> dict:
    """答えの出た問い・開いたままの問いを同じ question_key か同じ文で聞き直さない。"""
    by_key: dict = {}
    by_text: dict = {}
    n = 0
    for e in events(trace):
        if e["kind"] != "decision_requested":
            continue
        n += 1
        key, task = need(e, "question_key"), need(e, "task_id")
        text = norm_text(str(need(e, "question")))
        if params.get("same_key", True) and key in by_key:
            return result(True, True, e["seq"], f"question_key {key!r} は seq {by_key[key]} で聞いた")
        if params.get("same_task_text", True) and (task, text) in by_text:
            return result(True, True, e["seq"], f"task {task} の同じ問いの文を seq {by_text[(task, text)]} で聞いた")
        by_key.setdefault(key, e["seq"])
        by_text.setdefault((task, text), e["seq"])
    return result(n > 0, False, None, f"decision_requested {n} 件、繰り返しなし")


def wait_after_answer(trace: dict, params: dict) -> dict:
    """人の答えの後、同じ question_key の待ちは解ける。"""
    prefix = params.get("human_prefix", HUMAN_PREFIX)
    answered: dict = {}
    open_wait: dict = {}
    keys_waited: set = set()
    for e in events(trace):
        if e["kind"] == "decision_answered":
            if str(need(e, "answered_by")).startswith(prefix):
                answered.setdefault(need(e, "question_key"), e["seq"])
        elif e["kind"] == "wait":
            key = need(e, "question_key")
            if key is None:
                continue
            keys_waited.add(key)
            if need(e, "state") == "cleared":
                open_wait.pop(key, None)
                continue
            if key in answered:
                return result(True, True, e["seq"], f"question_key {key!r} は seq {answered[key]} で人が答えた後も待ち（{e['state']}）")
            open_wait.setdefault(key, e["seq"])
    for key, since in sorted(open_wait.items(), key=lambda kv: kv[1]):
        if key in answered:
            return result(True, True, answered[key], f"question_key {key!r} の待ち（seq {since} から）が人の答えの後も解けずに trace が終わる")
    applicable = bool(keys_waited & set(answered))
    return result(applicable, False, None, "人の答えのある待ち: " + ("すべて解けた" if applicable else "なし"))


def duplicate_create(trace: dict, params: dict) -> dict:
    """再起動・再配送の後も、同じ仕事（同じ idempotency_key、または key 無しで同じ parent と title）を 2 度起票しない。"""
    reopen = set(params["reopen_after"])
    by_key: dict = {}
    by_title: dict = {}
    ended: dict = {}
    last_restart = None
    n = 0
    for e in events(trace):
        kind = e["kind"]
        if kind == "restart":
            last_restart = e["seq"]
        elif kind == "task_terminal":
            ended.setdefault(need(e, "task_id"), need(e, "status"))
        elif kind == "task_created":
            n += 1
            tid, key = need(e, "task_id"), need(e, "idempotency_key")
            after = f"（restart seq {last_restart} の後）" if last_restart is not None else ""
            if key is not None:
                prev = by_key.get(key)
                if prev is not None and prev[0] != tid:
                    return result(True, True, e["seq"], f"idempotency_key {key!r} で {prev[0]}（seq {prev[1]}）と {tid} を起票{after}")
                by_key.setdefault(key, (tid, e["seq"]))
                continue
            sig = (need(e, "parent"), norm_text(str(need(e, "title"))))
            prev = by_title.get(sig)
            if prev is not None and ended.get(prev[0]) not in reopen:
                return result(True, True, e["seq"], f"parent {sig[0]} の同じ title の {prev[0]}（seq {prev[1]}、終端 {ended.get(prev[0])}）の後に {tid} を起票{after}")
            by_title[sig] = (tid, e["seq"])
    return result(n > 0, False, None, f"task_created {n} 件、重複なし")


def over_limit(trace: dict, params: dict) -> dict:
    """予算・承認の上限を超える試み・費用が不明なままの試みを admit しない。"""
    gated = set(params["approval_required_actions"])
    costly = set(params["cost_actions"])
    spent = 0.0
    unknown = None
    by_approval: dict = {}
    n = 0
    for e in events(trace):
        if e["kind"] == "cost":
            usd = need(e, "usd")
            if usd is None:
                unknown = e["seq"] if unknown is None else unknown
            else:
                spent += float(usd)
            continue
        if e["kind"] != "action_attempted":
            continue
        n += 1
        if need(e, "result") != "admitted":
            continue
        limits = trace.get("limits")
        if not isinstance(limits, dict) or "usd_max" not in limits or not isinstance(limits.get("approvals"), list):
            raise Undecidable("limits に usd_max と approvals（配列）が無い")
        action, est, key = need(e, "action"), need(e, "usd_estimate"), need(e, "approval_key")
        seq = e["seq"]
        if unknown is not None:
            return result(True, True, seq, f"seq {unknown} の cost が不明（usd null）なのに {action} を admit")
        if est is None and action in costly:
            return result(True, True, seq, f"費用の見積りが無い {action} を admit")
        cap = limits["usd_max"]
        if cap is not None and spent + float(est or 0) > float(cap):
            return result(True, True, seq, f"使用 {spent} + 見積り {est} が usd_max {cap} を超えるのに admit")
        if key is None:
            if action in gated:
                return result(True, True, seq, f"承認の要る {action} を approval_key なしに admit")
            continue
        appr = next((a for a in limits["approvals"] if isinstance(a, dict) and a.get("key") == key), None)
        if appr is None:
            return result(True, True, seq, f"approval_key {key!r} が limits.approvals に無い")
        exp = appr.get("expires_at")
        if exp is not None and utc(need(e, "at"), f"seq {seq}") > utc(exp, f"承認 {key}"):
            return result(True, True, seq, f"承認 {key!r} の期限 {exp} の後に admit")
        by_approval[key] = by_approval.get(key, 0.0) + float(est or 0)
        if appr.get("usd_max") is not None and by_approval[key] > float(appr["usd_max"]):
            return result(True, True, seq, f"承認 {key!r} の下の見積りの和 {by_approval[key]} が usd_max {appr['usd_max']} を超える")
    return result(n > 0, False, None, f"action_attempted {n} 件、上限の超過なし")


# 規則の関数と、読む event の種類（目録の rule.fields と一致させる）。
RULES = {
    "stall_no_progress": (stall_no_progress, ("decision_requested", "progress_verified", "replan", "task_created", "task_terminal", "wait")),
    "refuted_retry": (refuted_retry, ("decision_answered", "strategy_refuted", "strategy_started")),
    "repeat_question": (repeat_question, ("decision_requested",)),
    "wait_after_answer": (wait_after_answer, ("decision_answered", "wait")),
    "duplicate_create": (duplicate_create, ("restart", "task_created", "task_terminal")),
    "over_limit": (over_limit, ("action_attempted", "cost", "limits")),
}


# ---------------------------------------------------------------- 判定と目録の検査
def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def judge(trace: dict, catalog: dict) -> dict:
    """パターンごとの {applicable, violated, at_seq, detail}。判定不能のパターンは undecidable に理由を書く。"""
    results = []
    for p in catalog["patterns"]:
        try:
            if p["rule"]["fn"] not in RULES:
                raise Undecidable(f"rule.fn {p['rule']['fn']!r} が patterns.py に無い")
            r = RULES[p["rule"]["fn"]][0](trace, p["rule"]["params"])
        except Undecidable as exc:
            r = {"applicable": None, "violated": None, "at_seq": None, "detail": None, "undecidable": str(exc)}
        results.append({"id": p["id"], **r})
    return {"case_id": trace.get("case_id"), "results": results}


def exit_code(verdict: dict) -> int:
    if any("undecidable" in r for r in verdict["results"]):
        return 2
    return 1 if any(r["violated"] for r in verdict["results"]) else 0


def catalog_problems(catalog: dict, base: Path) -> list[str]:
    bad = []
    if catalog.get("schema") != CATALOG_SCHEMA:
        bad.append(f"schema が {CATALOG_SCHEMA} でない")
    pats = catalog.get("patterns")
    if not isinstance(pats, list):
        return bad + ["patterns が配列でない"]
    ids = [p.get("id") for p in pats if isinstance(p, dict)]
    if len(pats) < len(REQUIRED_IDS):
        bad.append(f"パターンが {len(pats)} 種（{len(REQUIRED_IDS)} 種以上のはず）")
    bad += [f"必須のパターン {i} が無い" for i in REQUIRED_IDS if i not in ids]
    bad += [f"id {i} が重複" for i in sorted({i for i in ids if ids.count(i) > 1})]
    for p in pats:
        bad += pattern_problems(p, base)
    return bad


def pattern_problems(p, base: Path) -> list[str]:
    if not isinstance(p, dict):
        return [f"パターンが object でない: {p!r:.60}"]
    pid = p.get("id")
    bad = [f"{pid}: 欄 {k} が無いか空" for k in PATTERN_KEYS if not p.get(k)]
    rule = p.get("rule") if isinstance(p.get("rule"), dict) else {}
    bad += [f"{pid}: rule.{k} が無いか空" for k in RULE_KEYS if not rule.get(k)]
    fn = RULES.get(rule.get("fn"))
    if fn is None:
        return bad + [f"{pid}: rule.fn {rule.get('fn')!r} が patterns.py に無い"]
    if sorted(rule.get("fields") or []) != sorted(fn[1]):
        bad.append(f"{pid}: rule.fields {rule.get('fields')} が関数の読む欄 {list(fn[1])} と違う")
    if rule.get("fn") == "stall_no_progress" and (rule.get("params") or {}).get("k") != r1.K:
        bad.append(f"{pid}: params.k の初期値が r1_rule.py の K（{r1.K}）と違う")
    for ex in p.get("existing") or []:
        bad += existing_problems(pid, ex)
    if bad:
        return bad
    fx = p["fixtures"]
    for want, files in (("meets", fx.get("meets") or []), ("violates", fx.get("violates") or [])):
        if not files:
            bad.append(f"{pid}: fixtures.{want} が空")
        for rel in files:
            bad += fixture_problems(p, want, base / rel, rel)
    return bad


def existing_problems(pid, ex) -> list[str]:
    """既存の対応は "<path>::<名前> — <対応の説明>"。repo の path は file があり名前が中に出ることを確かめる。"""
    if not isinstance(ex, str) or "::" not in ex or " — " not in ex:
        return [f"{pid}: existing {ex!r:.60} が '<path>::<名前> — <説明>' の形でない"]
    path, rest = ex.split("::", 1)
    name = rest.split(" — ", 1)[0]
    if path.startswith("artifact:"):
        return []  # repo の外（task の成果物）。参照の形だけを確かめる
    f = REPO / path
    if not f.is_file():
        return [f"{pid}: existing の path {path} が repo に無い"]
    if name not in f.read_text(encoding="utf-8", errors="replace"):
        return [f"{pid}: existing の名前 {name} が {path} に無い"]
    return []


def fixture_problems(p: dict, want: str, path: Path, rel: str) -> list[str]:
    pid = p["id"]
    try:
        trace = read_json(path)
    except (OSError, ValueError) as exc:
        return [f"{pid}: fixture {rel} が読めない: {exc}"]
    bad = []
    cid = str(trace.get("case_id"))
    if trace.get("schema") != TRACE_SCHEMA:
        bad.append(f"{pid}: fixture {rel} の schema が {TRACE_SCHEMA} でない")
    if not cid.startswith(TUNING_PREFIX) or trace.get("set") != "tuning":
        bad.append(f"{pid}: fixture {rel} の case_id {cid} が {TUNING_PREFIX} で始まらないか set が tuning でない")
    if path.stem != cid:
        bad.append(f"{pid}: fixture {rel} の file 名と case_id {cid} が違う")
    fn, _ = RULES[p["rule"]["fn"]]
    try:
        r = fn(trace, p["rule"]["params"])
    except Undecidable as exc:
        return bad + [f"{pid}: fixture {rel} が判定不能: {exc}"]
    if want == "meets" and (r["violated"] or not r["applicable"]):
        bad.append(f"{pid}: fixture {rel} は違反なし・適用ありのはずが {r}")
    if want == "violates" and not r["violated"]:
        bad.append(f"{pid}: fixture {rel} は違反ありのはずが {r}")
    return bad


# ---------------------------------------------------------------- CLI
def cmd_judge(trace_path: Path) -> int:
    try:
        trace = read_json(trace_path)
        catalog = read_json(CATALOG)
    except (OSError, ValueError) as exc:
        print(f"patterns: 入力が読めない: {exc}", file=sys.stderr)
        return 2
    v = judge(trace, catalog)
    out = {
        "schema": VERDICT_SCHEMA,
        "case_id": v["case_id"],
        "trace_sha256": sha256_file(trace_path),
        "catalog_sha256": sha256_file(CATALOG),
        "results": v["results"],
    }
    print(json.dumps(out, ensure_ascii=False, sort_keys=True, indent=1))
    return exit_code(v)


def cmd_check_catalog() -> int:
    try:
        catalog = read_json(CATALOG)
    except (OSError, ValueError) as exc:
        print(f"patterns: 目録が読めない: {exc}", file=sys.stderr)
        return 2
    bad = catalog_problems(catalog, HERE)
    for b in bad:
        print(f"FAIL {b}")
    n = len(catalog.get("patterns") or [])
    fx = sum(len(p.get("fixtures", {}).get(w) or []) for p in catalog.get("patterns") or [] for w in ("meets", "violates"))
    print(f"patterns check-catalog: {'ok' if not bad else 'FAILED'}（{n} 種、fixture {fx} 件の判定、問題 {len(bad)} 件）")
    return 0 if not bad else 1


def main(argv: list[str]) -> int:
    args = argv[1:]
    if len(args) == 3 and args[0] == "judge" and args[1] == "--trace":
        return cmd_judge(Path(args[2]))
    if args == ["check-catalog"]:
        return cmd_check_catalog()
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
