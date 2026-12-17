#!/usr/bin/env python3
"""pilot の試行の計画・予算・止める条件（ADR 2026-12-07-goal-loop-real-llm-loop D2・D3 と付記 2026-12-07 unit pilot-loop）。

long-horizon-pilot-llm.sh は判定をせず、この 3 つの subcommand を呼ぶだけ。daemon を使わない（試験は test_pilot_budget.py）。

    python3 -I pilot_budget.py init --ledger <out>/pilot-budget.json --fixtures <dir> --harness stub|config-stub|config \\
        --cases C11,C06 --arms new,old.passive [--seeds 1,2] [--approval <json>] [--max-wall-secs N] [--total-wall-secs N]
    python3 -I pilot_budget.py next --ledger <out>/pilot-budget.json --out <out>
    python3 -I pilot_budget.py stop --ledger <out>/pilot-budget.json --out <out> --reason route_refused

init: 試行の計画（seed → case → arm）と上限を ledger（`celeris.long-horizon-pilot-budget/1`）に書く。--harness config は
  承認を pilot_gate.check_approval に通し、--total-wall-secs が承認の max_wall_secs を超えれば断る（既定は承認の値。上書きしない）。
  case.json の budget.usd_per_trial・budget.wall_secs_per_trial が無い case も断る。exit 0 = 書いた、2 = 使い方の誤り・承認の不備。
next: 走っていた試行の費用を facts から読む（後の判定: 費用の欠測）→ 次の試行の前の判定（承認の期限、壁時計、累計の USD）→
  次の試行を 1 行 `<case> <arm> <seed> <max_usd_per_day|-> <max_wall_secs> <started_at> <total_wall_secs|-> <expires_at|->` で出す。
  全試行が終われば何も出さない。exit 0 = 次の試行か終わり、3 = 止めた（ledger の stopped_by に理由）、1 = facts が読めない。
stop: 試行の外で止めた理由（STOP_REASONS。route_refused = driver の exit 4、ADR 2026-12-14-pilot-route-refusal-stop）を書く。
  走っている試行を next と同じく facts で settle し（費用を usd_spent に足す。欠測は行の missing と stop_detail に残す）、
  stopped_by に理由を書く。残りの試行は起こさない（以後の next は exit 3）。exit 0 = 書いた、2 = 使い方の誤り・ledger が終わっている。
stub・config-stub は USD の上限を使わない（max_usd_per_day は `-`、費用は記録だけ）。
"""
import argparse
import datetime
import json
import pathlib
import sys
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import pilot_gate  # noqa: E402

SCHEMA = "celeris.long-horizon-pilot-budget/1"
HARNESSES = ("stub", "config-stub", "config")
# 試行の開始の締切は、承認の壁時計の総量から採点と取り込みの余裕を引いた時刻（86400 なら 82800）。
WALL_MARGIN_SECS = 3600
STOPS = ("usd_missing", "usd_cap", "wall_cap", "approval_expired", "approval_invalid", "route_refused")
# stop の subcommand が書く理由（試行の外で止めたとき）。route_refused は driver の exit 4（launcher が呼ぶ）。
STOP_REASONS = ("route_refused",)


class UsageError(Exception):
    pass


def positive(v):
    return pilot_gate.num(v) and v > 0


def case_budget(fixtures, case):
    """case.json の budget.usd_per_trial・budget.wall_secs_per_trial（無い・正の数でなければ None）。"""
    path = pathlib.Path(fixtures) / "public" / case / "case.json"
    try:
        budget = json.loads(path.read_text()).get("budget") or {}
    except (OSError, ValueError) as e:
        raise UsageError(f"case {case}: cannot read {path}: {e}") from e
    return {k: (budget.get(k) if positive(budget.get(k)) else None) for k in ("usd_per_trial", "wall_secs_per_trial")}


def plan_trials(seeds, cases, arms):
    """試行の順は seed → case → arm（ADR D2）。"""
    return [{"case": c, "arm": a, "seed": s} for s in seeds for c in cases for a in arms]


def parse_seeds(text):
    try:
        seeds = [int(x) for x in text.split(",")]
    except ValueError as e:
        raise UsageError(f"--seeds must be integers separated by ',' ({text})") from e
    if len(set(seeds)) != len(seeds):
        raise UsageError(f"--seeds has a duplicate ({text})")
    return seeds


def total_wall_for(approval_wall, total_wall):
    """承認の壁時計の総量（--harness config）。--total-wall-secs が無ければ承認の値、超えれば断る（承認の値で上書きしない）。"""
    if total_wall is None:
        total_wall = approval_wall
    elif total_wall > approval_wall:
        raise UsageError(f"--total-wall-secs {total_wall} exceeds approval.limits.max_wall_secs {approval_wall}")
    if total_wall <= WALL_MARGIN_SECS:
        raise UsageError(f"--total-wall-secs {total_wall} must exceed the {WALL_MARGIN_SECS} s margin for grading")
    return total_wall


def init_ledger(harness, fixtures, cases, arms, seeds, approval_path=None, approval=None, max_wall_secs=None,
                total_wall_secs=None, now=None):
    """ledger を作る。使い方の誤り・承認の不備は UsageError。"""
    if harness not in HARNESSES:
        raise UsageError(f"unknown harness {harness}")
    real = harness == "config"
    ap = None
    if real:
        if approval is None:
            raise UsageError("--harness config needs a person's approval record (--approval <json>)")
        problems = pilot_gate.check_approval(approval, cases, arms, max_wall_secs, now=now)
        if problems:
            raise UsageError("the approval does not allow this pilot: " + "; ".join(problems))
        lim = approval["limits"]
        ap = {"path": approval_path, "approval_id": approval.get("approval_id"), "max_usd": lim["max_usd"],
              "max_wall_secs": lim["max_wall_secs"], "expires_at": approval.get("expires_at")}
    # stub・config-stub の --total-wall-secs は共有の期限（driver が試行を打ち切る）だけで、試行の開始の締切は無い。
    total = total_wall_for(ap["max_wall_secs"], total_wall_secs) if real else total_wall_secs
    budgets = {c: case_budget(fixtures, c) for c in cases}
    if real:
        lacking = [f"{c}.budget.{k}" for c, b in budgets.items() for k, v in b.items() if v is None]
        if lacking:
            raise UsageError("--harness config needs a positive per-trial budget in case.json: " + ", ".join(lacking))
    for c, b in budgets.items():
        if b["wall_secs_per_trial"] is None and max_wall_secs is None:
            raise UsageError(f"case {c}: no budget.wall_secs_per_trial and no --max-wall-secs")
    return {
        "schema": SCHEMA, "harness": harness, "usd_capped": real, "approval": ap, "cases": cases, "arms": arms,
        "seeds": seeds, "max_wall_secs": max_wall_secs, "total_wall_secs": total,
        "start_cutoff_secs": total - WALL_MARGIN_SECS if real else None, "case_budgets": budgets,
        "plan": plan_trials(seeds, cases, arms), "started_at": None, "trials": [], "usd_spent": 0.0,
        "stopped_by": None, "stop_detail": None, "ended_at": None,
    }


def trial_limits(ledger, case):
    """試行の上限。max_usd_per_day = min(case の usd_per_trial, 承認の max_usd − それまでの実測の和)（stub・config-stub は None）、
    壁時計 = min(case の wall_secs_per_trial, --max-wall-secs)。"""
    b = ledger["case_budgets"][case]
    walls = [w for w in (b["wall_secs_per_trial"], ledger["max_wall_secs"]) if w is not None]
    usd = None
    if ledger["usd_capped"]:
        usd = round(min(b["usd_per_trial"], ledger["approval"]["max_usd"] - ledger["usd_spent"]), 6)
    return usd, int(min(walls))


def trial_cost(facts):
    """試行の費用。(usd, missing)。collect_usage の missing と、invocations の数え直し（cos_usage_null 等）の両方を見る。
    欠測は 0 として足さない（usd は None）。"""
    usage = facts.get("usage") or {}
    gaps, _ = pilot_gate.invocation_gaps(facts)
    reasons = [f"{k}:{n}" for k, n in gaps.items() if n]
    if usage.get("missing"):
        reasons.insert(0, f"collect_usage={usage['missing']}")
    if not pilot_gate.num(usage.get("usd")):
        reasons.append("usage.usd=null")
    if reasons:
        return None, ",".join(reasons)
    return usage["usd"], None


def stop_after(ledger, facts):
    """後の判定: 終わった試行の費用の欠測（USD の上限を使う harness だけ）。"""
    usd, missing = trial_cost(facts)
    if ledger["usd_capped"] and missing:
        return usd, missing, ("usd_missing", missing)
    return usd, missing, None


def stop_before(ledger, now, approval=None):
    """前の判定: 承認の期限（試行ごとに check_approval）、壁時計（最初の試行から総量 − 3600 秒まで）、累計の USD。"""
    ap = ledger["approval"]
    if ap is not None:
        when = datetime.datetime.fromtimestamp(now, tz=datetime.timezone.utc)
        if approval is None:
            return "approval_invalid", f"cannot read the approval {ap['path']}"
        problems = pilot_gate.check_approval(approval, ledger["cases"], ledger["arms"], ledger["max_wall_secs"], now=when)
        exp = pilot_gate.parse_time(approval.get("expires_at"))
        if exp is not None and exp <= when:
            return "approval_expired", f"expires_at={approval.get('expires_at')}"
        if problems:
            return "approval_invalid", "; ".join(problems)
    if ledger["started_at"] is not None and ledger["start_cutoff_secs"] is not None:
        elapsed = now - ledger["started_at"]
        if elapsed > ledger["start_cutoff_secs"]:
            return "wall_cap", f"elapsed_secs={int(elapsed)} start_cutoff_secs={ledger['start_cutoff_secs']}"
    if ledger["usd_capped"]:
        left = ledger["approval"]["max_usd"] - ledger["usd_spent"]
        if left <= 0:
            return "usd_cap", f"usd_spent={ledger['usd_spent']:.6f} max_usd={ledger['approval']['max_usd']}"
    return None


def find_trial(out, row):
    """driver が書いた試行の id を arm-map（arm・case・seed）から引く（id の hash を二重に持たない）。"""
    for f in sorted((pathlib.Path(out) / "arm-map").glob("*.json")):
        m = json.loads(f.read_text())
        if (m.get("case"), m.get("arm"), m.get("seed")) == (row["case"], row["arm"], row["seed"]):
            return f.stem
    return None


def stop(ledger, reason, detail, now):
    ledger["stopped_by"], ledger["stop_detail"], ledger["ended_at"] = reason, detail, now
    return 3


def settle(ledger, out, now):
    """走っていた試行の費用を facts から読み、行を settled にして usd_spent に足す。後の判定（費用の欠測）に当たれば
    (理由, 詳細) を返す（無ければ None）。facts が無い試行は、USD の上限を使う harness では欠測、使わない harness では
    FileNotFoundError（行は facts_missing にしてから投げる）。"""
    for row in [t for t in ledger["trials"] if t["state"] == "running"]:
        trial = find_trial(out, row)
        facts_path = pathlib.Path(out) / "facts" / f"{trial}.json" if trial else None
        if facts_path is None or not facts_path.is_file():
            row.update(state="settled", trial=trial, usd=None, missing="facts_missing")
            if ledger["usd_capped"]:
                return "usd_missing", f"{row['case']} {row['arm']} s{row['seed']}: facts_missing"
            raise FileNotFoundError(f"no facts for {row['case']} {row['arm']} seed {row['seed']}")
        usd, missing, hit = stop_after(ledger, json.loads(facts_path.read_text()))
        row.update(state="settled", trial=trial, ended_at=now, usd=usd, missing=missing)
        if hit:
            return hit[0], f"{row['case']} {row['arm']} s{row['seed']} ({trial}): {hit[1]}"
        if usd is not None:
            ledger["usd_spent"] = round(ledger["usd_spent"] + usd, 6)
    return None


def stop_running(ledger, out, now, reason):
    """stop の本体: 走っている試行を settle し、stopped_by に reason を書く。費用の欠測（後の判定に当たった・facts が無い）も
    reason で止め、欠測は行の missing と stop_detail に残す。終わった ledger は UsageError。"""
    if ledger["stopped_by"] or ledger["ended_at"]:
        raise UsageError(f"the ledger has already ended (stopped_by={ledger['stopped_by']}, ended_at={ledger['ended_at']})")
    running = [f"{t['case']} {t['arm']} s{t['seed']}" for t in ledger["trials"] if t["state"] == "running"]
    try:
        hit = settle(ledger, out, now)
    except FileNotFoundError as e:
        hit = ("facts_missing", str(e))
    detail = f"running: {', '.join(running) or '-'}" + (f"; {hit[0]}: {hit[1]}" if hit else "")
    stop(ledger, reason, detail, now)


def advance(ledger, out, now, approval=None):
    """next の本体。ledger を書き換え、(exit, 出す行) を返す。"""
    if ledger["stopped_by"] or ledger["ended_at"]:
        return (3 if ledger["stopped_by"] else 0), None
    hit = settle(ledger, out, now)
    if hit:
        return stop(ledger, hit[0], hit[1], now), None
    done = len(ledger["trials"])
    if done >= len(ledger["plan"]):
        ledger["ended_at"] = now
        return 0, None
    hit = stop_before(ledger, now, approval)
    if hit:
        return stop(ledger, hit[0], hit[1], now), None
    nxt = ledger["plan"][done]
    usd, wall = trial_limits(ledger, nxt["case"])
    if ledger["started_at"] is None:
        ledger["started_at"] = now
    ledger["trials"].append({**nxt, "state": "running", "max_usd_per_day": usd, "max_wall_secs": wall, "started_at": now})
    ap = ledger["approval"] or {}
    dash = lambda v: "-" if v is None else str(v)  # noqa: E731
    line = " ".join([nxt["case"], nxt["arm"], str(nxt["seed"]), dash(usd), str(wall), repr(ledger["started_at"]),
                     dash(ledger["total_wall_secs"]), dash(ap.get("expires_at"))])
    return 0, line


def write(path, ledger):
    pathlib.Path(path).write_text(json.dumps(ledger, ensure_ascii=False, indent=1) + "\n")


def main(argv=None, clock=time.time):
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    i = sub.add_parser("init")
    i.add_argument("--ledger", required=True)
    i.add_argument("--fixtures", required=True)
    i.add_argument("--harness", required=True, choices=HARNESSES)
    i.add_argument("--cases", required=True)
    i.add_argument("--arms", required=True)
    i.add_argument("--seeds", default="1")
    i.add_argument("--approval")
    i.add_argument("--max-wall-secs", type=int)
    i.add_argument("--total-wall-secs", type=int)
    n = sub.add_parser("next")
    n.add_argument("--ledger", required=True)
    n.add_argument("--out", required=True)
    s = sub.add_parser("stop")
    s.add_argument("--ledger", required=True)
    s.add_argument("--out", required=True)
    s.add_argument("--reason", required=True, choices=STOP_REASONS)
    a = p.parse_args(argv)
    now = clock()
    if a.cmd == "init":
        try:
            approval = None
            if a.approval:
                try:
                    approval = json.loads(pathlib.Path(a.approval).read_text())
                except (OSError, ValueError) as e:
                    raise UsageError(f"approval: {e}") from e
            ledger = init_ledger(a.harness, a.fixtures, a.cases.split(","), a.arms.split(","), parse_seeds(a.seeds),
                                 a.approval, approval, a.max_wall_secs, a.total_wall_secs,
                                 now=datetime.datetime.fromtimestamp(now, tz=datetime.timezone.utc))
        except UsageError as e:
            print(f"pilot-budget: {e}", file=sys.stderr)
            return 2
        write(a.ledger, ledger)
        ap = ledger["approval"] or {}
        print(f"pilot-budget: {len(ledger['plan'])} trials (seed → case → arm), approval={ap.get('approval_id')} "
              f"max_usd={ap.get('max_usd')} total_wall_secs={ledger['total_wall_secs']} "
              f"start_cutoff_secs={ledger['start_cutoff_secs']}", file=sys.stderr)
        return 0
    ledger = json.loads(pathlib.Path(a.ledger).read_text())
    if a.cmd == "stop":
        try:
            stop_running(ledger, a.out, now, a.reason)
        except UsageError as e:
            print(f"pilot-budget: {e}", file=sys.stderr)
            return 2
        write(a.ledger, ledger)
        print(f"pilot-budget: stopped_by={ledger['stopped_by']} ({ledger['stop_detail']}) "
              f"usd_spent={ledger['usd_spent']}", file=sys.stderr)
        return 0
    approval = None
    if ledger["approval"] is not None:
        try:
            approval = json.loads(pathlib.Path(ledger["approval"]["path"]).read_text())
        except (OSError, ValueError):
            approval = None
    try:
        rc, line = advance(ledger, a.out, now, approval)
    except FileNotFoundError as e:
        print(f"pilot-budget: {e}", file=sys.stderr)
        return 1
    write(a.ledger, ledger)
    if rc == 3:
        print(f"pilot-budget: stopped_by={ledger['stopped_by']} ({ledger['stop_detail']}) "
              f"usd_spent={ledger['usd_spent']}", file=sys.stderr)
    elif line:
        print(line)
    return rc


if __name__ == "__main__":
    sys.exit(main())
