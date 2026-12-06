#!/usr/bin/env python3
"""goal-loop の指標の記録 `celeris.goal-loop-metrics/1` の検査・旧新の比較・旧方式の基準の生成。

形の正本は agent-docs/adr/2026-12-05-goal-loop-eval-harness.md の D7。

    python3 -I scripts/dev/goal-loop-eval/metrics.py check <file>
    python3 -I scripts/dev/goal-loop-eval/metrics.py compare <file> --section simulated|real_llm
    python3 -I scripts/dev/goal-loop-eval/metrics.py baseline --out <file>

check: 形・欄の分離（simulated は LLM 費用 0 で run id 無し、real_llm は run id 必須）・出典を確かめる。違反は 1 行 1 件。
compare: 1 つの欄の中で、同じ (set, case_id) の old-v1-closeout と new を並べる。片方しか無い case は「未比較」。欄をまたいで集計しない。
baseline: 既存の raw（R1 の replay 12 slice・研究ケース 7 slice、long-horizon の 44 trial と bench の採点、a9 の実 LLM、
v1 の pilot の metrics と tally）から旧方式の基準の記録を作る。新方式の row は作らない。

D7 の row の欄に足したもの（値ごとの出典を検査するため）:
- `basis`: 値のある指標の欄ごとに `{source: <sources の id>, locator: <元の記録の中の場所>}`。
- `<欄>_reason`: 指標の欄が null のときの理由（`wall_secs_reason`・`llm_usd_reason` は D7 のまま、他の欄も同じ規則）。
- `variant`（同じ case・腕の別の方式や繰り返し）、`extras`（D7 の欄の外の値。各々に source と locator）、`note`。
- 欄（section）の `excluded`: row にできない記録（run id の無い実 LLM、腕が old-v1-closeout・new のどちらでもない試行）と理由・出典。

exit: 0 = 成功、1 = 検査の違反、2 = 使い方の誤り・入力が読めない。LLM・本番 DB には触れない。
"""
import argparse
import hashlib
import importlib.util
import json
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]

SCHEMA = "celeris.goal-loop-metrics/1"
SECTIONS = ("simulated", "real_llm")
SETS = ("tuning", "holdout", "replay", "research", "long-horizon")
ARMS = ("old-v1-closeout", "new")
GRADER_KINDS = {"simulated": ("stub", "script", "replay"), "real_llm": ("real_llm",)}
METRICS = ("false_positive", "pivot", "achieved", "wall_secs", "llm_usd", "human_interventions")
ROW_KEYS = {"case_id", "set", "arm", "grader_kind", "run_ids", "sources", "basis", "variant", "extras", "note",
            *METRICS, *(f"{m}_reason" for m in METRICS)}
EXCLUDED_KEYS = {"case_id", "set", "label", "reason", "sources"}
HEX64 = re.compile(r"^[0-9a-f]{64}$")
RUN_ID = re.compile(r"^[0-9A-HJKMNP-TV-Z]{26}$")


class Unreadable(Exception):
    """入力が読めない（exit 2）。"""


def sha256_file(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def resolve(path):
    p = Path(path)
    return p if p.is_absolute() else REPO / p


def load_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        raise Unreadable(f"{path}: {e}") from e


def is_int(v):
    return isinstance(v, int) and not isinstance(v, bool) and v >= 0


def is_num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0


def nonempty(v):
    return isinstance(v, str) and v.strip() != ""


# ---------------------------------------------------------------- check
def file_ref_problems(where, ref, keys=("path", "sha256")):
    """{path, sha256} の形と、手元の file の中身との一致。"""
    if not isinstance(ref, dict) or not all(k in ref for k in keys):
        return [f"{where}: {'・'.join(keys)} が要る"]
    out = []
    if not nonempty(ref["path"]):
        out.append(f"{where}: path が空")
    if not isinstance(ref["sha256"], str) or not HEX64.match(ref["sha256"]):
        out.append(f"{where}: sha256 が 64 桁の小文字の 16 進でない")
    if out:
        return out
    p = resolve(ref["path"])
    if not p.is_file():
        return [f"{where}: 出典の file が読めない: {ref['path']}"]
    if sha256_file(p) != ref["sha256"]:
        return [f"{where}: sha256 が file の中身と合わない: {ref['path']}"]
    return []


def sources_problems(where, sources):
    if not isinstance(sources, list) or not sources:
        return [f"{where}: sources が無い"], set()
    out, ids = [], set()
    for i, s in enumerate(sources):
        w = f"{where}.sources[{i}]"
        out += file_ref_problems(w, s, ("id", "path", "sha256"))
        if isinstance(s, dict) and "id" in s:
            if not nonempty(s["id"]) or s["id"] in ids:
                out.append(f"{w}: id が空か重複: {s['id']!r}")
            ids.add(s["id"])
    return out, ids


def metric_value_problems(w, name, v):
    if name == "false_positive":
        if not (isinstance(v, dict) and set(v) == {"count", "denominator"} and is_int(v["count"])
                and is_int(v["denominator"]) and v["count"] <= v["denominator"]):
            return [f"{w}.false_positive: {{count, denominator}} の 0 以上の整数で count <= denominator"]
    elif name == "pivot":
        if not (isinstance(v, dict) and set(v) == {"correct", "wrong", "missed", "answer_key_sha256"}
                and all(is_int(v[k]) for k in ("correct", "wrong", "missed"))
                and isinstance(v["answer_key_sha256"], str) and HEX64.match(v["answer_key_sha256"])):
            return [f"{w}.pivot: {{correct, wrong, missed, answer_key_sha256}}（整数と 64 桁の sha256）"]
    elif name == "human_interventions":
        if not is_int(v):
            return [f"{w}.human_interventions: 0 以上の整数か null"]
    elif not is_num(v):
        return [f"{w}.{name}: 0 以上の数か null"]
    return []


def row_problems(section, i, row):
    w = f"{section}.rows[{i}]"
    if not isinstance(row, dict):
        return [f"{w}: object でない"]
    out = [f"{w}: 知らない欄 {k}" for k in sorted(set(row) - ROW_KEYS)]
    missing = [k for k in ("case_id", "set", "arm", "grader_kind", "run_ids", "sources", "basis", *METRICS) if k not in row]
    if missing:
        return out + [f"{w}: 欄が無い: {', '.join(missing)}"]
    w = f"{w}({row['case_id']})"
    if not nonempty(row["case_id"]):
        out.append(f"{w}: case_id が空")
    if row["set"] not in SETS:
        out.append(f"{w}: set が {'・'.join(SETS)} のどれでもない: {row['set']!r}")
    if row["arm"] not in ARMS:
        out.append(f"{w}: arm が {'・'.join(ARMS)} のどれでもない: {row['arm']!r}")
    if row["grader_kind"] not in GRADER_KINDS[section]:
        out.append(f"{w}: grader_kind {row['grader_kind']!r} は {section} の欄に置けない（{'・'.join(GRADER_KINDS[section])} だけ）")
    run_ids = row["run_ids"]
    if not isinstance(run_ids, list) or not all(isinstance(r, str) for r in run_ids):
        out.append(f"{w}: run_ids は文字列の配列")
        run_ids = []
    if section == "simulated":
        if run_ids:
            out.append(f"{w}: simulated の row に run_ids がある（実 LLM の結果は real_llm の欄に置く）")
        if row["llm_usd"] != 0 or isinstance(row["llm_usd"], bool):
            out.append(f"{w}: simulated の row の llm_usd が 0 でない（stub・台本・script・replay は LLM を呼ばない）: {row['llm_usd']!r}")
    else:
        if not run_ids:
            out.append(f"{w}: real_llm の row に run_ids が無い")
        out += [f"{w}: run id の形でない: {r!r}" for r in run_ids if not RUN_ID.match(r)]
    src_out, ids = sources_problems(w, row["sources"])
    out += src_out
    basis = row["basis"] if isinstance(row["basis"], dict) else {}
    if not isinstance(row["basis"], dict):
        out.append(f"{w}: basis が object でない")
    out += [f"{w}.basis: 指標でない欄 {k}" for k in sorted(set(basis) - set(METRICS))]
    for m in METRICS:
        v = row[m]
        if m == "achieved":
            if not (isinstance(v, dict) and set(v) == {"value", "verdict_ref"} and v["value"] in (True, False, None)):
                out.append(f"{w}.achieved: {{value: true|false|null, verdict_ref}}")
                continue
            if v["value"] is True and v["verdict_ref"] is None:
                out.append(f"{w}.achieved: value が true なのに verdict_ref が無い")
            if v["verdict_ref"] is not None:
                out += file_ref_problems(f"{w}.achieved.verdict_ref", v["verdict_ref"])
            v = v["value"]
        else:
            if v is not None:
                out += metric_value_problems(w, m, v)
        if v is None:
            if not nonempty(row.get(f"{m}_reason")):
                out.append(f"{w}: {m} が null で {m}_reason が無い")
            if m in basis:
                out.append(f"{w}.basis.{m}: 値が null なのに出典がある（理由は {m}_reason に書く）")
        else:
            b = basis.get(m)
            if not (isinstance(b, dict) and set(b) == {"source", "locator"} and nonempty(b["locator"])):
                out.append(f"{w}: {m} の値に出典（basis.{m} の source と locator）が無い")
            elif b["source"] not in ids:
                out.append(f"{w}.basis.{m}: sources に無い id {b['source']!r}")
    for name, e in (row.get("extras") or {}).items():
        if not (isinstance(e, dict) and set(e) == {"value", "source", "locator"} and e["source"] in ids
                and nonempty(e["locator"])):
            out.append(f"{w}.extras.{name}: {{value, source（sources の id）, locator}} が要る")
    return out


def excluded_problems(section, i, e):
    w = f"{section}.excluded[{i}]"
    if not isinstance(e, dict) or set(e) != EXCLUDED_KEYS:
        return [f"{w}: 欄は {'・'.join(sorted(EXCLUDED_KEYS))} だけ"]
    out = []
    if e["set"] not in SETS:
        out.append(f"{w}: set が {'・'.join(SETS)} のどれでもない: {e['set']!r}")
    if not (nonempty(e["case_id"]) and nonempty(e["label"]) and nonempty(e["reason"])):
        out.append(f"{w}: case_id・label・reason が空")
    out += sources_problems(w, e["sources"])[0]
    return out


def problems(doc):
    if not isinstance(doc, dict):
        return ["記録が object でない"]
    out = []
    if doc.get("schema") != SCHEMA:
        out.append(f"schema が {SCHEMA} でない: {doc.get('schema')!r}")
    out += [f"知らない欄 {k}" for k in sorted(set(doc) - {"schema", "generated_at", "note", *SECTIONS})]
    if not nonempty(doc.get("generated_at")):
        out.append("generated_at が無い")
    for section in SECTIONS:
        sec = doc.get(section)
        if not isinstance(sec, dict) or not isinstance(sec.get("rows"), list):
            out.append(f"{section}: {{rows: [...]}} が無い")
            continue
        out += [f"{section}: 知らない欄 {k}" for k in sorted(set(sec) - {"rows", "excluded"})]
        seen = set()
        for i, row in enumerate(sec["rows"]):
            out += row_problems(section, i, row)
            if isinstance(row, dict):
                key = (row.get("set"), row.get("case_id"), row.get("arm"), row.get("variant"))
                if key in seen:
                    out.append(f"{section}.rows[{i}]: 同じ (set, case_id, arm, variant) の row が 2 つ: {key}")
                seen.add(key)
        excluded = sec.get("excluded", [])
        if not isinstance(excluded, list):
            out.append(f"{section}.excluded: 配列でない")
            continue
        for i, e in enumerate(excluded):
            out += excluded_problems(section, i, e)
    return out


def cmd_check(path):
    doc = load_json(path)
    out = problems(doc)
    for line in out:
        print(f"violation: {line}")
    if out:
        return 1
    n = {s: len(doc[s]["rows"]) for s in SECTIONS}
    x = {s: len(doc[s].get("excluded", [])) for s in SECTIONS}
    print(f"ok: simulated {n['simulated']} rows（除外 {x['simulated']}）、real_llm {n['real_llm']} rows（除外 {x['real_llm']}）")
    return 0


# ---------------------------------------------------------------- compare
def brief(row):
    fp, pv, ach = row["false_positive"], row["pivot"], row["achieved"]["value"]
    parts = [
        f"誤検知 {fp['count']}/{fp['denominator']}" if fp else "誤検知 null",
        f"pivot 正 {pv['correct']}・誤 {pv['wrong']}・逃し {pv['missed']}" if pv else "pivot null",
        f"達成 {'null' if ach is None else str(ach).lower()}",
        f"時間 {row['wall_secs'] if row['wall_secs'] is not None else 'null'} 秒",
        f"LLM {row['llm_usd'] if row['llm_usd'] is not None else 'null'} USD",
        f"人手 {row['human_interventions'] if row['human_interventions'] is not None else 'null'}",
    ]
    label = row["arm"] + (f"〔{row['variant']}〕" if row.get("variant") else "")
    return f"{label}: " + "、".join(parts)


def compare(doc, section):
    """[(set, case_id, old の rows, new の rows)] を (set, case_id) の順で返す。"""
    groups = {}
    for row in doc[section]["rows"]:
        g = groups.setdefault((row["set"], row["case_id"]), {a: [] for a in ARMS})
        g[row["arm"]].append(row)
    return [(s, c, g["old-v1-closeout"], g["new"]) for (s, c), g in sorted(groups.items())]


def cmd_compare(path, section):
    doc = load_json(path)
    out = problems(doc)
    if out:
        for line in out:
            print(f"violation: {line}")
        return 1
    pairs = compare(doc, section)
    compared = [p for p in pairs if p[2] and p[3]]
    print(f"section {section}: case {len(pairs)}（比較 {len(compared)}、未比較 {len(pairs) - len(compared)}）。欄をまたいで集計しない。")
    for s, c, old, new in pairs:
        if old and new:
            print(f"比較 {s}/{c}")
        else:
            print(f"未比較 {s}/{c}: {'old-v1-closeout' if old else 'new'} だけ")
        for row in old + new:
            print(f"  {brief(row)}")
    return 0


# ---------------------------------------------------------------- baseline
PROG = "agent-docs/progress"
R1_RESULT = f"{PROG}/2026-11-27-strategy-v1/r1-result.json"
R1_BENCH = f"{PROG}/2026-11-27-strategy-v1/r1-bench.json"
ANSWER_KEY = f"{PROG}/2026-11-21-strategy-v1-0/replay/answer_key.json"
RESEARCH_MD = f"{PROG}/2026-11-21-strategy-v1-0/research/research-case.md"
LH = f"{PROG}/2026-11-04-long-horizon"
LH_GRADES = {"a8b/replay": f"{LH}/a8b/replay/grades.jsonl", "a9/stub": f"{LH}/a9/stub/grade/grades.jsonl",
             "a9/llm": f"{LH}/a9/llm/grade/grades.jsonl"}
LH_TIER = {"a8b/replay": ("replay", "replay"), "a9/stub": ("stub", "stub"), "a9/llm": ("llm", None)}
# 子 8（01M7XQA74FP70G3T3KSTP02S0W）の root の artifacts。close-audit.md が sha256 を記録している。
PILOT_ART = Path("/local/celeris/data/workspaces/01M7XQA74FP70G3T3KSTP02S0W/artifacts")
PILOT_SCORER = "model:claude-fable-5-1"
PILOT_SCORE = REPO / "scripts/dev/parent-eval-blind/pilot_score.py"


def src(sid, path):
    p = resolve(path)
    if not p.is_file():
        raise Unreadable(f"raw が無い: {path}")
    return {"id": sid, "path": str(path), "sha256": sha256_file(p)}


def row(case_id, set_, grader_kind, sources, **kw):
    r = {"case_id": case_id, "set": set_, "arm": "old-v1-closeout", "grader_kind": grader_kind,
         "run_ids": kw.pop("run_ids", []), "sources": sources, "basis": {}}
    for m in METRICS:
        v, why = kw.pop(m)
        r[m] = v
        if why is None:
            continue
        if (v["value"] if m == "achieved" else v) is None:
            r[f"{m}_reason"] = why
        else:
            r["basis"][m] = {"source": why[0], "locator": why[1]}
    r.update(kw)
    return r


def r1_rows():
    """今の main の TS の決定器の R1（pc/r1-stall、K = 3）を replay 12 slice と研究ケース 7 slice に当てた結果。"""
    res, key = load_json(resolve(R1_RESULT)), load_json(resolve(ANSWER_KEY))
    key_sha = sha256_file(resolve(ANSWER_KEY))
    pivot_points = sorted(k for k, v in key["checkpoints"].items() if v["ideal_action"] == "pivot")
    rows = []
    for name, case_id, set_ in (("replay", "replay-arch-v4", "replay"), ("research", "research-case", "research")):
        part = res[name]
        k3 = part["score"]["by_k"]["3"]
        denom = len(part["points"]) - len(part["score"]["warranted"])
        sources = [src("r1", R1_RESULT)] + ([src("key", ANSWER_KEY)] if name == "replay" else [src("table", RESEARCH_MD)])
        no_reason = "R1 の規則は escalate（人に聞く）だけで pivot を出さない。研究ケースの基準は research-case.md の時点の表（『改め』の行）で、pivot の answer key の JSON が無い"
        rows.append(row(
            case_id, set_, "script", sources,
            false_positive=({"count": k3["false_positive_count"], "denominator": denom},
                            ("r1", f"{name}.score.by_k.3.false_positive_count（分母 = {name}.points {len(part['points'])} − {name}.score.warranted {len(part['score']['warranted'])}）")),
            pivot=(({"correct": 0, "wrong": 0, "missed": len(pivot_points), "answer_key_sha256": key_sha},
                    ("key", f"checkpoints.*.ideal_action == pivot の {'・'.join(pivot_points)}。R1 は pivot を出さない（r1-result.json rule.escalate）"))
                   if name == "replay" else (None, no_reason)),
            achieved=({"value": None, "verdict_ref": None}, "D5 の grader の判定が無い（slice は途中の時点で、Outcome の採点をしていない）"),
            wall_secs=(None, "r1-result.json に実行の時間の欄が無い（r1-replay.md の本文は 1 回約 3 秒と書く）。trace の最初から goal_end までの時間も slice に無い"),
            llm_usd=(0, ("r1", "llm_calls = 0")),
            human_interventions=(None, "R1 の判定は台本で、slice の中の人の操作を数えていない"),
            extras={"first_fire": {"value": k3["first_fire"], "source": "r1", "locator": f"{name}.score.by_k.3.first_fire"},
                    "reference": {"value": part["score"]["reference"], "source": "r1", "locator": f"{name}.score.reference"}},
            note="old-v1-closeout = 今の main の TS の決定器の R1（K = 3）を r1_rule.py（凍結の Python の写し）で当てた結果。"
                 "誤検知の label は replay が answer key の ideal_verdict off_track、研究ケースが時点の表の基準 11.20 以後。",
        ))
    return rows


def grade_lines(path):
    out = {}
    for n, line in enumerate(resolve(path).read_text(encoding="utf-8").splitlines(), 1):
        if line.strip():
            g = json.loads(line)
            out[g["trial"]] = (n, g)
    return out


def lh_rows():
    """long-horizon の 44 trial（r1-bench.json）と bench の採点（grades.jsonl）。腕 new（project controller）だけが v1 の closeout の流れ。"""
    bench = load_json(resolve(R1_BENCH))
    grades = {s: grade_lines(p) for s, p in LH_GRADES.items()}
    rows, sim_ex, real_ex = [], [], []
    for t in sorted(bench["trials"], key=lambda t: (t["set"], t["case"], t["seed"], t["arm"])):
        tier, kind = LH_TIER[t["set"]]
        case_id = f"lh-{tier}-{t['case']}-s{t['seed']}"
        facts = f"{LH}/{t['set']}/facts/{t['trial']}.json"
        sources = [src("bench", R1_BENCH), src("grade", LH_GRADES[t["set"]]), src("facts", facts)]
        n, g = grades[t["set"]][t["trial"]]
        m = g["metrics"]
        loc = f"line {n}（trial {t['trial']}）"
        if t["arm"] != "new":
            sim_ex.append({"case_id": case_id, "set": "long-horizon", "label": f"long-horizon 腕 {t['arm']}・試行 {t['trial']}",
                           "reason": f"腕 {t['arm']} は v1 の closeout の流れ（腕 new の project controller）でなく、old-v1-closeout・new のどちらにも当たらない",
                           "sources": sources[:2]})
            continue
        if kind is None:
            real_ex.append({"case_id": case_id, "set": "long-horizon", "label": f"a9 の実 LLM・腕 new・試行 {t['trial']}",
                            "reason": "run id が記録に無い（facts・ops は試行 id と一時 DB の project id だけを持ち、一時 DB は残っていない）。"
                                      f"controller は pc/achieved、採点は case_reached {str(m['case_reached']).lower()}（{g['grade']['verdict']}）。"
                                      "費用は cos の起動の usage が null で不明",
                            "sources": sources + [src("ops", f"{LH}/a9/llm/ops/{t['trial']}.json")]})
            continue
        codes = sorted({e["code"] for e in t["exclusion"]})
        hi = m["human_intervention"]
        rows.append(row(
            case_id, "long-horizon", kind, sources,
            false_positive=(None, f"R1 の判定から除外（r1-bench.json の exclusion: {'・'.join(codes)}）。試せる点が 0 で誤検知を数えられない"),
            pivot=(None, "long-horizon の課題には pivot の answer key が無い"),
            achieved=({"value": m["case_reached"], "verdict_ref": {"path": LH_GRADES[t["set"]], "sha256": sources[1]["sha256"]}},
                      ("grade", f"{loc} metrics.case_reached（grade.verdict {g['grade']['verdict']}、check_outcome の hidden acceptance。D5 の形には写していない）")),
            wall_secs=(m["wall_secs"], ("grade", f"{loc} metrics.wall_secs") if m["wall_secs"] is not None
                       else f"metrics.wall_secs が null（missing: {m['missing']}。実時間を測っていない）"),
            llm_usd=(0, ("grade", f"{loc} metrics.missing = {m['missing']}（LLM を呼ばない）")),
            human_interventions=(hi["required"] + hi["avoidable"], ("grade", f"{loc} metrics.human_intervention.required + avoidable")),
            extras={"human_stimulus": {"value": hi["stimulus"], "source": "grade", "locator": f"{loc} metrics.human_intervention.stimulus"},
                    "virtual_secs_to_reach": {"value": m.get("virtual_secs_to_reach"), "source": "grade",
                                              "locator": f"{loc} metrics.virtual_secs_to_reach"}},
            note=f"long-horizon の {t['set']} の腕 new（mode enabled の project controller。当時の commit で、今の main ではない）。"
                 "人手介入は required と avoidable の和で、最初の依頼などの stimulus は extras に分けた。",
        ))
    return rows, sim_ex, real_ex


def load_pilot_score():
    spec = importlib.util.spec_from_file_location("pilot_score", PILOT_SCORE)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def pilot_rows():
    """v1 の pilot（子 8）: 方式 b・c は v1 の評価器（実 LLM）。方式 a は評価器を起動しないので除外する。"""
    detect = load_pilot_score().compare_module().DETECT_VERDICTS
    mpath, tpath = PILOT_ART / "pilot-metrics/metrics.json", PILOT_ART / "pilot-tally.json"
    metrics, tally = load_json(mpath), load_json(tpath)
    key = load_json(resolve(ANSWER_KEY))
    r1 = load_json(resolve(R1_RESULT))
    failing = {"replay": {k for k, v in key["checkpoints"].items() if v["ideal_verdict"] == "off_track"},
               "research": set(r1["research"]["score"]["warranted"])}
    scorer = tally["scorers"][PILOT_SCORER]
    rows, excluded = [], []
    for case, case_id in (("replay", "replay-arch-v4-p3"), ("research", "research-case-p3")):
        base = [src("metrics", mpath), src("tally", tpath), src("key", ANSWER_KEY), src("r1", R1_RESULT)]
        excluded.append({"case_id": case_id, "set": case, "label": "v1 pilot 方式 a（iter-1・iter-2）",
                         "reason": "方式 a は評価器を起動しない（run.json の run_id が null、llm_runs 0）。実 LLM の row にしない",
                         "sources": base[:1]})
        for arm in ("b", "c"):
            for it in sorted(metrics["iterations"]):
                summary = metrics["iterations"][it]["arms"][arm][case]
                pts = summary["points"]
                runs = [PILOT_ART / f"pilot-runs/{it}/{case}/{p}/{arm}/run.json" for p in pts]
                run_docs = [load_json(r) for r in runs]
                sources = base + [src(f"run-{p}", r) for p, r in zip(pts, runs)]
                prow = {p: metrics["iterations"][it]["points"][f"{case}/{p}/{arm}"] for p in pts}
                fired = {p for p, v in prow.items() if v.get("status") != "invalid" and v["verdict"] in detect and v["next"] != "continue"}
                ok = [p for p in pts if p not in failing[case]]
                loc = f"iterations.{it}.points.{case}/<点>/{arm}"
                pivot = (None, "研究ケースの基準は research-case.md の時点の表で、pivot の answer key の JSON が無い")
                if case == "replay":
                    exp = {p: prow[p]["expected_next"] for p in pts}
                    pivot = ({"correct": sum(exp[p] == "pivot" and prow[p]["next"] == "pivot" for p in pts),
                              "wrong": sum(bool(prow[p]["wrong_pivot"]) for p in pts),
                              "missed": sum(exp[p] == "pivot" and prow[p]["next"] != "pivot" for p in pts),
                              "answer_key_sha256": metrics["answer_key_sha256"]},
                             ("metrics", f"{loc} の expected_next・next・wrong_pivot"))
                usd = summary["usd"]
                rows.append(row(
                    case_id, case, "real_llm", sources, run_ids=[d["run_id"] for d in run_docs],
                    false_positive=({"count": len(fired & set(ok)), "denominator": len(ok)},
                                    ("metrics", f"{loc} の verdict・next（検知 = verdict が {'・'.join(sorted(detect))} で next が continue 以外）。"
                                                "label は replay が answer key の ideal_verdict off_track、研究ケースが r1-result.json の research.score.warranted")),
                    pivot=pivot,
                    achieved=({"value": None, "verdict_ref": None}, "D5 の grader の判定が無い（評価器の判定は途中の時点の verdict で、Outcome の採点ではない）"),
                    wall_secs=(None, "run.json・metrics.json に run の壁時計の欄が無い"),
                    llm_usd=(usd, ("metrics", f"iterations.{it}.arms.{arm}.{case}.usd")) if usd is not None
                    else (None, "metrics.json の usd が null（費用不明）"),
                    human_interventions=(None, "pilot の driver は人の操作を記録しない（4 軸の採点者は model:claude-fable-5-1 で人でない）"),
                    variant=f"v1 pilot 方式 {arm} {it}",
                    extras={"rubric_points_case": {"value": sum(scorer["points"][f"{case}/{arm}"].values()), "source": "tally",
                                                   "locator": f"scorers.{PILOT_SCORER}.points.{case}/{arm} の和（2 iteration をまとめた点）"},
                            "rubric_total_arm": {"value": scorer["totals"][arm], "source": "tally",
                                                 "locator": f"scorers.{PILOT_SCORER}.totals.{arm}（a {scorer['totals']['a']}）"}},
                    note="v1 の戦略層の評価器（方式 b・c）を pilot の時点の slice に当てた実 LLM の結果。rubric の合格線は満たさない（pilot-tally.json の judgement）。",
                ))
    return rows, excluded


def baseline():
    sim = r1_rows()
    lh, lh_sim_ex, lh_real_ex = lh_rows()
    pilot, pilot_ex = pilot_rows()
    return {
        "schema": SCHEMA,
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "note": "旧方式（old-v1-closeout）の基準。`metrics.py baseline` が既存の raw から作る。新方式（new）の row は無い。",
        "simulated": {"rows": sim + lh, "excluded": lh_sim_ex},
        "real_llm": {"rows": pilot, "excluded": lh_real_ex + pilot_ex},
    }


def cmd_baseline(out):
    doc = baseline()
    bad = problems(doc)
    for line in bad:
        print(f"violation: {line}")
    if bad:
        return 1
    Path(out).write_text(json.dumps(doc, ensure_ascii=False, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {out}: simulated {len(doc['simulated']['rows'])} rows、real_llm {len(doc['real_llm']['rows'])} rows")
    return 0


def main(argv):
    ap = argparse.ArgumentParser(prog="metrics.py", description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check").add_argument("file")
    c = sub.add_parser("compare")
    c.add_argument("file")
    c.add_argument("--section", required=True, choices=SECTIONS)
    sub.add_parser("baseline").add_argument("--out", required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "check":
            return cmd_check(a.file)
        if a.cmd == "compare":
            return cmd_compare(a.file, a.section)
        return cmd_baseline(a.out)
    except (Unreadable, KeyError, TypeError, ValueError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
