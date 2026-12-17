"""試行の終わりの記録（driver の op open_decisions_at_end・open_waits_at_end の中身）。

driver.py の Trial.note_open_at_end が、試行の終わり（finish の op end の前と、例外で main を抜けるときの trial.stop() の前）に
ここの 2 つの関数を 1 回ずつ呼ぶ。例外で main を抜けた試行では、save_ops_at_exit がその後に ops の全文を raw の
<out>/ops/<case>-<arm>-s<seed>.at-exit.json に書く（collect の <out>/ops/<trial>.json は collect が最後まで走ったときだけ書かれる）。
- open_decisions: 案件の open の決定の行の写し（一時 DB。進捗 2026-12-07-goal-loop-real-llm/pivot-fix7/driver-end.md）。
- open_waits: 案件の終端でない task の待ちと開いている受信箱の件の写し（試行の daemon の API。ADR
  2026-12-07-goal-loop-real-llm-loop の付記 2026-12-16（pivot-fix8）D5）。待ちの正本は daemon（task_core::wait の DB の待ちと
  dispatcher の memory の待ち。API の TaskDetail.waits）、受信箱は GET /api/v1/inbox/items の派生の一覧で、ここは API の値を
  そのまま写す。待ちの理由・受信箱の件を一時 DB から組み立てない。
どちらも読めなければ値を null にし、error に理由を書く（試行の end と main の後始末を止めない）。
"""
import json
import pathlib
import sqlite3
import urllib.parse

# 案件の終端でない task の status（task_core::Status の is_terminal でないもの）。
OPEN_STATUSES = ("draft", "ready", "running", "blocked", "reviewing")
# 返した理由の前の区切り（task_core::decision::returned_outcome の「<RETURNED_PREFIX>。理由: <理由>」）。
REASON_SEP = "。理由: "
# retry の上限で返した run の問い（task_dispatch::execution_scheduler::returned_cap_question の「…書き手に返した run が task の
# retry の上限…返した理由: <理由>。書き手は出す前に…」。run の outcome_text は接頭辞 question: を除いた文）の印と理由の前後の区切り。
# この問いは返しの印 RETURNED_MARK を含まないが、その run も書き手に返した run で、理由はこの区切りの間にある。
CAP_MARK = "書き手に返した run が task の retry の上限"
CAP_REASON_SEP = "返した理由: "
CAP_REASON_END = "。書き手は出す前に"
DECISION_FIELDS = ("id", "key", "question", "needed_before", "task_id", "origin", "run_id")


def open_decisions(read_open):
    """案件の open の決定（read_open() が返す driver.project_decisions の行）の欄 DECISION_FIELDS。DB が読めなければ null と error。"""
    try:
        return {"decisions": [{k: d[k] for k in DECISION_FIELDS} for d in read_open()]}
    except sqlite3.Error as e:  # 開けない DB・decisions の表の無い DB
        return {"decisions": None, "error": str(e)}


def last_returned(runs, mark):
    """TaskDetail.runs のうち書き手に返した最後の run の run_id・理由・outcome_text。返した run が無ければ None。

    返した run は 2 つの形: outcome_text に返しの印 mark（task_core::decision::RETURNED_PREFIX の中の語）を持つ run（理由は印の後の
    REASON_SEP の後ろ）と、retry の上限の問いの run（CAP_MARK を持つ。理由は CAP_REASON_SEP と CAP_REASON_END の間）。理由の
    区切りが無ければ理由は null。"""
    for run in reversed(runs):
        text = run.get("outcome_text") or ""
        if mark in text:
            _, sep, reason = text[text.index(mark):].partition(REASON_SEP)
        elif CAP_MARK in text:
            _, sep, rest = text[text.index(CAP_MARK):].partition(CAP_REASON_SEP)
            reason, end, _ = rest.rpartition(CAP_REASON_END)
            sep = sep and end
        else:
            continue
        return {"run_id": run.get("run_id"), "reason": reason if sep else None, "outcome_text": text}
    return None


def open_tasks(api, pid, mark):
    """案件の終端でない task（GET /api/v1/tasks?project=…&status=… の全頁）ごとに、GET /api/v1/tasks/{id} の値を写した行。"""
    rows, cursor = [], ""
    while True:
        query = urllib.parse.urlencode({"project": pid, "status": ",".join(OPEN_STATUSES), "order": "created_desc",
                                        "limit": 500, **({"cursor": cursor} if cursor else {})})
        page = api("GET", f"/api/v1/tasks?{query}")
        for item in page["items"]:
            detail = api("GET", f"/api/v1/tasks/{item['id']}")
            task = detail["task"]
            rows.append({"id": task["id"], "title": task["title"], "status": task["status"], "attempts": task["attempts"],
                         "waits": detail["waits"], "latest_question": detail["latest_question"],
                         "last_returned": last_returned(detail["runs"], mark)})
        cursor = page.get("next_cursor")
        if not cursor:
            return rows


def open_waits(api, pid, mark):
    """op open_waits_at_end の欄: tasks（open_tasks）と inbox（GET /api/v1/inbox/items?project=<pid> の items のまま）。

    api は driver の Trial.api（試行の daemon の人の token）。どちらかが読めなければ（daemon が止まった・答えない・形が違う）その欄を
    null にし、error に「欄: 例外の型: 理由」を書く。例外の型を絞らないのは、この記録が試行の end・例外で抜ける main の後始末
    （daemon の停止）より前に走り、ここで投げると試行の本来の終わり方と daemon の停止を妨げるから。"""
    out, errors = {}, []
    for field, read in (("tasks", lambda: open_tasks(api, pid, mark)),
                        ("inbox", lambda: api("GET", "/api/v1/inbox/items?" + urllib.parse.urlencode({"project": pid}))["items"])):
        try:
            out[field] = read()
        except Exception as e:  # noqa: BLE001  理由は op の error に残す
            out[field] = None
            errors.append(f"{field}: {type(e).__name__}: {e}")
    if errors:
        out["error"] = "; ".join(errors)
    return out


def save_ops_at_exit(note_open_at_end, out, a, ops):
    """end か collect の前に例外（die の SystemExit を含む）で main を抜けた試行の記録。driver の main が daemon の停止・一時 DB の
    削除の前に呼ぶ。note_open_at_end（Trial.note_open_at_end。op open_decisions_at_end・open_waits_at_end を ops に足す）の後に、
    ops（Trial.ops）の全文を <out>/ops/<a.case>-<a.arm>-s<a.seed>.at-exit.json に書き、その path を返す。note_open_at_end が投げても
    書く。ここに書くのは、collect の <out>/ops/<trial>.json が collect の最後でしか書かれず、stdout の op の行は 200 字で切れ、driver の
    log のある launcher の作業 dir は launcher の終わりに消えるから（付記 2026-12-16（pivot-fix8）D5 の repair-2）。"""
    try:
        note_open_at_end()
    finally:
        path = pathlib.Path(out) / "ops" / f"{a.case}-{a.arm}-s{a.seed}.at-exit.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        rec = {"schema": "celeris.long-horizon-pilot-ops-at-exit/1", "case": a.case, "arm": a.arm, "seed": a.seed, "ops": ops}
        path.write_text(json.dumps(rec, ensure_ascii=False, indent=1) + "\n")
    return path
