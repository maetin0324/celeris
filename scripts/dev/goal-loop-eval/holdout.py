#!/usr/bin/env python3
"""goal-loop の holdout の封と開封（ADR 2026-12-05-goal-loop-eval-harness D6）。

    python3 -I scripts/dev/goal-loop-eval/holdout.py seal --src <dir> --out-dir <絶対 path>   # 封をして manifest を書く（1 版に 1 回）
    python3 -I scripts/dev/goal-loop-eval/holdout.py verify                                   # manifest の bytes・sha256 と file の一致
    python3 -I scripts/dev/goal-loop-eval/holdout.py leak-check --root <dir>                  # canary が manifest の外の追跡 file に無いこと
    python3 -I scripts/dev/goal-loop-eval/holdout.py open --decision <decision.json> --out <dir>

全 sub command は `--manifest <file>`（既定は同じ dir の holdout-manifest.json）を前に置ける（試験用）。
exit: verify・open は合えば 0、合わない・読めない（決定の file が無いを含む）は 1。leak-check は漏れ 0 で 0、漏れがあれば 1、
git の一覧が取れなければ 2。seal は封をすれば 0、入力の問題は 1。

- seal の入力 `--src` は `cases/<case_id>.json`（D2 の trace、set holdout、case id は ho-）と `labels.json`
  （case id → {target, negative_met, patterns: {パターン id: 違反の有無}}）。他の file（raw・seed）はそのまま封に入れる。
  seal は全 trace を negative.py の check_trace に通し、label を negative.py の judge と patterns.py の judge に照らし、
  パターンごと 2 件以上・Outcome 未達の close 1 件以上を確かめ、調整用（fixtures/tuning/）と case id・events の sha256 が重ならないことを確かめる。
  canary は seal が作って各 trace に入れ、manifest にだけ書く。
- open の決定の JSON は task-core の DecisionRequest（DB の decisions.json 列・docs/protocol/decision.schema.json）の形。
  key・status answered・answer.option open・answer.by が人（task_core::is_human_principal と同じ規則）・問いに manifest の sha256・
  manifest の sha256 と file の一致を確かめ、どれかが欠ければ `--out` を作らない。
  展開の後、cases/<case_id>.json の各 trace に今の negative.py の judge と patterns.py の judge を当て、labels.json の
  negative_met・patterns と違う case を `<--out>/label-drift.json`（celeris.goal-loop-holdout-drift/1）に書く（ADR 付記 2026-12-06 (5)）。
  差分があっても open は 0（差分は評価の task が報告する）。labels.json が無い・読めなければ 1（展開した中身は残る）。
LLM・network は使わない。本番 DB は読まない（DB の写しは封の外の生成器が mode=ro で作る）。
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import secrets
import subprocess
import sys
import tarfile
from datetime import datetime, timezone
from pathlib import Path

sys.dont_write_bytecode = True  # repo に __pycache__ を作らない

import importlib.util  # noqa: E402

HERE = Path(__file__).resolve().parent
MANIFEST = HERE / "holdout-manifest.json"
TUNING = HERE / "fixtures" / "tuning"
MANIFEST_KEYS = ("path", "bytes", "sha256", "cases", "canary", "sealed_at")
TAR_NAME = "goal-loop-holdout-v1.tar"
INDEX_SCHEMA = "celeris.goal-loop-holdout/1"
DRIFT_SCHEMA = "celeris.goal-loop-holdout-drift/1"
DRIFT_FILE = "label-drift.json"
OPEN_KEY = "goal-loop-holdout-open"
OPEN_OPTION = "open"
CASE_PREFIX = "ho-"
CLOSE_TARGET = "close-unmet"
MIN_PER_PATTERN = 2
SHA256 = re.compile(r"^[0-9a-f]{64}$")
RFC3339 = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$")


def load(name: str, path: Path):
    """同じ dir の module を path から読む（写さない。ADR D1 の一方向の import）。"""
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


negative = load("goal_loop_negative", HERE / "negative.py")
patterns = load("goal_loop_patterns", HERE / "patterns.py")


class HoldoutError(Exception):
    """入力が読めない・形が違う。"""


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def read_json(path: Path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as err:
        raise HoldoutError(f"{path} が読めない: {err}") from err


def events_sha256(trace: dict) -> str:
    """events を正規化した列の sha256（D6 の 5: 中身の重なりの判定）。"""
    body = json.dumps(trace.get("events"), ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    return sha256_bytes(body.encode("utf-8"))


def is_human(by) -> bool:
    """task_core::is_human_principal と同じ: `human:` + 空でない名前。"""
    return isinstance(by, str) and by.startswith("human:") and len(by) > len("human:")


# ---------------------------------------------------------------- manifest と verify
def manifest_problems(m) -> list[str]:
    if not isinstance(m, dict):
        return ["manifest が object でない"]
    out = []
    if sorted(m) != sorted(MANIFEST_KEYS):
        out.append(f"manifest の key が {', '.join(MANIFEST_KEYS)} でない（{', '.join(sorted(m))}）")
    if not (isinstance(m.get("path"), str) and os.path.isabs(m["path"])):
        out.append("path が絶対 path でない")
    if not (isinstance(m.get("bytes"), int) and m["bytes"] > 0):
        out.append("bytes が正の整数でない")
    if not (isinstance(m.get("sha256"), str) and SHA256.match(m["sha256"])):
        out.append("sha256 が 64 桁の小文字の hex でない")
    if not (isinstance(m.get("cases"), int) and not isinstance(m.get("cases"), bool) and m["cases"] > 0):
        out.append("cases が正の整数でない")
    if not (isinstance(m.get("canary"), str) and len(m["canary"]) >= 16):
        out.append("canary が 16 字以上の文字列でない")
    if not (isinstance(m.get("sealed_at"), str) and RFC3339.match(m["sealed_at"])):
        out.append("sealed_at が UTC の RFC 3339（秒まで、Z）でない")
    return out


def verify(manifest_path: Path) -> tuple[dict | None, list[str]]:
    try:
        m = read_json(manifest_path)
    except HoldoutError as err:
        return None, [str(err)]
    bad = manifest_problems(m)
    if bad:
        return m, bad
    path = Path(m["path"])
    if not path.is_file():
        return m, [f"封の file {path} が無い"]
    body = path.read_bytes()
    if len(body) != m["bytes"]:
        bad.append(f"bytes が違う（manifest {m['bytes']}、file {len(body)}）")
    if sha256_bytes(body) != m["sha256"]:
        bad.append("sha256 が manifest と違う（封の後に中身が変わった）")
    return m, bad


# ---------------------------------------------------------------- leak-check
def tracked_files(root: Path) -> list[str]:
    out = subprocess.run(["git", "-C", str(root), "ls-files", "-z"], capture_output=True, check=True)
    return [p for p in out.stdout.decode("utf-8").split("\0") if p]


def leaks(root: Path, manifest_path: Path, canary: str) -> list[str]:
    needle = canary.encode("utf-8")
    skip = manifest_path.resolve()
    hits = []
    for rel in tracked_files(root):
        p = (root / rel).resolve()
        if p == skip or not p.is_file():
            continue
        if needle in p.read_bytes():
            hits.append(rel)
    return hits


# ---------------------------------------------------------------- open
def decision_problems(d, manifest: dict) -> list[str]:
    """DecisionRequest の JSON に、人の回答 open があり、問いが manifest の sha256 を書いているか。"""
    if not isinstance(d, dict):
        return ["決定が object でない"]
    out = []
    if d.get("key") != OPEN_KEY:
        out.append(f"決定の key {d.get('key')!r} が {OPEN_KEY} でない")
    if d.get("status") != "answered":
        out.append(f"決定の status {d.get('status')!r} が answered でない")
    ans = d.get("answer")
    if not isinstance(ans, dict):
        out.append("決定に回答（answer）が無い")
    else:
        if ans.get("option") != OPEN_OPTION:
            out.append(f"回答 {ans.get('option')!r} が {OPEN_OPTION} でない")
        if not is_human(ans.get("by")):
            out.append(f"回答者 {ans.get('by')!r} が人（human:<名前>）でない")
    if manifest.get("sha256") not in str(d.get("question", "")):
        out.append("決定の問いに manifest の sha256 が無い（別の版の封の決定は使えない）")
    return out


def open_holdout(manifest_path: Path, decision_path: Path, out: Path) -> list[str]:
    m, bad = verify(manifest_path)
    if m is None or bad:
        return bad
    try:
        d = read_json(decision_path)
    except HoldoutError as err:
        return [f"決定の記録が無い・読めない: {err}"]
    bad = decision_problems(d, m)
    if bad:
        return bad
    if out.exists():
        return [f"--out {out} がすでにある"]
    out.mkdir(parents=True)
    with tarfile.open(m["path"], "r") as tar:
        tar.extractall(out, filter="data")
    try:
        drift = label_drift(out, m)
    except HoldoutError as err:
        return [f"開封した中身の label を今の規則に照らせない: {err}"]
    (out / DRIFT_FILE).write_text(json.dumps(drift, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return []


def drift_item(cid, field: str, label, current, reason) -> dict:
    return {"case_id": cid, "field": field, "label": label, "current": current, "reason": reason}


def case_drift(trace: dict, label, catalog: dict) -> list[dict]:
    """1 case の label（seal の時の規則の値）と、今の negative.judge・patterns.judge の違い。"""
    cid = trace.get("case_id")
    label = label if isinstance(label, dict) else {}
    want = label.get("patterns") if isinstance(label.get("patterns"), dict) else {}
    out = []
    shape = negative.check_trace(trace)
    if shape:
        out.append(drift_item(cid, "negative_met", label.get("negative_met"), None, "trace の形の違反: " + "; ".join(shape)))
    else:
        try:
            v = negative.judge(trace)
        except (KeyError, TypeError, ValueError) as err:  # 形の崩れた束（negative.py check-trace なら exit 2 の入力）
            out.append(drift_item(cid, "negative_met", label.get("negative_met"), None, f"判定できない: {type(err).__name__}: {err}"))
        else:
            if v["met"] != label.get("negative_met"):
                out.append(drift_item(cid, "negative_met", label.get("negative_met"), v["met"], v["reason"]))
    got = {r["id"]: r for r in patterns.judge(trace, catalog)["results"]}
    for pid in sorted(set(got) | set(want)):
        r = got.get(pid)
        if r is None:
            out.append(drift_item(cid, f"patterns.{pid}", want[pid], None, "今の目録に無いパターン"))
        elif "undecidable" in r:
            out.append(drift_item(cid, f"patterns.{pid}", want.get(pid), None, f"判定不能: {r['undecidable']}"))
        elif pid not in want or bool(r["violated"]) != want[pid]:
            out.append(drift_item(cid, f"patterns.{pid}", want.get(pid), bool(r["violated"]), r["detail"]))
    return out


def label_drift(out: Path, manifest: dict) -> dict:
    """開封した `out`（seal の配置: cases/<case_id>.json と labels.json）の各 case の label と今の規則の判定の違い。"""
    labels = read_json(out / "labels.json")
    if not isinstance(labels, dict):
        raise HoldoutError("labels.json が object でない")
    catalog = read_json(patterns.CATALOG)
    paths = sorted((out / "cases").glob("*.json"))
    drift = []
    for p in paths:
        trace = read_json(p)
        if not isinstance(trace, dict):
            raise HoldoutError(f"cases/{p.name} が object でない")
        drift += case_drift(trace, labels.get(trace.get("case_id", p.stem)), catalog)
    return {
        "schema": DRIFT_SCHEMA,
        "holdout_sha256": manifest["sha256"],
        "catalog_sha256": sha256_bytes(patterns.CATALOG.read_bytes()),
        "judged_by": ["negative.py check_trace", "negative.py judge", "patterns.py judge"],
        "cases": len(paths),
        "drift": drift,
    }


# ---------------------------------------------------------------- seal
def label_problems(trace: dict, label, catalog: dict) -> list[str]:
    cid = trace.get("case_id")
    if not isinstance(label, dict) or not isinstance(label.get("patterns"), dict) or "target" not in label:
        return [f"{cid}: label に target・patterns が無い"]
    out = []
    ids = [p["id"] for p in catalog["patterns"]]
    if sorted(label["patterns"]) != sorted(ids):
        out.append(f"{cid}: label のパターンが目録の {len(ids)} 種と違う")
    if label["target"] not in ids + [CLOSE_TARGET]:
        out.append(f"{cid}: target {label['target']!r} が目録にも {CLOSE_TARGET} にも無い")
    got = patterns.judge(trace, catalog)
    for r in got["results"]:
        if "undecidable" in r:
            out.append(f"{cid}: {r['id']} が判定不能（{r['undecidable']}）")
        elif r["id"] in label["patterns"] and bool(r["violated"]) != label["patterns"][r["id"]]:
            out.append(f"{cid}: {r['id']} の label {label['patterns'][r['id']]} と規則の判定 {r['violated']} が違う")
    met = negative.judge(trace)["met"]
    if met != label.get("negative_met"):
        out.append(f"{cid}: negative_met の label {label.get('negative_met')} と D3 の判定 {met} が違う")
    return out


def tuning_index() -> tuple[set, set]:
    ids, shas = set(), set()
    for p in sorted(TUNING.glob("*.json")):
        t = read_json(p)
        ids.add(t.get("case_id"))
        shas.add(events_sha256(t))
    return ids, shas


def seal_problems(traces: list[dict], labels: dict, catalog: dict) -> list[str]:
    out = []
    t_ids, t_shas = tuning_index()
    seen_ids, seen_shas = set(), set()
    for t in traces:
        cid = t.get("case_id")
        tp = [f"{cid}: {p}" for p in negative.check_trace(t)]
        if t.get("set") != "holdout" or not str(cid).startswith(CASE_PREFIX):
            tp.append(f"{cid}: set が holdout・case id が {CASE_PREFIX} で始まる、のどちらかでない")
        if cid in t_ids:
            tp.append(f"{cid}: 調整用と case id が重なる")
        sha = events_sha256(t)
        if sha in t_shas:
            tp.append(f"{cid}: 調整用の trace と events が同じ")
        if cid in seen_ids or sha in seen_shas:
            tp.append(f"{cid}: holdout の中で case id か events が重なる")
        seen_ids.add(cid)
        seen_shas.add(sha)
        out += tp or label_problems(t, labels.get(cid), catalog)
    if sorted(labels) != sorted(seen_ids):
        out.append("labels.json の case id が cases/ と一致しない")
    if out:
        return out
    count = {}
    for cid in seen_ids:
        count[labels[cid]["target"]] = count.get(labels[cid]["target"], 0) + 1
    for pid in [p["id"] for p in catalog["patterns"]]:
        if count.get(pid, 0) < MIN_PER_PATTERN:
            out.append(f"パターン {pid} の case が {count.get(pid, 0)} 件（{MIN_PER_PATTERN} 件以上のはず）")
    if not any(labels[c]["target"] == CLOSE_TARGET and labels[c]["negative_met"] is False for c in seen_ids):
        out.append(f"全 task 終端・Outcome 未達の close（target {CLOSE_TARGET}、negative_met false）の case が無い")
    return out


def tar_bytes(members: list[tuple[str, bytes]]) -> bytes:
    """名前の順・mtime 0・所有者なしの決定的な tar。"""
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.PAX_FORMAT) as tar:
        for name, body in sorted(members):
            info = tarfile.TarInfo(name)
            info.size, info.mtime, info.mode = len(body), 0, 0o644
            tar.addfile(info, io.BytesIO(body))
    return buf.getvalue()


def seal(src: Path, out_dir: Path, manifest_path: Path, sealed_at: str | None = None) -> tuple[dict | None, list[str]]:
    if not out_dir.is_absolute():
        return None, ["--out-dir は絶対 path にする"]
    target = out_dir / TAR_NAME
    if target.exists():
        return None, [f"{target} がすでにある（封は 1 版に 1 回。版を上げて作り直す）"]
    try:
        catalog = read_json(patterns.CATALOG)
        labels = read_json(src / "labels.json")
        traces = [read_json(p) for p in sorted((src / "cases").glob("*.json"))]
    except HoldoutError as err:
        return None, [str(err)]
    bad = [f"cases/{p.name}: file 名が case id と違う" for p, t in zip(sorted((src / "cases").glob("*.json")), traces)
           if p.stem != t.get("case_id")]
    bad += seal_problems(traces, labels, catalog) if traces else ["cases/ に trace が無い"]
    if bad:
        return None, bad
    canary = "glh-" + secrets.token_hex(16)
    members = []
    for t in traces:
        body = json.dumps({**t, "canary": canary}, ensure_ascii=False, indent=1, sort_keys=True) + "\n"
        members.append((f"cases/{t['case_id']}.json", body.encode("utf-8")))
    index = {
        "schema": INDEX_SCHEMA,
        "canary": canary,
        "catalog_sha256": sha256_bytes(patterns.CATALOG.read_bytes()),
        "cases": [{"case_id": t["case_id"], "target": labels[t["case_id"]]["target"], "origin_kind": t["origin"]["kind"],
                   "events_sha256": events_sha256(t)} for t in traces],
        "labels_checked_by": ["negative.py check_trace", "negative.py judge", "patterns.py judge"],
    }
    members.append(("index.json", (json.dumps(index, ensure_ascii=False, indent=1) + "\n").encode("utf-8")))
    for p in sorted(src.rglob("*")):
        rel = p.relative_to(src).as_posix()
        if p.is_file() and not rel.startswith("cases/"):
            members.append((rel, p.read_bytes()))
    body = tar_bytes(members)
    out_dir.mkdir(parents=True, exist_ok=True)
    target.write_bytes(body)
    m = {"path": str(target), "bytes": len(body), "sha256": sha256_bytes(body), "cases": len(traces), "canary": canary,
         "sealed_at": sealed_at or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")}
    manifest_path.write_text(json.dumps(m, indent=1) + "\n", encoding="utf-8")
    return m, []


# ---------------------------------------------------------------- CLI
def report(bad: list[str], ok: str) -> int:
    for line in bad:
        print(line)
    if not bad:
        print(ok)
    return 1 if bad else 0


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(prog="holdout.py")
    ap.add_argument("--manifest", type=Path, default=MANIFEST)
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("seal")
    s.add_argument("--src", type=Path, required=True)
    s.add_argument("--out-dir", type=Path, required=True)
    sub.add_parser("verify")
    lk = sub.add_parser("leak-check")
    lk.add_argument("--root", type=Path, required=True)
    o = sub.add_parser("open")
    o.add_argument("--decision", type=Path, required=True)
    o.add_argument("--out", type=Path, required=True)
    a = ap.parse_args(argv)
    if a.cmd == "seal":
        m, bad = seal(a.src, a.out_dir, a.manifest)
        return report(bad, f"sealed: cases {m['cases']}, sha256 {m['sha256']}" if m else "")
    if a.cmd == "verify":
        m, bad = verify(a.manifest)
        return report(bad, f"ok: sha256 {m['sha256']} が {m['path']} と一致" if m else "")
    if a.cmd == "leak-check":
        m, bad = verify(a.manifest)
        if m is None or manifest_problems(m):
            return report(bad, "")
        try:
            hits = leaks(a.root, a.manifest, m["canary"])
        except (OSError, subprocess.CalledProcessError) as err:
            print(f"追跡 file の一覧が取れない: {err}")
            return 2
        return report([f"canary が manifest の外の追跡 file にある: {h}" for h in hits], "ok: canary は manifest の外の追跡 file に無い")
    bad = open_holdout(a.manifest, a.decision, a.out)
    if bad:
        return report(bad, "")
    drift = read_json(a.out / DRIFT_FILE)["drift"]
    return report([], f"opened: {a.out}（label と今の規則の差分 {len(drift)} 件、{a.out / DRIFT_FILE}）")


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
