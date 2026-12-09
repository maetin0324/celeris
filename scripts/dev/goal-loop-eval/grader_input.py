#!/usr/bin/env python3
"""goal-loop の独立 grader の入力の束と判定の検査（ADR 2026-12-05-goal-loop-eval-harness D5）。

    python3 -I scripts/dev/goal-loop-eval/grader_input.py check-bundle [--root <dir>] [--sources <dir>] <bundle>
    python3 -I scripts/dev/goal-loop-eval/grader_input.py check-verdict [--root <dir>] [--sources <dir>] --bundle <bundle> <verdict>

束 celeris.goal-loop-grader-input/1 は 1 case の goal（Outcome と受け入れ条件）と出典（sources）を持つ。出典の kind は
artifact（成果物: task_id・name・path・sha256）、code（repo・commit 40 桁・path・sha256 = commit の blob の中身）、
raw（計測の生データ: path・sha256・produced_by）、decision（過去の決定: decision_id・key・answer・answered_by・answered_at）、
task（task の参照: task_id・status・implementers）の 5 種。prompt（text・sha256）は任意で、出典には数えない。
path は --root（既定は repo の根）からの相対か絶対。code の blob は --root の git から読む。
--sources <dir>（出典の写しの dir、ADR 2026-12-09-goal-grader-source-copies）を渡せば、artifact・code・raw の中身は <dir>/<出典の id> だけから
読み、--root には戻らない。写しの無い出典は file_missing、sha256 の違う写しは sha256_mismatch。code の commit は形だけを見る
（実在と blob は review の時点に daemon の goal_grader が --root の作業ツリーで確かめた束の宣言の sha256 で照らす）。

check-bundle が拒むもの（exit 1）: artifact・code・raw が 1 件も無い（prompt・task・decision だけの束）、受け入れ条件が 0 件か id の重複、
出典の id の重複、知らない kind・欄、欄の欠け、sha256 が 64 桁の小文字の 16 進でない、commit が 40 桁でない、
手元の file（code は commit の blob）が無い・中身の sha256 が合わない、prompt の sha256 が text と合わない。

判定 celeris.goal-loop-grader-verdict/1 は bundle_sha256（束の file の byte の sha256）、grader（kind・model・run_id・usd・wall_secs・actor）、
items（受け入れ条件ごとに verdict と citations）を持つ。verdict は reached・not_reached・insufficient。
citation は {source: 束の出典の id, locator: 位置}。位置は artifact・code・raw なら行の範囲 `L<n>` か `L<n>-<m>`
（前に `<path の末尾>:` を付けてよい。ADR の例 `out/o1.txt:1-4` の形）、decision・task なら出典の欄の名。
check-verdict は束の検査に加えて次を拒む（exit 1）: bundle_sha256 の不一致、受け入れ条件と items が 1 対 1 でない、
出典の無い項目、束に無い source、範囲の外の行・無い欄の locator、artifact・code・raw を 1 件も引かない reached、
grader.actor か grader.run_id が束の task の implementers にある（実装の当事者の自己採点）、
kind が stub・script・replay・real_llm でない、real_llm で model・run_id・usd（数）が無い、
stub・script・replay で usd が 0 でない・run_id か model がある（LLM を呼ばない結果を実 LLM と混同しない）。
Outcome の達成（stdout の achieved）は全項目が reached のときだけ true。

出力: 違反は 1 行 1 件で stdout に `violation: <code>: <説明>`。通れば要約の JSON を 1 行。
exit: 0 = 通る、1 = 違反がある、2 = 使い方の誤り・入力が読めない（file が無い、JSON の object でない）。
標準 library だけを使う。LLM・網・DB に触れない。
"""
import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[2]
BUNDLE_SCHEMA = "celeris.goal-loop-grader-input/1"
VERDICT_SCHEMA = "celeris.goal-loop-grader-verdict/1"
SHA256 = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9._:/-]*")
AT = re.compile(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})")
LINES = re.compile(r"(?:(?P<path>.+):)?L?(?P<a>[1-9][0-9]*)(?:-L?(?P<b>[1-9][0-9]*))?")
# 出典の kind ごとの必須の欄と型。ほかに許す欄は id・kind・note だけ。
SOURCE_FIELDS = {
    "artifact": {"task_id": str, "name": str, "path": str, "sha256": str},
    "code": {"repo": str, "commit": str, "path": str, "sha256": str},
    "raw": {"path": str, "sha256": str, "produced_by": str},
    "decision": {"decision_id": str, "key": str, "answer": str, "answered_by": str, "answered_at": str},
    "task": {"task_id": str, "status": str, "implementers": list},
}
# reached の根拠になる出典（task の done・決定・prompt の文だけでは reached にできない）。
EVIDENCE_KINDS = ("artifact", "code", "raw")
VERDICTS = ("reached", "not_reached", "insufficient")
GRADER_KINDS = ("stub", "script", "replay", "real_llm")


def text_ok(value):
    return isinstance(value, str) and value.strip() != ""


def number_ok(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and value >= 0


def unknown_fields(obj, allowed, where):
    return [f"field_unknown:{where}.{k}: 知らない欄" for k in sorted(set(obj) - set(allowed))]


def content_of(source, root, copies=None):
    """出典の中身の bytes（artifact・raw は手元の file、code は commit の blob）。読めなければ None。

    copies（写しの dir）を渡せば copies/<id> だけから読み、root には戻らない（ADR 2026-12-09-goal-grader-source-copies D2）。
    写しが無い、または解いた path が copies の外（`..`・外を指す symlink）なら None。"""
    if copies is not None:
        base = pathlib.Path(copies).resolve()
        path = (base / source["id"]).resolve()
        return path.read_bytes() if path.is_relative_to(base) and path.is_file() else None
    if source["kind"] == "code":
        got = subprocess.run(["git", "-C", str(root), "cat-file", "blob", f"{source['commit']}:{source['path']}"],
                             capture_output=True, check=False)
        return got.stdout if got.returncode == 0 else None
    path = pathlib.Path(source["path"])
    path = path if path.is_absolute() else root / path
    return path.read_bytes() if path.is_file() else None


def source_problems(sid, source, root, copies=None):
    """1 件の出典の違反と中身（artifact・code・raw の中身。ほかは None）。copies は content_of と同じ。"""
    kind = source["kind"]
    fields = SOURCE_FIELDS[kind]
    problems = unknown_fields(source, {"id", "kind", "note", *fields}, f"source:{sid}")
    for name, typ in fields.items():
        value = source.get(name)
        if not isinstance(value, typ) or (typ is str and not text_ok(value)):
            problems.append(f"source_field:{sid}:{name}: {typ.__name__} の値が要る")
    if problems:
        return problems, None
    if kind == "task" and not all(text_ok(x) for x in source["implementers"]):
        problems.append(f"source_field:{sid}:implementers: 空でない文字列の配列が要る")
    if kind == "decision" and not AT.fullmatch(source["answered_at"]):
        problems.append(f"source_field:{sid}:answered_at: RFC 3339 の時刻でない")
    if kind not in EVIDENCE_KINDS:
        return problems, None
    if not SHA256.fullmatch(source["sha256"]):
        problems.append(f"sha256_format:{sid}: 64 桁の小文字の 16 進でない")
    if kind == "code" and not COMMIT.fullmatch(source["commit"]):
        problems.append(f"commit_format:{sid}: 40 桁の小文字の 16 進でない")
    if problems:
        return problems, None
    data = content_of(source, root, copies)
    if data is None:
        where = f"{source['commit']}:{source['path']}" if kind == "code" else source["path"]
        where = where if copies is None else f"{where} の写し {pathlib.Path(copies) / sid}"
        return [f"file_missing:{sid}: {where} が読めない"], None
    got = hashlib.sha256(data).hexdigest()
    if got != source["sha256"]:
        problems.append(f"sha256_mismatch:{sid}: 中身の sha256 は {got}")
    return problems, data


def check_bundle(bundle, root, copies=None):
    """束の違反の list、出典の id → (出典, 中身か None)、受け入れ条件の id の list。copies は content_of と同じ。"""
    problems = [] if bundle.get("schema") == BUNDLE_SCHEMA else [f"schema: {BUNDLE_SCHEMA} でない"]
    problems += unknown_fields(bundle, {"schema", "bundle_id", "case_id", "goal", "sources", "prompt", "note"}, "bundle")
    problems += [f"field:{k}: 空でない文字列が要る" for k in ("bundle_id", "case_id") if not text_ok(bundle.get(k))]
    acceptance_ids = []
    goal = bundle.get("goal")
    if not isinstance(goal, dict):
        problems.append("field:goal: object が要る")
        goal = {}
    problems += unknown_fields(goal, {"outcome_id", "text", "acceptance"}, "goal")
    problems += [f"field:goal.{k}: 空でない文字列が要る" for k in ("outcome_id", "text") if not text_ok(goal.get(k))]
    acceptance = goal.get("acceptance")
    if not isinstance(acceptance, list) or not acceptance:
        problems.append("acceptance_empty: 受け入れ条件が 0 件")
        acceptance = []
    for i, item in enumerate(acceptance):
        if not isinstance(item, dict) or not ID.fullmatch(str(item.get("id") or "")) or not text_ok(item.get("text")):
            problems.append(f"field:goal.acceptance[{i}]: id と text が要る")
            continue
        problems += unknown_fields(item, {"id", "text"}, f"goal.acceptance[{i}]")
        if item["id"] in acceptance_ids:
            problems.append(f"acceptance_duplicate:{item['id']}: 受け入れ条件の id が重なる")
        acceptance_ids.append(item["id"])
    sources = {}
    listed = bundle.get("sources")
    if not isinstance(listed, list):
        problems.append("field:sources: 配列が要る")
        listed = []
    for i, source in enumerate(listed):
        sid = source.get("id") if isinstance(source, dict) else None
        if not isinstance(sid, str) or not ID.fullmatch(sid):
            problems.append(f"field:sources[{i}].id: 出典の id が要る")
            continue
        if sid in sources:
            problems.append(f"source_duplicate:{sid}: 出典の id が重なる")
            continue
        if source.get("kind") not in SOURCE_FIELDS:
            problems.append(f"source_kind:{sid}: 知らない kind {source.get('kind')!r}")
            continue
        found, data = source_problems(sid, source, root, copies)
        problems += found
        sources[sid] = (source, data)
    if not any(s["kind"] in EVIDENCE_KINDS for s, _ in sources.values()):
        problems.append("no_evidence_source: artifact・code・raw の出典が 1 件も無い（prompt・task・decision だけの束は不正）")
    prompt = bundle.get("prompt")
    if prompt is not None:
        if not isinstance(prompt, dict) or not isinstance(prompt.get("text"), str) or set(prompt) != {"text", "sha256"}:
            problems.append("field:prompt: text と sha256 だけを持つ object が要る")
        elif hashlib.sha256(prompt["text"].encode()).hexdigest() != prompt["sha256"]:
            problems.append("prompt_sha256_mismatch: prompt.sha256 が text の sha256 と合わない")
    return problems, sources, acceptance_ids


def locator_ok(source, data, locator):
    """位置が出典の中にあるか。artifact・code・raw は行の範囲、decision・task は欄の名。"""
    if source["kind"] not in EVIDENCE_KINDS:
        return locator in source and locator not in ("id", "kind")
    m = LINES.fullmatch(locator)
    if not m:
        return False
    path = m.group("path")
    if path is not None and source["path"] != path and not source["path"].endswith("/" + path):
        return False
    first, last = int(m.group("a")), int(m.group("b") or m.group("a"))
    if data is None:  # 中身が読めない出典は束の検査が落とす。位置は数えない。
        return first <= last
    return first <= last <= len(data.decode("utf-8", "replace").splitlines())


def grader_problems(grader, sources):
    if not isinstance(grader, dict):
        return ["field:grader: object が要る"]
    problems = unknown_fields(grader, {"kind", "model", "run_id", "usd", "wall_secs", "actor"}, "grader")
    kind = grader.get("kind")
    if kind not in GRADER_KINDS:
        problems.append(f"grader_kind: {kind!r} は {'・'.join(GRADER_KINDS)} のどれでもない")
    if not text_ok(grader.get("actor")):
        problems.append("field:grader.actor: 空でない文字列が要る")
    if grader.get("wall_secs") is not None and not number_ok(grader.get("wall_secs")):
        problems.append("field:grader.wall_secs: 0 以上の数か null が要る")
    if kind == "real_llm":
        problems += [f"grader_real_llm:{k}: real_llm は空でない {k} が要る" for k in ("model", "run_id")
                     if not text_ok(grader.get(k))]
        if not number_ok(grader.get("usd")):
            problems.append("grader_real_llm:usd: real_llm は 0 以上の数の usd が要る")
    elif kind in GRADER_KINDS:
        if grader.get("usd") != 0 or isinstance(grader.get("usd"), bool):
            problems.append(f"grader_simulated:usd: {kind} は LLM を呼ばないので usd は 0")
        problems += [f"grader_simulated:{k}: {kind} は {k} が null" for k in ("run_id", "model") if grader.get(k) is not None]
    who = {v for v in (grader.get("actor"), grader.get("run_id")) if isinstance(v, str)}
    for sid, (source, _) in sources.items():
        if source["kind"] == "task" and who & set(source["implementers"]):
            problems.append(f"grader_self:{sid}: grader の actor・run_id が実装の当事者（implementers）にある")
    return problems


def check_verdict(verdict, bundle, bundle_bytes, root, copies=None):
    """判定の違反の list（束の違反は bundle: を前に付ける）と、達成（全項目 reached）か。copies は content_of と同じ。"""
    found, sources, acceptance_ids = check_bundle(bundle, root, copies)
    problems = [f"bundle:{p}" for p in found]
    if verdict.get("schema") != VERDICT_SCHEMA:
        problems.append(f"schema: {VERDICT_SCHEMA} でない")
    problems += unknown_fields(verdict, {"schema", "bundle_sha256", "grader", "items", "note"}, "verdict")
    want = hashlib.sha256(bundle_bytes).hexdigest()
    if verdict.get("bundle_sha256") != want:
        problems.append(f"bundle_sha256_mismatch: 束の file の sha256 は {want}")
    problems += grader_problems(verdict.get("grader"), sources)
    items = verdict.get("items")
    if not isinstance(items, list):
        problems.append("field:items: 配列が要る")
        items = []
    seen = []
    for i, item in enumerate(items):
        aid = item.get("acceptance_id") if isinstance(item, dict) else None
        if not isinstance(aid, str):
            problems.append(f"field:items[{i}].acceptance_id: 受け入れ条件の id が要る")
            continue
        problems += unknown_fields(item, {"acceptance_id", "verdict", "citations", "note"}, f"items[{i}]")
        if aid not in acceptance_ids:
            problems.append(f"item_unknown_acceptance:{aid}: 束の受け入れ条件に無い")
        if aid in seen:
            problems.append(f"item_duplicate:{aid}: 同じ受け入れ条件の項目が 2 つある")
        seen.append(aid)
        if item.get("verdict") not in VERDICTS:
            problems.append(f"item_verdict:{aid}: {item.get('verdict')!r} は {'・'.join(VERDICTS)} のどれでもない")
        citations = item.get("citations")
        if not isinstance(citations, list) or not citations:
            problems.append(f"item_no_citation:{aid}: 出典が無い")
            citations = []
        evidence = False
        for j, cite in enumerate(citations):
            sid = cite.get("source") if isinstance(cite, dict) else None
            locator = cite.get("locator") if isinstance(cite, dict) else None
            if not isinstance(cite, dict) or set(cite) != {"source", "locator"} or not text_ok(locator):
                problems.append(f"citation_field:{aid}[{j}]: source と locator（空でない）だけを持つ object が要る")
            elif not isinstance(sid, str) or sid not in sources:
                problems.append(f"citation_unknown_source:{aid}:{sid}: 束に無い出典")
            elif not locator_ok(sources[sid][0], sources[sid][1], locator):
                problems.append(f"citation_locator:{aid}:{sid}: 位置 {locator!r} が出典の中に無い")
            else:
                evidence = evidence or sources[sid][0]["kind"] in EVIDENCE_KINDS
        if item.get("verdict") == "reached" and not evidence:
            problems.append(f"reached_without_evidence:{aid}: reached なのに artifact・code・raw の出典を引かない")
    problems += [f"item_missing:{aid}: 受け入れ条件の項目が無い" for aid in acceptance_ids if aid not in seen]
    achieved = bool(items) and all(isinstance(x, dict) and x.get("verdict") == "reached" for x in items)
    return problems, achieved


def load(path):
    data = pathlib.Path(path).read_bytes()
    doc = json.loads(data)
    if not isinstance(doc, dict):
        raise ValueError(f"{path}: JSON の object でない")
    return data, doc


def report(problems, summary):
    for p in problems:
        print(f"violation: {p}")
    if not problems:
        print(json.dumps(summary, ensure_ascii=False, sort_keys=True))
    return 1 if problems else 0


def main(argv):
    ap = argparse.ArgumentParser(prog="grader_input.py")
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("check-bundle")
    b.add_argument("bundle")
    v = sub.add_parser("check-verdict")
    v.add_argument("--bundle", required=True)
    v.add_argument("verdict")
    for p in (b, v):
        p.add_argument("--root", default=str(REPO), help="束の相対 path の基点と code の blob を読む git（既定は repo の根）")
        p.add_argument("--sources", default=None,
                       help="出典の写しの dir（<dir>/<出典の id>）。渡せば artifact・code・raw はここだけから読む（既定は渡さない）")
    a = ap.parse_args(argv)
    root = pathlib.Path(a.root)
    copies = None if a.sources is None else pathlib.Path(a.sources)
    try:
        bundle_bytes, bundle = load(a.bundle)
        if a.cmd == "check-bundle":
            problems, sources, acceptance_ids = check_bundle(bundle, root, copies)
            kinds = sorted({s["kind"] for s, _ in sources.values()})
            return report(problems, {"bundle_sha256": hashlib.sha256(bundle_bytes).hexdigest(),
                                     "acceptance": len(acceptance_ids), "sources": len(sources), "kinds": kinds})
        verdict_bytes, verdict = load(a.verdict)
    except (OSError, ValueError) as e:
        print(f"grader_input: 入力が読めない: {e}", file=sys.stderr)
        return 2
    problems, achieved = check_verdict(verdict, bundle, bundle_bytes, root, copies)
    if problems:
        return report(problems, None)
    return report(problems, {"bundle_sha256": verdict["bundle_sha256"],
                             "verdict_sha256": hashlib.sha256(verdict_bytes).hexdigest(),
                             "grader_kind": verdict["grader"]["kind"], "achieved": achieved,
                             "verdicts": {k: sum(1 for x in verdict["items"] if x["verdict"] == k) for k in VERDICTS}})


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
