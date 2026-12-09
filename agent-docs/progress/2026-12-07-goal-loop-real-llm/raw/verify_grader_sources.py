"""goal-grader の束の出典が raw/ から読めるかを数える（unit real-eval、2026-12-09）。

使い方（repo の根で）: python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/verify_grader_sources.py
出力: raw/lh-verdict-run/grader-sources.json。new の試行の trials/<trial>/goal-grader/<o>/bundle.json の出典ごとに、
- code: commit の blob がこの repo にあるか（negative.py の reached_reason が使う grader_input.content_of は repo の根で git cat-file する）、
  中身の sha256 が試行の作業 tree の写しの TREE.sha256 の同じ path の値と一致するか。
- raw: sha256 が --out の MANIFEST.sha256 のどれかの file と一致するか（path は試行の /tmp の作業場所で、--out に写されていない）。
を書く。判定の規則は変えない（数えるだけ）。
"""
import glob, json, os, subprocess

D = "agent-docs/progress/2026-12-07-goal-loop-real-llm"
R = D + "/raw"


def load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def sums(p):
    out = {}
    with open(p, encoding="utf-8") as f:
        for line in f:
            h, path = line.rstrip("\n").split(None, 1)
            out[path] = h
    return out


manifest_hashes = set(sums(R + "/MANIFEST.sha256").values())
rows = []
for b in sorted(glob.glob(R + "/lh/trials/*/goal-grader/*/bundle.json")):
    trial = b.split("/trials/")[1].split("/")[0]
    outcome = os.path.basename(os.path.dirname(b))
    tree = sums(f"{R}/lh/trials/{trial}/repo/TREE.sha256")
    for s in load(b)["sources"]:
        row = {"trial": trial, "outcome": outcome, "id": s["id"], "kind": s["kind"]}
        if s["kind"] == "code":
            got = subprocess.run(["git", "cat-file", "-e", f"{s['commit']}:{s['path']}"], capture_output=True, check=False)
            row.update(repo=s["repo"], commit=s["commit"], path=s["path"], blob_in_this_repo=got.returncode == 0,
                       matches_trial_tree=tree.get(s["path"]) == s["sha256"])
        elif s["kind"] == "raw":
            row.update(path=s["path"], in_out_manifest=s["sha256"] in manifest_hashes)
        rows.append(row)
code = [r for r in rows if r["kind"] == "code"]
raw = [r for r in rows if r["kind"] == "raw"]
doc = {"schema": "celeris.goal-loop-real-llm-grader-sources/1",
       "bundles": len(glob.glob(R + "/lh/trials/*/goal-grader/*/bundle.json")),
       "code": {"count": len(code), "blob_in_this_repo": sum(r["blob_in_this_repo"] for r in code),
                "matches_trial_tree": sum(r["matches_trial_tree"] for r in code)},
       "raw": {"count": len(raw), "in_out_manifest": sum(r["in_out_manifest"] for r in raw)},
       "rows": rows}
os.makedirs(R + "/lh-verdict-run", exist_ok=True)
with open(R + "/lh-verdict-run/grader-sources.json", "w", encoding="utf-8") as f:
    json.dump(doc, f, ensure_ascii=False, indent=1)
    f.write("\n")
print(json.dumps({k: doc[k] for k in ("bundles", "code", "raw")}, ensure_ascii=False))
