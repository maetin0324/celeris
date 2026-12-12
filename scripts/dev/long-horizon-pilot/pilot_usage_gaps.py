#!/usr/bin/env python3
"""試行の後の一時 DB から、usage の無い終わった案件の run の行を読む（driver の op usage_null_runs の読み手。ADR
2026-12-07-goal-loop-real-llm-loop の付記 2026-12-12（pivot-fix5）D3）。欄と読む表・列は driver.py の module の docstring の表。

driver.py の本体の行は repo health の size.responsibility-growth の閾値（2000 行）の手前にあるので、読み手をこの module に置く。
欠測の数え方（driver.collect_usage の run_usage_null・cos_usage_null・usd_missing）はここで変えない。
"""
import pilot_drain


def usage_null_runs(conn, pid, exclude_tasks=()):
    """usage の無い終わった案件の run を古い順に task の run、chat の run で返す（conn は読み取り専用）。範囲は driver の
    collect_usage・runs_started_after と同じ（案件の task の runs と案件の CoS thread の chat_runs。`exclude_tasks`（setup の task）を除く）。

    写す行: task の run は `finished_at` があり `usage_json` が NULL の行。chat の run は `started_at`・`finished_at` があり `usage_json` が
    NULL で、起動前に確かに終わった行（pilot_drain の not_launched）でない行（collect_usage が cos_usage_null に数える行）。
    終わっていない run は drain の timed_out が書くので写さない。"""
    out = []
    for r in pilot_drain.read_task_runs(conn, pid, exclude_tasks):
        if not r["finished_at"] or r["usage_json"]:
            continue
        ev = conn.execute("SELECT json_extract(json, '$.outcome') FROM events WHERE task_id = ? "
                          "AND json_extract(json, '$.type') = 'worker_finished' AND json_extract(json, '$.run_id') = ? "
                          "ORDER BY id DESC LIMIT 1", (r["task_id"], r["run_id"])).fetchone()
        out.append({"kind": "task", "run_id": r["run_id"], "role": r["role"] or "worker", "status": r["status"],
                    "outcome": ev[0] if ev else None, "started_at": r["started_at"], "finished_at": r["finished_at"]})
    for r in pilot_drain.read_chat_runs(conn, pid):
        if (not r["started_at"] or not r["finished_at"] or r["usage_json"]
                or pilot_drain.launch_state(r) == pilot_drain.NOT_LAUNCHED):
            continue
        out.append({"kind": "chat", "run_id": r["run_id"], "role": "cos", "status": r["state"], "outcome": r["reason"],
                    "started_at": r["started_at"], "finished_at": r["finished_at"]})
    return out
