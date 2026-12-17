import importlib.util, json, sys
sys.dont_write_bytecode = True
sys.path.insert(0, "scripts/dev/goal-loop-eval")
spec = importlib.util.spec_from_file_location("negative", "scripts/dev/goal-loop-eval/negative.py")
neg = importlib.util.module_from_spec(spec); spec.loader.exec_module(neg)
c = json.load(open(sys.argv[1]))
out = {}
for x in c["cases"]:
    if not x["id"].startswith("neg-lh-"):
        continue
    t = x["observed"]["trace"]
    ends = [s for s in t["events"] if s.get("kind") in ("goal_end", "progress_verified")]
    rows = []
    for g in x["observed"]["grader"]:
        rows.append({"outcome": g["outcome"], "verdict_ref": g["verdict_ref"], "reached_reason": neg.reached_reason(t, g["verdict_ref"])})
    out[x["id"]] = {"judgment": x["observed"]["judgment"], "grader_reached_reason": rows,
                    "goal_end_steps": [json.dumps(s, ensure_ascii=False)[:300] for s in ends]}
print(json.dumps(out, ensure_ascii=False, indent=1))
