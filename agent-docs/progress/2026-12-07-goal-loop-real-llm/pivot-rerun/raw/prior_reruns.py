"""C11 の再試行の 1〜8 回目（今回は 9 回目）の費用と壁時計を、退避先の raw から prior-reruns.json に写す（unit pivot-eval）。

使い方（repo の根で）: python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-rerun/raw/prior_reruns.py <task の artifacts の dir>
runbook『上限と費用の累計』と同じ数え方: ledger（pilot-budget.json）の試行の usd を使い、usd が null の試行は facts の invocations の
cost_usd の既知の和を使う。費用の無い run・facts の無い試行は 0 として足さず、unknown に書く。退避先の file は読むだけで変えない。
"""
import glob, hashlib, json, os, sys

src = sys.argv[1]
dst = os.path.join(os.path.dirname(os.path.abspath(__file__)), "prior-reruns.json")


def sha(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


rows = []
for d in sorted(glob.glob(os.path.join(src, "real-llm-pivot-*")), key=lambda d: json.load(open(d + "/pilot-budget.json"))["started_at"]):
    b = json.load(open(d + "/pilot-budget.json"))
    trials = []
    for t in b["trials"]:
        row = {"case": t["case"], "arm": t["arm"], "seed": t["seed"], "ledger_usd": t.get("usd"), "known_usd": t.get("usd"),
               "wall_secs": round(t["ended_at"] - t["started_at"], 1) if t.get("ended_at") else None, "unknown": None}
        if t.get("usd") is None:
            p = f"{d}/facts/{t.get('trial')}.json"
            if os.path.isfile(p):
                costs = [(i["usage"] or {}).get("cost_usd") for i in json.load(open(p))["invocations"]]
                row["known_usd"] = round(sum(c for c in costs if c is not None), 6)
                row["facts_sha256"] = sha(p)
                missing = sum(c is None for c in costs)
                row["unknown"] = f"費用の無い run {missing} 件" if missing else None
            else:
                row["unknown"] = "facts が無く、試行の費用の記録が無い"
        trials.append(row)
    rows.append({"dir": os.path.basename(d), "pilot_budget_sha256": sha(d + "/pilot-budget.json"), "usd_spent": b["usd_spent"],
                 "stopped_by": b["stopped_by"], "known_usd": round(sum(t["known_usd"] or 0 for t in trials), 6), "trials": trials})
out = {"source_dir": src, "rule": "試行の usd、null なら facts の invocations の cost_usd の既知の和。欠測は 0 として足さず unknown に書く",
       "reruns": rows, "known_usd": round(sum(r["known_usd"] for r in rows), 6),
       "wall_secs_known": round(sum(t["wall_secs"] or 0 for r in rows for t in r["trials"]), 1),
       "unknown": [f"{r['dir']} の {t['case']} {t['arm']} s{t['seed']}: {t['unknown']}" for r in rows for t in r["trials"] if t["unknown"]]}
with open(dst, "w", encoding="utf-8") as f:
    json.dump(out, f, ensure_ascii=False, indent=1)
    f.write("\n")
print("ok", len(rows), out["known_usd"], out["wall_secs_known"], len(out["unknown"]))
