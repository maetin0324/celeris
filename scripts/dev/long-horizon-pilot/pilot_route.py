"""pilot の試行の一時 daemon が task の run の route を出せなくなったら試行を止める（ADR 2026-12-14-pilot-route-refusal-stop）。

driver.py の wait_end が watch(trial) で RefusalWatch を作り、1 秒ごとに poll を呼ぶ。記録（dict）が返ったら op `route_refused`
に書き、finish("route_refused") で試行を終える（op end の end も route_refused）。driver の main は EXIT_ROUTE_REFUSED で返り、
launcher は残りの試行を起こさず pilot_budget.py stop --reason route_refused で ledger に止めた理由を書く。
試行の DB は読み取り専用で開く。daemon・DB に書かない。時計は注入できる（試験は test_pilot_route.py）。
走っている run の数（in_flight）は driver の old arm の quiet（wait_end）と RefusalWatch が同じ関数で読む。

daemon は route を選べなかった task の events に worker_progress を 1 行書く（run_id "routing"、msg
`route refused: <理由>; selection: <JSON>`。task-dispatch の dispatcher/route_select.rs record_route_selection と
dispatcher/dispatch_run.rs note_route_refusal。同じ task には route が通るまで 1 回だけ書く）。selection の `rejections`・
`harness_rejections[].rejections` の `reason` は task_core::llm_route::ExclusionReason の名（"AccountQuota" など）。

止める条件（D1）: route refused の行が枠待ちでない（除外理由に枠の理由が 1 つも無い）、その task が run を待つ status
（ready・reviewing）のまま、その後に worker_started が無い、案件に走っている run（in_flight。runs の finished_at が無い行・
起動済み（または起動前と言い切れない）で終わっていない CoS chat run。setup の task の run は数えない）が無い、の 4 つが
GRACE_SECS 続いたとき。枠の理由がある行は、走っている run が終われば枠が空くので待つ。
"""
import json
import pathlib
import sqlite3
import sys
import time
from datetime import datetime, timezone

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import pilot_drain  # noqa: E402

PREFIX = "route refused: "
SELECTION = "; selection: "
ACCOUNTS_PATH = "/api/v1/llm/accounts"
GRACE_SECS = 60.0
# driver と launcher の exit。既存の 0・1・2・3・130（人の SIGINT）と重ならない（ADR D3）。
EXIT_ROUTE_REFUSED = 4
# ExclusionReason::is_slot（task-core llm_route.rs）が真の理由。走っている run が終われば空く。
SLOT = frozenset({"SourceConcurrency", "AccountConcurrency", "CosRunLimit"})
# eval_trials.rs の eval_admit が quota_ok=false にする理由（枠切れ・cooldown・認証・CoS の予約）。
QUOTA = frozenset({"SourceQuota", "AccountQuota", "Cooldown", "AuthFailed", "CosReservation"})
# run を待つ task の status と、起こせなかった run の役割（ready の task の run は worker。計画の要る task では planner）。
WAITING = {"ready": "worker", "reviewing": "reviewer"}
ACCOUNT_KEYS = ("source_id", "account_id", "implicit", "in_use", "excluded_reason", "cooldown", "usage")


def parse_refusal(msg):
    """worker_progress の msg が route refused の行なら {reason, harness, exclusions, kind} を返す（違えば None）。

    kind: slot（除外理由に枠の理由がある。待つ）、quota（QUOTA の理由がある）、config（それ以外。候補が無い・宣言の不一致など）、
    unknown（selection が読めない。止める側に倒す）。exclusions は (source, model, reason) の重複を除いた並び。"""
    if not isinstance(msg, str) or not msg.startswith(PREFIX):
        return None
    reason, sep, selection = msg[len(PREFIX):].partition(SELECTION)
    try:
        sel = json.loads(selection) if sep else None
    except ValueError:
        sel = None
    if not isinstance(sel, dict):
        return {"reason": reason, "harness": None, "exclusions": [], "kind": "unknown"}
    rows = list(sel.get("rejections") or [])
    for h in sel.get("harness_rejections") or []:
        rows += h.get("rejections") or []
    exclusions = []
    for r in rows:
        x = {"source": r.get("source"), "model": r.get("model"), "reason": r.get("reason")}
        if x not in exclusions:
            exclusions.append(x)
    reasons = {x["reason"] for x in exclusions}
    kind = "slot" if reasons & SLOT else "quota" if reasons & QUOTA else "config"
    return {"reason": reason, "harness": sel.get("harness"), "exclusions": exclusions, "kind": kind}


def in_flight(conn, pid, exclude_tasks=()):
    """案件の走っている run の数 (CoS chat run, runs の行)。chat run は起動済み（または起動前と言い切れない）で終わっていない行
    （pilot_drain.in_flight）、runs は案件の task の finished_at の無い行。exclude_tasks（driver の setup の task）の run は数えない
    （driver の root_rows・collect_usage と同じ範囲）。"""
    chats = sum(1 for r in pilot_drain.read_chat_runs(conn, pid) if pilot_drain.in_flight(r))
    runs = sum(1 for r in conn.execute("SELECT r.task_id FROM runs r JOIN tasks t ON t.id = r.task_id "
                                       "WHERE t.project_id = ? AND r.finished_at IS NULL", (pid,)) if r[0] not in exclude_tasks)
    return chats, runs


def watch(trial):
    """driver の試行（Trial）の RefusalWatch。raw は <out>/ops/route-refused-<case>-<arm>-s<seed>.json、account は試行の daemon の
    API（人の token）、setup の task の run は走っている run に数えない。"""
    a = trial.a
    return RefusalWatch(trial.db, trial.pid, trial.out / "ops" / f"route-refused-{a.case}-{a.arm}-s{a.seed}.json",
                        lambda: trial.api("GET", ACCOUNTS_PATH), exclude_tasks=trial.setup_tasks)


def utc(epoch):
    return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ") if isinstance(epoch, (int, float)) else None


def quota_row(task_id, ev):
    """quota_estimated の event（task-core model/events.rs QuotaEstimated）の account と窓の前後（resets_at は UTC も添える）。"""
    windows = [{**{k: w.get(k) for k in ("window", "before", "after", "used_pct", "resets_at")},
                "resets_at_utc": utc(w.get("resets_at"))} for w in ev.get("windows") or []]
    return {"run_id": ev.get("run_id"), "task": task_id, "source": ev.get("source"), "account": ev.get("account"),
            "windows": windows}


class RefusalWatch:
    """試行の DB の events を追い、止める条件（D1）が揃ったら記録を返す。

    db: 試行の DB の path。pid: 案件の id。raw_path: 記録を止めた時に書く raw の file（後の手順が落ちても理由を残す。D2）。
    accounts: `GET /api/v1/llm/accounts` を呼んで JSON を返す callable（止める時に 1 回だけ呼ぶ）。
    exclude_tasks: 走っている run に数えない task（in_flight）。"""

    def __init__(self, db, pid, raw_path, accounts, grace_secs=GRACE_SECS, clock=None, exclude_tasks=()):
        self.db, self.pid, self.raw_path, self.accounts = db, pid, pathlib.Path(raw_path), accounts
        self.exclude_tasks = exclude_tasks
        self.grace, self.clock = grace_secs, clock or time.time  # 既定は構築の時の time.time（driver の時計と同じ）
        self.last_id = 0
        self.pending = {}  # task_id → route refused の行（event_id・ts・seen_at と parse_refusal の欄）
        self.quota = {}  # (source, account) → 最後の quota_estimated
        self.busy_at = None  # 走っている run を最後に見た時刻

    def poll(self):
        """新しい events を読み、止める条件が揃えば記録を raw_path に書いて返す（揃わなければ None）。"""
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        try:
            self.read_events(conn)
            due = self.due(conn)
        finally:
            conn.close()
        if due is None:
            return None
        record = self.record(*due)
        self.raw_path.parent.mkdir(parents=True, exist_ok=True)
        self.raw_path.write_text(json.dumps({"step": "route_refused", **record}, ensure_ascii=False, indent=1) + "\n")
        return record

    def read_events(self, conn):
        for e in conn.execute(
                "SELECT e.id, e.task_id, e.ts, e.json FROM events e JOIN tasks t ON t.id = e.task_id "
                "WHERE t.project_id = ? AND e.id > ? AND json_extract(e.json, '$.type') IN "
                "('worker_progress', 'worker_started', 'quota_estimated') ORDER BY e.id", (self.pid, self.last_id)):
            self.last_id = e["id"]
            ev = json.loads(e["json"])
            kind = ev.get("type")
            if kind == "worker_started":
                self.pending.pop(e["task_id"], None)  # route が通った
            elif kind == "quota_estimated":
                self.quota[(ev.get("source"), ev.get("account"))] = quota_row(e["task_id"], ev)
            else:
                refusal = parse_refusal(ev.get("msg"))
                if refusal is not None and refusal["kind"] != "slot":
                    self.pending[e["task_id"]] = {"event_id": e["id"], "ts": e["ts"], "seen_at": self.clock(), **refusal}
                elif refusal is not None:
                    self.pending.pop(e["task_id"], None)

    def due(self, conn):
        """止める条件が揃った最初の (task_id, 行, task の行)。run を待たなくなった task の行は捨てる。"""
        if not self.pending:
            return None
        now = self.clock()
        if any(in_flight(conn, self.pid, self.exclude_tasks)):
            self.busy_at = now
            return None
        for task_id, p in sorted(self.pending.items(), key=lambda kv: kv[1]["event_id"]):
            if now - max(p["seen_at"], self.busy_at or p["seen_at"]) < self.grace:
                continue
            task = conn.execute("SELECT status, json_extract(json, '$.title') AS title, "
                                "json_extract(json, '$.parent_id') AS parent_id FROM tasks WHERE id = ?", (task_id,)).fetchone()
            if task is None or task["status"] not in WAITING:
                del self.pending[task_id]
                continue
            return task_id, p, task
        return None

    def record(self, task_id, p, task):
        """op route_refused の欄（ADR D2）。account の状態は daemon の API から読み、読めなければ accounts_error に理由を書く。"""
        try:
            items = (self.accounts() or {}).get("items") or []
            accounts = [{k: a.get(k) for k in ACCOUNT_KEYS} for a in items]
            error = None
        except Exception as e:  # noqa: BLE001 — 読めないことも記録する（止める判定は変えない）
            accounts, error = [], f"{type(e).__name__}: {e}"
        return {"task": task_id, "title": task["title"], "root": task["parent_id"] is None,
                "task_status": task["status"], "role": WAITING[task["status"]],
                "refused_event_id": p["event_id"], "refused_ts": p["ts"], "reason": p["reason"],
                "harness": p["harness"], "kind": p["kind"], "exclusions": p["exclusions"],
                "grace_secs": self.grace, "waited_secs": round(self.clock() - p["seen_at"], 1),
                "accounts": accounts, "accounts_error": error, "quota_estimated": list(self.quota.values())}
