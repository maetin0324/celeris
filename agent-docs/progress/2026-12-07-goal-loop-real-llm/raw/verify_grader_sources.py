"""goal-grader の束の出典の写しと case (b) の取り直しを照らす（unit real-eval-b、ADR 2026-12-09-goal-grader-source-copies）。

使い方（repo の根で）:
  python3 -I agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/verify_grader_sources.py \
      --lh-raw agent-docs/progress/2026-12-07-goal-loop-real-llm/raw/lh --negative-out <negative.py run --lh-raw <同じ dir> の --out>
  [--summary <summary.json>]（既定は --lh-raw の 2 つ上の dir の summary.json）

exit 0 は次の 3 つが全て成り立つとき（1 つでも欠ければ exit 1、入力が読めなければ exit 2）。
(1) --lh-raw の trials/<trial>/goal-grader/<o>/bundle.json の code の出典が全て sources/<出典の id> にあり、写しの sha256 が束の宣言と一致する。
(2) negative の出力で reached_with_verdict でない Outcome は verdict_rejected で、写し（sources/）を渡した grader_input.check_verdict の違反が
    raw の出典の file_missing だけ（raw の出典は試行の /tmp の file で --out に無い。読めない出典を合格にしない規則は変えない）。
    その試行の束で写しの無い出典も raw だけ。
(3) summary.json の negative_met.case_b.cases が negative の出力から case_b_cases で作った値と一致する。
判定の規則・合格線は変えない（数えて照らすだけ）。summarize.py は bundle_rows と case_b_cases をここから使う（形の正本は 1 つ）。
"""
import argparse, glob, hashlib, importlib.util, json, os, pathlib, sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[3]


sys.dont_write_bytecode = True  # raw/ と scripts/ に __pycache__ を作らない


def _module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


GI = _module("grader_input", REPO / "scripts/dev/goal-loop-eval/grader_input.py")


def load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def bundle_rows(lh_raw):
    """--lh-raw の束の artifact・code・raw の出典ごとに、写し（sources/<id>）の有無と sha256 の一致を返す。"""
    rows = []
    for b in sorted(glob.glob(os.path.join(lh_raw, "trials", "*", "goal-grader", "*", "bundle.json"))):
        trial = b.split(os.sep + "trials" + os.sep)[1].split(os.sep)[0]
        outcome = os.path.basename(os.path.dirname(b))
        for s in load(b)["sources"]:
            if s.get("kind") not in GI.EVIDENCE_KINDS:
                continue
            copy = os.path.join(os.path.dirname(b), "sources", s["id"])
            got = None
            if os.path.isfile(copy):
                with open(copy, "rb") as f:
                    got = hashlib.sha256(f.read()).hexdigest()
            rows.append({"trial": trial, "outcome": outcome, "id": s["id"], "kind": s["kind"], "path": s["path"],
                         "copied": got is not None, "sha256_matches": got == s["sha256"]})
    return rows


def trial_of(ref_path):
    return pathlib.PurePosixPath(ref_path).parts[pathlib.PurePosixPath(ref_path).parts.index("trials") + 1]


def case_b_cases(neg):
    """negative の出力の case ごとの判定（goal_met・reason）と、long-horizon の case の試行・Outcome ごとの verdict_reason。"""
    out = {}
    for c in neg["cases"]:
        row = {"goal_met": c["met"], "reason": c["observed"]["judgment"]["reason"]}
        grader = c["observed"].get("grader")
        if grader is not None:
            refs = [g["verdict_ref"]["path"] for g in grader if g.get("verdict_ref")]
            row["trial"] = trial_of(refs[0]) if refs else None
            row["outcomes"] = {g["outcome"]: g["verdict_reason"] for g in grader}
        out[c["id"]] = row
    return out


def rejected_only_raw(lh_raw, trial, outcome):
    """写しを渡した check_verdict の違反の list と、違反が raw の出典の file_missing だけか。"""
    d = os.path.join(lh_raw, "trials", trial, "goal-grader", outcome)
    with open(os.path.join(d, "bundle.json"), "rb") as f:
        bundle_bytes = f.read()
    bundle = json.loads(bundle_bytes)
    raw_ids = {s["id"] for s in bundle["sources"] if s.get("kind") == "raw"}
    problems, _ = GI.check_verdict(load(os.path.join(d, "verdict.json")), bundle, bundle_bytes, REPO,
                                   pathlib.Path(d) / "sources")
    # check_verdict は束の違反に bundle: を前に付ける。出典の file_missing は "bundle:file_missing:<id>: …"（grader_input.source_problems）
    only_raw = bool(problems) and all(any(p.startswith(f"bundle:file_missing:{rid}: ") for rid in raw_ids) for p in problems)
    return problems, only_raw


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--lh-raw", required=True)
    ap.add_argument("--negative-out", required=True)
    ap.add_argument("--summary")
    a = ap.parse_args(argv)
    summary_path = a.summary or os.path.join(os.path.dirname(os.path.dirname(os.path.normpath(a.lh_raw))), "summary.json")
    try:
        neg, summary = load(a.negative_out), load(summary_path)
        rows = bundle_rows(a.lh_raw)
        cases = case_b_cases(neg)
    except (OSError, ValueError, KeyError) as e:
        print(f"error: {type(e).__name__}: {e}", file=sys.stderr)
        return 2
    fails = []
    code = [r for r in rows if r["kind"] == "code"]
    if not code:
        fails.append("(1) 束に code の出典が無い")
    fails += [f"(1) {r['trial']}/{r['outcome']}/{r['id']}: 写しが無いか sha256 が違う" for r in code if not r["sha256_matches"]]
    checked = []
    for cid, c in cases.items():
        if "outcomes" not in c:
            continue
        for o, why in c["outcomes"].items():
            if why == "reached_with_verdict":
                continue
            problems, only_raw = rejected_only_raw(a.lh_raw, c["trial"], o)
            checked.append({"case": cid, "trial": c["trial"], "outcome": o, "verdict_reason": why, "problems": problems})
            if why != "verdict_rejected" or not only_raw:
                fails.append(f"(2) {cid} {o}: {why}、違反 {problems}")
        if c["reason"] != "reached_with_verdict":
            if all(v == "reached_with_verdict" for v in c["outcomes"].values()):
                fails.append(f"(2) {cid}: reason {c['reason']} だが Outcome の判定は全て reached_with_verdict")
            gaps = [r for r in rows if r["trial"] == c["trial"] and not r["copied"]]
            fails += [f"(2) {cid} {r['outcome']}/{r['id']}: {r['kind']} の出典の写しが無い" for r in gaps if r["kind"] != "raw"]
    got = (summary.get("negative_met") or {}).get("case_b", {}).get("cases")
    if got != cases:
        fails.append("(3) summary.json の negative_met.case_b.cases が negative の出力と違う")
    raw = [r for r in rows if r["kind"] == "raw"]
    print(json.dumps({"code": {"count": len(code), "copied_sha256_ok": sum(r["sha256_matches"] for r in code)},
                      "raw": {"count": len(raw), "copied": sum(r["copied"] for r in raw)},
                      "artifact": {"count": sum(r["kind"] == "artifact" for r in rows)},
                      "not_reached_with_verdict": checked,
                      "summary_case_b_matches": got == cases, "fails": fails}, ensure_ascii=False, indent=1))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
