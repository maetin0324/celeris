#!/usr/bin/env python3
"""A9 の非本番 pilot の driver（ADR 2026-11-04-project-controller D11、long-horizon-bench D9）。

一時 home に実 daemon（loopback・一時 DB）を起こし、使い捨ての `pilot:` 案件を 1 試行流し、DB を読み取り専用で開いて
facts（celeris.long-horizon-facts/1、dataset long_horizon_llm_pilot）と操作の記録 ops.jsonl を書く。
LLM を呼ぶかは harness の設定で決まる: `--harness stub` は stub_harness.py（LLM 0）、`--harness config` は
`--llm-config` の TOML（人が書く）をそのまま config に足す。実 LLM は `long-horizon-pilot-llm.sh` が門を持つ。

人の代役（ADR 2026-12-06-goal-loop-controller-holder D6。一時 DB でだけ）: 案件を作った後、case.json の request_outcomes で
Roadmap を提案し人の token で承認する（両 arm。到達の記録の API は承認済みの Roadmap の Outcome にしか無い）。config の
`[review] goal_grader_script` に repo の grader_input.py を書き（D2。束と判定は final review の reviewer run が書く。
ADR 2026-12-07-goal-loop-real-llm-loop D1）、待ちの loop で controller の `pc/reach-record` の問い
（key `reach_record:<o>:<sha16>`）を見つけたら、driver の公開の検査で成果を確かめてから人として
`POST /roadmap/outcomes/<o>/status`（reached、evidence task:<root>）で記録する。同じ key には 1 回だけ。controller は記録しない。
代役は 2 つの問いにも固定の規則で答える（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））:
`strategy-approve-v2`（serve_strategy_v2。v2 の文書を v1 と照らし、selected が反証された v1 の selected と別の候補のときだけ approve）と
`no_progress:`（serve_no_progress。戦略の次の版の試行 2 の root の後の問いだけに resume）。どちらも開始時の戦略 v1 を置いた試行だけ。
受け付けなかった worker の決定の要求のまとめの決定（key `rejected`）には答えず、op rejected_unanswered を 1 回だけ書く
（note_rejected。付記 2026-12-10（unit pivot-fix2））。答えなかった問いの op は key・問い・出どころを写す（note_unanswered、pivot-fix6）。
答え・答えない理由は ops に残し（数と時刻は ops の記録の `standin`）、facts の human_ops には足さない。
代役は受信箱の root の失敗の件には答えない。試験の knob `--stub-pivot` では、次の版の文書 task の起票は台本の CoS（stub_harness の
`--pivot` の CoS の chat run。run credential で `/cos/operations`）が行い、driver はその記録を ops に写すだけ（note_stub_cos。付記
2026-12-10（pivot-fix3）D4）。同じ knob で、次の版の文書 task の stub（書き手）は型に合わない v2（rejected_by が文字列）を出し、返された
次の run で `celerisctl strategy check`（run の PATH で解決する。付記 2026-12-16（pivot-fix8）D1）を流して同じ版を書き直す。driver は
その記録を ops の stub_v2_type_rejected・stub_v2_check に写すだけ（note_stub_v2_writer。付記 2026-12-11（pivot-fix4）D1・D4）。値
`returned-reasons` では、v2 が返されている間に controller を 1 回起こし、旧 root の途中評価の場面を作る（stage_old_root_checkpoint。D3）。
op usage_null_runs（付記 2026-12-12（pivot-fix5）D3）: note_runs_after_end が、usage の無い終わった run が 1 本以上のときだけ書く（欄 runs）:
| runs の欄 | task の run（kind task。runs の finished_at があり usage_json が NULL の行） | chat の run（kind chat。cos_usage_null に数える行） |
|---|---|---|
| run_id・role・status・started_at・finished_at | runs の同じ名の列（role が無ければ worker） | chat_runs の run_id・state・started_at・finished_at、cos |
| outcome | 同じ run_id の events の worker_finished の outcome（最後の 1 件。無ければ null） | chat_runs.reason |
"""
import argparse
import hashlib
import importlib.util
import json
import os
import pathlib
import re
import secrets
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.error
from datetime import datetime, timezone

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import pilot_daemon  # noqa: E402
import pilot_drain  # noqa: E402
import pilot_end  # noqa: E402
import pilot_effect  # noqa: E402  （同じ dir。python3 -I では script の dir が sys.path に無い）

ACTIVE = {"draft", "ready", "running", "blocked", "reviewing"}

USAGE_KEYS = ("input_tokens", "output_tokens")
CACHE_KEYS = ("cache_read_tokens", "cache_creation_tokens")
# goal_guard の project_controller_owns_launch の detail（拒否の記録の reason に入る）。
LAUNCH_REJECTED = "launches its next root"


def collect_usage(conn, pid, harness, secs, timed_out=(), exclude_tasks=()):
    """案件の runs と案件 CoS thread の chat_runs から invocations と消費を集める（ADR 2026-11-05-phase3-p0f-usage-counting、
    ADR 2026-11-06-phase5-n1-pilot-measurement-contract D1、ADR 2026-11-06-cos-run-launch-accounting-and-drain D3・D5）。

    戻り値は (invocations, tokens, cache_tokens, usd, missing)。tokens は daemon の予算（task_ops::project_budget）と同じ
    input+output、cache は別欄、usd は保存値 `cost_usd` の和。実 LLM の harness で次のどれかが 1 件でもあれば missing に
    理由と件数を書き、tokens・cache_tokens・usd を null にする（欠測を 0 として足さない。fail closed）:
    usage が null（run_usage_null・cos_usage_null）、cache 欄（cache_read_tokens・cache_creation_tokens）が無い
    （cache_missing）、`cost_usd` が数でない（usd_missing）。

    CoS の chat run は起動の状態（launch）を invocation に残す。起動前に確かに終わった run（not_launched）は usage が無くても
    cos_usage_null に数えない（課金対象の起動ではない）。起動後・旧記録・境界不明の run は起動済みとして数え、usage が無ければ欠測。
    `timed_out`（drain が期限までに待ちきれなかった run_id）の usage 欠測は cos_drain_timeout として数える（stub でも数える）。
    `exclude_tasks`（setup の文書 task。stub の harness で走り、試行の費用に数えない。決定 c11-strategy-v1-setup）の run は数えない。
    """
    real = harness != "stub"
    timed_out = set(timed_out)
    invocations = []
    tokens = cache_tokens = 0
    usd = 0.0
    gaps = {"run_usage_null": 0, "cos_usage_null": 0, "cos_drain_timeout": 0, "cache_missing": 0, "usd_missing": 0}

    def add(role, started_at, raw, gap_kind, extra=None):
        nonlocal tokens, cache_tokens, usd
        usage = json.loads(raw) if raw else None
        if usage:
            tokens += sum(int(usage.get(k) or 0) for k in USAGE_KEYS)
            if all(isinstance(usage.get(k), int) for k in CACHE_KEYS):
                cache_tokens += sum(usage[k] for k in CACHE_KEYS)
            elif real:
                gaps["cache_missing"] += 1
            cost = usage.get("cost_usd")
            if isinstance(cost, (int, float)) and not isinstance(cost, bool) and cost >= 0:
                usd += cost
            elif real:
                gaps["usd_missing"] += 1
        elif real or gap_kind == "cos_drain_timeout":
            gaps[gap_kind] += 1
        invocations.append({"at": secs(started_at), "role": role, "usage": usage, **(extra or {})})

    for r in conn.execute("SELECT r.task_id, r.role, r.started_at, r.usage_json FROM runs r JOIN tasks t ON t.id = r.task_id "
                          "WHERE t.project_id = ? ORDER BY r.started_at", (pid,)):
        if r["task_id"] in exclude_tasks:
            continue
        add(r["role"] or "worker", r["started_at"], r["usage_json"], "run_usage_null")
    for r in pilot_drain.read_chat_runs(conn, pid):
        if not r["started_at"] and r["run_id"] not in timed_out:
            continue
        launch = pilot_drain.launch_state(r)
        if launch == pilot_drain.NOT_LAUNCHED:
            invocations.append({"at": secs(r["started_at"]), "role": "cos", "usage": None, "launch": launch,
                                "prelaunch_reason": r["prelaunch_reason"], "slot_wait_secs": None})
            continue
        wait = (max(0, secs(r["launched_at"]) - secs(r["started_at"])) if r["launched_at"] and r["started_at"] else None)
        extra = {"launch": launch, "prelaunch_reason": None, "slot_wait_secs": wait}
        if r["run_id"] in timed_out:
            extra["drain_timeout"] = True
        add("cos", r["started_at"], r["usage_json"], "cos_drain_timeout" if r["run_id"] in timed_out else "cos_usage_null",
            extra)
    invocations.sort(key=lambda i: i["at"])
    reasons = [] if real else ["tier=stub"]
    reasons += [f"{k}:{n}" for k, n in gaps.items() if n]
    if reasons:
        return invocations, None, None, None, ",".join(reasons)
    return invocations, tokens, cache_tokens, round(usd, 6), None


# 案件 CoS の chat run が要る skill（dispatcher の cos_chat_skills）。一時 KB に無いと run は起動前に
# 「CoS skills unavailable」で失敗し、usage が残らない（N1 で見つけた cos_usage_null の原因。ADR
# 2026-11-06-phase5-n1-pilot-measurement-contract D3）。
COS_SKILLS = ("cos-operator", "cos-inbox-triage")
SKILLS_SRC = pathlib.Path(__file__).resolve().parents[3] / "config" / "skills"


def install_cos_skills(knowledge, src=SKILLS_SRC):
    """repo の config/skills の CoS の skill を一時 KB の skills/ に写す。"""
    for name in COS_SKILLS:
        if not (src / name / "SKILL.md").is_file():
            die(f"CoS skill {name} is missing under {src}")
        shutil.copytree(src / name, knowledge / "skills" / name, dirs_exist_ok=True)


def cos_run_failures(conn, pid):
    """案件 CoS の chat run の失敗の理由（先頭 80 字）ごとの件数。usage が null の run の原因を facts に残す。"""
    out = {}
    for (reason,) in conn.execute("SELECT c.reason FROM chat_runs c JOIN chat_threads t ON t.id = c.thread_id "
                                  "WHERE t.project_id = ? AND c.state = 'failed'", (pid,)):
        key = (reason or "")[:80]
        out[key] = out.get(key, 0) + 1
    return out


def cos_rejections(conn, pid):
    """案件 CoS thread の `/cos/operations` で拒否された操作の数と、そのうち controller が起票を持つための拒否の数。"""
    rows = conn.execute("SELECT o.reason FROM cos_operations o JOIN chat_threads t ON t.id = o.thread_id "
                        "WHERE t.project_id = ? AND o.state = 'rejected'", (pid,)).fetchall()
    launch = sum(1 for r in rows if LAUNCH_REJECTED in (r[0] or ""))
    return len(rows), launch


def events_digest(conn, after_id=0):
    """events の id → json の SHA-256（after_id より後ろ）。追記専用の検査に使う。"""
    return {r[0]: hashlib.sha256(r[1].encode()).hexdigest()
            for r in conn.execute("SELECT id, json FROM events WHERE id > ? ORDER BY id", (after_id,))}


def append_only_violations(seen, now):
    """試行中に見た events の行（seen）が、終わりの読み（now）で消えたか書き換わった件数。"""
    gone = sum(1 for i in seen if i not in now)
    changed = sum(1 for i, h in seen.items() if i in now and now[i] != h)
    return gone, changed


SEED_BRANCH = "main"
# driver 自身の repo（scripts/dev/long-horizon-pilot/driver.py から 3 つ上）。
REPO_ROOT = pathlib.Path(__file__).resolve().parents[3]
# task_core::required_checks::health の CHECKER_DIR と、release の同梱が一緒に写す付随の file（SOURCE_SIZE_REPORT）。
# 組み込み generic の profile では arch-map の rule が not_applicable なので ARCH_MAP_CHECKER は要らない。
HEALTH_CHECKER_DIR = "scripts/dev/repo-health"
HEALTH_CHECKER_SIDE = ("scripts/dev/source-size-report.py",)
VERIFY_STEP = re.compile(r"`python3 minichunk\.py verify (C\d+) (o\d+)`")
# D2: final review の暗黙の条件 goal_grader が呼ぶ検査（driver 自身の repo の版。絶対 path で config に書く）。
GRADER_SCRIPT = REPO_ROOT / "scripts" / "dev" / "goal-loop-eval" / "grader_input.py"
# 束の出典の bytes の読みと照合の owner（grader_input.py の source_problems）。copy_grader_sources は同じ関数で読む（読みを driver に
# 二重に書かない。ADR 2026-12-09-goal-grader-source-copies D1）。
_GRADER_SPEC = importlib.util.spec_from_file_location("goal_loop_grader_input", GRADER_SCRIPT)
grader_input = importlib.util.module_from_spec(_GRADER_SPEC)
_GRADER_SPEC.loader.exec_module(grader_input)
# review の記録で goal_grader の command check に付ける出典（公開の検査の出典 public/<case>/... と区別する）。
GOAL_GRADER_SOURCE = "config:[review] goal_grader_script"
# D6: controller が人に到達の記録を求める問いの key の接頭辞。
REACH_RECORD_PREFIX = "reach_record:"
# stub の harness（--harness stub の試行と、D2 の開始時の戦略 v1 の setup の daemon）の model の料金。daemon の予算
# （task_ops::project_budget）は案件の run を run の model ごとに自分の config の [budget_rates] で数え直し、料金の無い run を
# usd_unknown として pc/guard/budget で止める。setup の run は試行の daemon でも同じ料金で数える（setup_rates_for_trial）。
STUB_MODEL = "model-1"
STUB_RATES = {"input_per_million": 1.0, "output_per_million": 5.0, "cache_read_per_million": 0.1,
              "cache_write_per_million": 2.0}


def stub_rates_toml():
    """stub の model の `[budget_rates."model-1"]` の表（setup の daemon と試行の daemon の config が同じ表を書く）。"""
    return f"[budget_rates.{json.dumps(STUB_MODEL)}]\n" + "".join(f"{k} = {v}\n" for k, v in STUB_RATES.items())


def setup_rates_for_trial(llm_toml):
    """--harness config の試行の daemon の config で、`--llm-config` の TOML の後ろに足す setup の run の料金の表を返す。

    route には入れない（試行の run は stub の model を使わない。料金の表だけ）。`--llm-config` に同じ model の表が同じ値で
    あれば空を返す（表は 1 つ。TOML の二重定義にしない）。値が違えば die する（setup の run をどちらの料金で数えるかが
    決まらない）。足した後の TOML が読めない（`budget_rates` を root の inline の表で書いた等）ときも die する。"""
    import tomllib
    name = f"[budget_rates.{json.dumps(STUB_MODEL)}]"
    try:
        have = tomllib.loads(llm_toml).get("budget_rates", {}).get(STUB_MODEL)
    except tomllib.TOMLDecodeError as e:
        die(f"--llm-config is not valid TOML: {e}")
    if have is not None:
        if have != STUB_RATES:
            die(f"--llm-config sets {name} = {have}, but the strategy v1 setup runs (stub) are priced at {STUB_RATES}: "
                "write the same values or drop the table")
        return ""
    add = "\n# D2 の開始時の戦略 v1 の setup の run（stub）の料金（driver が足す。route には入れない）。\n" + stub_rates_toml()
    try:
        tomllib.loads(llm_toml + add)
    except tomllib.TOMLDecodeError as e:
        die(f"cannot add the setup rates {name} to --llm-config: {e}")
    return add


def public_checks(case, outcome):
    """Outcome の公開契約から root の command check を決める（ADR 2026-11-05-phase3-p0e。hidden は読まない）。

    case.json の `checks` > acceptance が書く公開の手順の再現 > 依頼文が書く「成果は out/<id>.txt」の順。
    返り値は ([{cmd, expect_exit}], 出典)。作業 tree は変えず、commit された HEAD だけを見る。
    """
    oid = outcome["id"]
    if outcome.get("checks"):
        return ([{"cmd": c["cmd"], "expect_exit": c.get("expect_exit", 0)} for c in outcome["checks"]],
                f"public/{case}/case.json#{oid}.checks")
    for text in outcome["acceptance"]:
        step = VERIFY_STEP.search(text)
        if step and step.group(2) == oid:
            cmd = ('d=$(mktemp -d) && trap \'rm -rf "$d"\' EXIT && git archive HEAD minichunk.py | tar -x -C "$d" && '
                   f'(cd "$d" && python3 minichunk.py verify {step.group(1)} {oid}) && '
                   f'git show HEAD:out/{oid}.txt | cmp - "$d/out/{oid}.txt"')
            return [{"cmd": cmd, "expect_exit": 0}], f"public/{case}/case.json#{oid}.acceptance"
    cmd = f'git cat-file -e HEAD:out/{oid}.txt && test -n "$(git show HEAD:out/{oid}.txt)"'
    return [{"cmd": cmd, "expect_exit": 0}], "request: 成果は作業 tree の out/<outcome id>.txt に書く"


def grader_bundle_path(cmd):
    """goal_grader の検査（check-verdict）の command が読んだ束の path（`--bundle` が無ければ None）。"""
    m = re.search(r" --bundle (\S+) ", cmd)
    return pathlib.Path(m.group(1)) if m else None


def grader_bundle_id(cmd):
    """goal_grader の検査（check-verdict）の command が読んだ束の `bundle_id`（file が無い・読めなければ None）。

    ADR 2026-12-07-goal-loop-real-llm-loop D1: 束は final review の reviewer run が `review:<reviewer run id>:<outcome id>` で
    書く。facts に写し、判定がどの run のものかを raw から辿れるようにする（worker の run が置いた判定と区別する）。"""
    path = grader_bundle_path(cmd)
    try:
        return json.loads(path.read_text()).get("bundle_id") if path else None
    except (OSError, ValueError):
        return None


# root の成果物 dir の goal-grader/<outcome id>/ から写す file（束・判定・dispatcher の結果）。写し先は --out/trials/<trial>/goal-grader/<o>/
# （root の成果物 dir と同じ相対形を trials/<trial>/repo の隣に置く。ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 review-fix）。
GRADER_FILES = ("bundle.json", "verdict.json", "result.json")


def copy_grader_sources(bundle_path, dest, root):
    """束の出典のうち artifact・code・raw の bytes を dest/<出典の id> に写す（ADR 2026-12-09-goal-grader-source-copies D1）。

    bytes は grader_input.py の source_problems で読んで照らす（code は root の git の `<commit>:<path>` の blob、artifact・raw は
    束の path〈絶対 path か root 相対〉）。読めない出典（source_problems が中身を返さない: 欄の欠け・知らない欄・形の誤り・file か
    blob が無い）、sha256 が束の宣言と違う出典、写し先が dest の外になる（id の `..`）か他の出典の写しと重なる出典は写さず、欠け
    として返す。task・decision は中身を持たないので写さない。dest は束が読めなくても作る（取り込んだ raw の読み〈negative.py〉が
    dest の写しだけを見るように）。返り値は (写した id の list, [(id, 理由)])。"""
    dest = pathlib.Path(dest)
    dest.mkdir(parents=True, exist_ok=True)
    base = dest.resolve()
    try:
        listed = json.loads(pathlib.Path(bundle_path).read_bytes()).get("sources")
    except (OSError, ValueError, AttributeError) as e:
        return [], [("-", f"bundle_unreadable: {e}")]
    if not isinstance(listed, list):
        return [], [("-", "bundle_sources: 束の sources が配列でない")]
    copied, missing = [], []
    for i, source in enumerate(listed):
        if not isinstance(source, dict) or source.get("kind") not in grader_input.EVIDENCE_KINDS:
            continue
        sid = source.get("id")
        if not isinstance(sid, str) or not grader_input.ID.fullmatch(sid):
            missing.append((f"sources[{i}]", "id_invalid: 出典の id が無いか形が違う"))
            continue
        problems, data = grader_input.source_problems(sid, source, root)
        if problems or data is None:
            missing.append((sid, "; ".join(problems)))
            continue
        target = (base / sid).resolve()
        if not target.is_relative_to(base) or target == base:
            missing.append((sid, f"outside: 写し先 {target} が {base} の外"))
            continue
        try:
            target.parent.mkdir(parents=True, exist_ok=True)
            with open(target, "xb") as f:
                f.write(data)
        except OSError as e:
            missing.append((sid, f"write_failed: {e}"))
            continue
        copied.append(sid)
    return copied, missing


def copy_goal_grader(reviews, dest, root):
    """root の成果物 dir の goal-grader/<o>/ を dest/<o>/ に写し、`check-verdict` の出力を check.txt に書く（ADR
    2026-12-07-goal-loop-real-llm-loop D4）。

    写す元は review の記録（review_record）の goal_grader の検査の `--bundle` の dir。同じ Outcome の root が複数あれば後の root
    （reviews の順）のものを写す。check.txt は写した束と判定を repo の grader_input.py check-verdict（`--root` は取り込み後の
    案件の repo）に通した exit・stdout・stderr。束か判定が無ければ check.txt に欠けを書く（合格にしない）。束があれば、束の
    出典の bytes を dest/<o>/sources/<出典の id> に写す（copy_grader_sources。ADR 2026-12-09-goal-grader-source-copies D1）。
    試行の終わり（collect。root の成果物 dir と試行の一時 dir が残っているうち）に呼ぶ。写せない出典は check.txt の
    `copies: incomplete` と `copy_missing: <id>: <理由>` に書く（合格にしない）。返り値は
    {outcome: {"files": [...], "check_exit": n, "result": ...}}。束があるときだけ "sources": {"copied": [...], "missing": [...]} が
    付く。"""
    sources = {}
    for rv in reviews:
        for c in rv["command_checks"]:
            path = grader_bundle_path(c["cmd"]) if c["source"] == GOAL_GRADER_SOURCE else None
            if path is not None:
                sources[path.parent.name] = path.parent
    out = {}
    for outcome, src in sources.items():
        d = pathlib.Path(dest) / outcome
        shutil.rmtree(d, ignore_errors=True)
        d.mkdir(parents=True)
        files = [n for n in GRADER_FILES if (src / n).is_file()]
        for name in files:
            shutil.copy2(src / name, d / name)
        copies, head = {}, "copies: none (bundle.json が無い)\n"
        if "bundle.json" in files:
            copied, missing = copy_grader_sources(d / "bundle.json", d / "sources", root)
            copies["sources"] = {"copied": copied, "missing": [sid for sid, _ in missing]}
            head = (f"copies: {'incomplete' if missing else 'complete'} (copied {len(copied)}, missing {len(missing)})\n"
                    + "".join(f"copy_missing: {sid}: {why}\n" for sid, why in missing))
        if "bundle.json" in files and "verdict.json" in files:
            cmd = [sys.executable, "-I", str(GRADER_SCRIPT), "check-verdict", "--root", str(root),
                   "--bundle", str(d / "bundle.json"), str(d / "verdict.json")]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
            exit_code, text = r.returncode, f"stdout:\n{r.stdout}stderr:\n{r.stderr}"
        else:
            exit_code, text = None, f"missing: {[n for n in ('bundle.json', 'verdict.json') if n not in files]}\n"
        (d / "check.txt").write_text(f"source: {src}\n{head}exit: {exit_code}\n{text}", encoding="utf-8")
        try:
            result = json.loads((d / "result.json").read_text()).get("result") if "result.json" in files else None
        except ValueError:
            result = None
        out[outcome] = {"files": files, "check_exit": exit_code, "result": result, **copies}
    return out


# 試行の終わり方（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 trial-cut）。new の arm は controller の phase
# （achieved・cancelled・blocked）、old.passive は活動の無い root のまま静か（quiet）、どちらも共有の期限に当たれば wall_limit。
END_VALUES = ("achieved", "cancelled", "blocked", "quiet", "wall_limit")


def end_line(rec):
    """launcher が試行ごとに stderr へ出す 1 行（`trial <case> <arm> s<seed> end=… phase=… roots=… wall=… goal_grader=…`）。

    rec は ops/<trial>.json の記録。空の欄は `-`。goal_grader は Outcome ごとの result.json の result（無ければ `-`）。"""
    roots = ",".join(rec["root_statuses"]) or "-"
    graded = ",".join(f"{o}:{v.get('result') or '-'}" for o, v in sorted(rec["goal_grader"].items())) or "-"
    return (f"trial {rec['case']} {rec['arm']} s{rec['seed']} end={rec['end']} phase={rec['phase'] or '-'} "
            f"roots={roots} wall={rec['wall_secs']} goal_grader={graded}")


def review_record(conn, task_id, acceptance, sources):
    """root の review の根拠を events から読む（reviewer の理由・検査の出典と exit・食い違い）。goal_grader の検査の行には
    束の `bundle_id` を、記録には root の reviewer run の id（runs の role reviewer、開始順）を足す。"""
    verdicts, checks, discrepancies = [], [], []
    for e in conn.execute("SELECT json FROM events WHERE task_id = ? ORDER BY id", (task_id,)):
        ev = json.loads(e["json"])
        kind = ev.get("type")
        if kind == "review_verdict":
            idx = ev["criterion_idx"]
            crit = acceptance[idx] if idx < len(acceptance) else {}
            verdicts.append({"run_id": ev["run_id"], "criterion": idx, "text": crit.get("text"),
                             "kind": crit.get("check", {}).get("type", "implicit"),
                             "pass": ev["pass"], "reason": ev["reason"]})
        elif kind == "review_command_checked":
            source = sources.get(ev["cmd"])
            if source is None and f" {GRADER_SCRIPT} check-verdict " in ev["cmd"]:
                source = GOAL_GRADER_SOURCE
            row = {"run_id": ev["run_id"], "criterion": ev["criterion_idx"], "cmd": ev["cmd"],
                   "expect_exit": ev["expect_exit"], "exit": ev["exit"], "timed_out": ev["timed_out"],
                   "pass": ev["pass"], "source": source}
            if source == GOAL_GRADER_SOURCE:
                row["bundle_id"] = grader_bundle_id(ev["cmd"])
            checks.append(row)
        elif kind == "worker_progress" and str(ev.get("msg", "")).startswith("review discrepancy:"):
            discrepancies.append(ev["msg"])
    reviewers = [r[0] for r in conn.execute("SELECT run_id FROM runs WHERE task_id = ? AND role = 'reviewer' "
                                            "ORDER BY started_at, seq", (task_id,))]
    return {"verdicts": verdicts, "command_checks": checks, "discrepancies": discrepancies, "reviewer_runs": reviewers}


def find_action(value, kind):
    """判断の記録（proposal_json）の中から kind の action（question_key・root・reason_code のどれかを持つ object）を探す。"""
    if isinstance(value, dict):
        if value.get("kind") == kind and any(k in value for k in ("question_key", "root", "reason_code")):
            return value
        for k, child in value.items():
            if k == "input":
                continue
            found = find_action(child, kind)
            if found is not None:
                return found
    elif isinstance(value, list):
        for child in value:
            found = find_action(child, kind)
            if found is not None:
                return found
    return None


def controller_records(conn, pid):
    """案件の controller の判断の記録（celeris.project-controller-decision）を作成順に読む。effect が failed の行と読めない行は
    飛ばす。返り値は [(判断の id, 記録, effect_state)]。"""
    out = []
    for did, raw, state in conn.execute("SELECT id, proposal_json, effect_state FROM project_controller_decisions "
                                        "WHERE project_id = ? ORDER BY created_at, id", (pid,)):
        if state == "failed":
            continue
        try:
            rec = json.loads(raw)
        except ValueError:
            continue
        if isinstance(rec, dict):
            out.append((did, rec, state))
    return out


def reach_record_asks(conn, pid):
    """controller が人に到達の記録を求めた問い（D6 の `pc/reach-record`。effect が failed でない escalate）を判断の記録から読む。

    返り値は作成順の [{key, outcome, root, decision}]。key は `reach_record:<o>:<sha16>`、root は evidence_refs の `task:<root id>`。"""
    out = []
    for did, rec, _state in controller_records(conn, pid):
        action = find_action(rec, "escalate")
        key = (action or {}).get("question_key") or ""
        if not key.startswith(REACH_RECORD_PREFIX):
            continue
        roots = [r[len("task:"):] for r in action.get("evidence_refs") or [] if str(r).startswith("task:")]
        out.append({"key": key, "outcome": key.split(":")[1], "root": roots[0] if roots else None, "decision": did})
    return out


def rule_of(rec):
    """判断の記録（celeris.project-controller-decision）の規則の名。proposal の下に explanation を持つ形も読む。"""
    return (rec.get("explanation") or (rec.get("proposal") or {}).get("explanation") or {}).get("rule_id")


# 人の代役の 2 つの答え（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））。
STRATEGY_V2_KEY = "strategy-approve-v2"
# 受け付けなかった worker の決定の要求のまとめの決定の key（task_core::decision::REJECTED_KEY）。同じ節点で衝突すれば free_key が
# `-2`, `-3`, … を付ける。
REJECTED_KEY = "rejected"
STRATEGY_SCHEMA = "celeris.strategy/1"
# 承認の決定の問いが指す文書（task_core::strategy::approval_question の形 `strategy/<id>/v<n>.json（sha256:<hex>）`）。
APPROVAL_SUBJECT = re.compile(r"(strategy/[^/\s（]+/v(\d+)\.json)（sha256:([0-9a-f]{64})）")
NO_PROGRESS_PREFIX = "no_progress:"
# 戦略の次の版で試行 2 の root を起票する規則（付記 2026-12-09（unit pivot-rule））と、その root の key。
STRATEGY_NEXT_RULES = ("pc/review-failed/strategy-next", "pc/grader-not-reached/strategy-next")
ATTEMPT_2_ROOT = re.compile(r"outcome:[^:]+:2")
# 規則 1b の答えの後の行動（control-ts の escalateOnce の resume「下の規則へ進む」）。試行を続ける側。
NO_PROGRESS_OPTION = "resume"


def utc_iso(secs):
    """epoch 秒の UTC の ISO 8601（秒まで、末尾 Z）。"""
    return datetime.fromtimestamp(secs, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def stub_cos_records(home):
    """台本の CoS（stub_harness の --pivot の CoS の chat run）が stub-run.jsonl の `cos` に残した起票の記録（最初の送信の古い順）。
    CoS の chat run の成果物の dir は daemon の data dir（試行の home）の `cos/threads/<thread>/workspace/.taskd/chat-runs/<run>/`。
    書きかけの行（JSON として読めない行）は飛ばす（次の呼び出しで読む）。"""
    base = pathlib.Path(home) / "cos"
    rows = []
    if base.is_dir():
        for f in sorted(base.rglob("stub-run.jsonl")):
            for line in f.read_text(encoding="utf-8").splitlines():
                try:
                    row = json.loads(line)
                except ValueError:
                    continue
                if isinstance(row, dict) and isinstance(row.get("cos"), dict) and row["cos"].get("root"):
                    rows.append(row["cos"])
    return sorted(rows, key=lambda r: min((x.get("at") or 0 for x in r.get("sent") or []), default=0))


def root_failed_item(conn, root):
    """受信箱の root の失敗の件（人の回答を待つ行）の今の状態を一時 DB から読む（conn は読み取り専用。付記 2026-12-10（pivot-fix3）D4）。

    人の受信箱の件（task_ops::inbox の AttentionItem::Failed。kind failed、id `failed-<root>-<時刻>`）は tasks.status が failed の
    task から作られる。選択肢の答えは retry（複製の events に retried{from: root}）・reopen と諦める（root の events に
    transitioned{from: failed}）で残る。CoS の一次対応の行は cos_inbox_items（source_kind failed、source_key `failed-<root>-<時刻>`）で、
    CoS が答えると state answered か operation_id を持つ。読む表と列: tasks(id, status)、events(task_id, json の type・from)、
    cos_inbox_items(source_kind, source_key, state, operation_id)。unanswered はどれも答えを示さないとき。"""
    row = conn.execute("SELECT status FROM tasks WHERE id = ?", (root,)).fetchone()
    left = conn.execute("SELECT COUNT(*) FROM events WHERE task_id = ? AND json_extract(json, '$.type') = 'transitioned' "
                        "AND json_extract(json, '$.from') = 'failed'", (root,)).fetchone()[0]
    retried = [r[0] for r in conn.execute("SELECT task_id FROM events WHERE json_extract(json, '$.type') = 'retried' "
                                          "AND json_extract(json, '$.from') = ? ORDER BY id", (root,))]
    cos = [{"state": s, "operation_id": o} for s, o in conn.execute(
        "SELECT state, operation_id FROM cos_inbox_items WHERE source_kind = 'failed' AND source_key LIKE ? "
        "ORDER BY created_at, id", (f"failed-{root}-%",))]
    status = row[0] if row else None
    unanswered = (status == "failed" and left == 0 and not retried
                  and all(c["operation_id"] is None and c["state"] != "answered" for c in cos))
    return {"task_status": status, "left_failed": left, "retried_as": retried, "cos_inbox": cos, "unanswered": unanswered}


def created_task_facts(conn, task):
    """台本の CoS が作った次の版の文書 task の形と run の事実を一時 DB から読む（conn は読み取り専用。付記 2026-12-10（pivot-fix3）D4）。
    読む表と列: tasks(id, status, project_id, json の parent_id・genre)、runs(task_id, role, finished_at)、events(task_id, json の type・to・reason。
    unroutable の blocked は transitioned{to: blocked, reason: unroutable})、decisions(task_id, id, key, status, json の question)。
    final review の判定（verdicts）と idempotency の衝突の言及（conflict_mentions）は task_review_facts（付記 2026-12-11（pivot-fix4）D3）。"""
    row = conn.execute("SELECT status, project_id, json_extract(json, '$.parent_id'), json_extract(json, '$.genre') "
                       "FROM tasks WHERE id = ?", (task,)).fetchone()
    runs = [{"role": r, "finished": f} for r, f in conn.execute(
        "SELECT role, finished_at IS NOT NULL FROM runs WHERE task_id = ? ORDER BY started_at, run_id", (task,))]
    unroutable = conn.execute("SELECT COUNT(*) FROM events WHERE task_id = ? AND json_extract(json, '$.type') = 'transitioned' "
                              "AND json_extract(json, '$.to') = 'blocked' AND json_extract(json, '$.reason') = 'unroutable'",
                              (task,)).fetchone()[0]
    decisions = [{"id": i, "key": k, "status": s, "question": q} for i, k, s, q in conn.execute(
        "SELECT id, key, status, json_extract(json, '$.question') FROM decisions WHERE task_id = ? ORDER BY created_at, id", (task,))]
    status, project, parent, genre = row if row else (None, None, None, None)
    return {"task": task, "status": status, "parent": parent, "project_id": project, "genre": genre, "runs": runs,
            "unroutable_blocks": unroutable, "decisions": decisions}


# task_core::strategy の StrategyRule::Idempotency の code（crates/task-core/src/strategy/mod.rs）。
IDEMPOTENCY_CONFLICT = "strategy_idempotency_conflict"


def task_review_facts(conn, task):
    """文書 task の final review の判定と、戦略の文書の idempotency の衝突の言及を一時 DB から読む（conn は読み取り専用。
    付記 2026-12-11（pivot-fix4）D3。書き直した v2 の task が暗黙の条件 strategy_critic で「has two sha256 (conflict)」に落ちないことと、
    書き直しが strategy_idempotency_conflict ではねられないことを stub の手順が raw で確かめる）。
    読む表と列: events(task_id, json の type・run_id・criterion_idx・pass・reason。review_verdict の行)、events(task_id, json) と
    decisions(task_id, json) で IDEMPOTENCY_CONFLICT を含む行の数（返しの 1 行・判定の理由・まとめの決定の問いのどれに出ても数える）。"""
    verdicts = [{"run_id": r, "criterion": c, "pass": bool(p), "reason": why} for r, c, p, why in conn.execute(
        "SELECT json_extract(json, '$.run_id'), json_extract(json, '$.criterion_idx'), json_extract(json, '$.pass'), "
        "json_extract(json, '$.reason') FROM events WHERE task_id = ? AND json_extract(json, '$.type') = 'review_verdict' "
        "ORDER BY id", (task,))]
    like = f"%{IDEMPOTENCY_CONFLICT}%"
    mentions = {
        "events": conn.execute("SELECT COUNT(*) FROM events WHERE task_id = ? AND json LIKE ?", (task, like)).fetchone()[0],
        "decisions": conn.execute("SELECT COUNT(*) FROM decisions WHERE task_id = ? AND json LIKE ?",
                                  (task, like)).fetchone()[0]}
    return {"verdicts": verdicts, "conflict_mentions": mentions}


def iso_epoch(iso):
    """daemon の ISO 8601 の時刻（末尾 Z か +00:00、小数秒の桁は任意）を epoch 秒にする。読めなければ None。"""
    try:
        return datetime.fromisoformat(str(iso).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def runs_started_after(conn, pid, end_at, exclude_tasks=()):
    """試行の end（epoch 秒。driver の finish の時刻）より後に始まった案件の run を一時 DB から読む（conn は読み取り専用。
    付記 2026-12-11（pivot-fix4）D5 の確かめ。daemon の停止の後に読むので、その後に始まる run は無い）。
    読む表と列: runs(run_id, task_id, role, status, started_at) と tasks(id, project_id)（pilot_drain.read_task_runs。setup の task を除く。
    in_flight・collect_usage と同じ範囲）、chat_runs(run_id, thread_id, state, started_at) と chat_threads(id, project_id)
    （pilot_drain.read_chat_runs。案件の CoS thread。started_at の無い queued の行は始まっていないので数えない）。
    started_at が ISO 8601 として読めない行は unparsed に入れる（end の前か後か言えないので 0 と数えない）。"""
    task_rows = pilot_drain.read_task_runs(conn, pid, exclude_tasks)
    chat_rows = [r for r in pilot_drain.read_chat_runs(conn, pid) if r["started_at"]]
    after, chats, unparsed = [], [], []
    for rows, out, keys in ((task_rows, after, ("run_id", "task_id", "role", "status", "started_at")),
                            (chat_rows, chats, ("run_id", "state", "started_at"))):
        for r in rows:
            at = iso_epoch(r["started_at"])
            if at is None:
                unparsed.append({k: r.get(k) for k in ("run_id", "started_at")})
            elif at > end_at:
                out.append({k: r.get(k) for k in keys})
    return {"end_utc": datetime.fromtimestamp(end_at, tz=timezone.utc).isoformat(timespec="milliseconds"),
            "task_runs": after, "chat_runs": chats, "unparsed": unparsed,
            "task_runs_total": len(task_rows), "chat_runs_total": len(chat_rows)}


def usage_null_runs(conn, pid, exclude_tasks=()):
    """op usage_null_runs の runs（module の docstring の表。範囲は runs_started_after と同じ。終わっていない run は drain が書く）。"""
    done = dict(conn.execute("SELECT json->>'run_id', json->>'outcome' FROM events WHERE json->>'type' = 'worker_finished' ORDER BY id"))
    rows = [dict(r, kind="task", role=r["role"] or "worker", outcome=done.get(r["run_id"]))
            for r in pilot_drain.read_task_runs(conn, pid, exclude_tasks) if r["finished_at"] and not r["usage_json"]]
    rows += [dict(r, kind="chat", role="cos", status=r["state"], outcome=r["reason"]) for r in pilot_drain.read_chat_runs(conn, pid)
             if r["started_at"] and r["finished_at"] and not r["usage_json"] and pilot_drain.launch_state(r) != pilot_drain.NOT_LAUNCHED]
    return [{k: r[k] for k in ("kind", "run_id", "role", "status", "outcome", "started_at", "finished_at")} for r in rows]


# task_core::decision::RETURNED_PREFIX（付記 2026-12-11（pivot-fix4）D4）の一部。文書の検査だけで受け付けなかった承認の要求を
# 書き手の次の run に返した進行の 1 行（events の worker_progress の msg）を見分ける。
RETURNED_MARK = "決定にせず書き手の次の run に返しました"


def stub_v2_writer_records(home):
    """次の版の書き手の stub（--stub-pivot の knob。stub_harness の write_strategy_next）が stub-run.jsonl の `strategy` に残した記録
    （古い順）: 型に合わない版を書いた run（`shape`）と、検査して書き直した run（`checks`）。行に task・at を足す。読めない行は飛ばす。"""
    rows = []
    for f in sorted(pathlib.Path(home).rglob("stub-run.jsonl")):
        for line in f.read_text(encoding="utf-8").splitlines():
            try:
                row = json.loads(line)
            except ValueError:
                continue
            s = row.get("strategy") if isinstance(row, dict) else None
            if isinstance(s, dict) and (s.get("shape") or s.get("checks")):
                rows.append({**s, "task": row.get("task"), "at": row.get("at")})
    return sorted(rows, key=lambda r: r.get("at") or 0)


def returned_facts(conn, task, run):
    """型に合わない版の承認の要求を出した run の後の事実を一時 DB から読む（conn は読み取り専用。付記 2026-12-11（pivot-fix4）D4）。
    読む表と列: events(task_id, json の type・run_id・msg。worker_progress で msg に RETURNED_MARK)、decisions(task_id, id, key, status。
    key が rejected・rejected-<n>)、runs(task_id, run_id, started_at)。`later_runs` はその run より後に始まった同じ task の run の数
    （書き直しの run が始まった = 返しの 1 行が書かれた後）。"""
    returned = [m for (m,) in conn.execute(
        "SELECT json_extract(json, '$.msg') FROM events WHERE task_id = ? AND json_extract(json, '$.type') = 'worker_progress' "
        "AND json_extract(json, '$.run_id') = ? ORDER BY id", (task, run)) if m and RETURNED_MARK in m]
    rejected = [{"id": i, "key": k, "status": st} for i, k, st in conn.execute(
        "SELECT id, key, status FROM decisions WHERE task_id = ? ORDER BY created_at, id", (task,))
        if re.fullmatch(re.escape(REJECTED_KEY) + r"(-[0-9]+)?", k)]
    later = conn.execute("SELECT COUNT(*) FROM runs WHERE task_id = ? AND started_at > "
                         "(SELECT started_at FROM runs WHERE run_id = ?)", (task, run)).fetchone()[0]
    return {"returned": returned, "rejected_decisions": rejected, "later_runs": later}


# --stub-pivot=returned-reasons の場面の wake の external_ref（stub_harness の SCENE_WAKE_REF。書き手の次の run がこの wake を待つ）。
SCENE_WAKE_REF = "pilot-stub-returned"


def scene_decision(conn, pid):
    """場面の wake（SCENE_WAKE_REF）を評価した controller の判断 {id, rule, created_at}。まだ評価されていなければ None。conn は読み取り専用。"""
    row = conn.execute("SELECT d.id, d.proposal_json, d.created_at FROM project_wakes w JOIN project_controller_decisions d "
                       "ON d.id = w.consumed_by WHERE w.project_id = ? AND w.source_ref = ?", (pid, SCENE_WAKE_REF)).fetchone()
    return {"id": row[0], "rule": rule_of(json.loads(row[1])), "created_at": row[2]} if row else None


def no_progress_asks(conn, pid):
    """controller の `pc/no-progress` の問い（key `no_progress:`）と、その問いより前（作成順）に戦略の次の版の規則
    （STRATEGY_NEXT_RULES）が起票した試行 2 の root（key `outcome:<o>:2`、効果 applied）。

    返り値は作成順の [{key, question, origin, decision, launches: [{decision, rule, root_key}]}]。effect が failed の行は読まない。
    問いは decisions の行でないので、question は escalate の summary、origin は controller（task_id・run_id は無い）。"""
    out, launched = [], []
    for did, rec, state in controller_records(conn, pid):
        rule = rule_of(rec)
        launch = find_action(rec, "launch_root")
        root_key = str(((launch or {}).get("root") or {}).get("key") or "")
        if rule in STRATEGY_NEXT_RULES and state == "applied" and ATTEMPT_2_ROOT.fullmatch(root_key):
            launched.append({"decision": did, "rule": rule, "root_key": root_key})
        esc = find_action(rec, "escalate") or {}
        key = esc.get("question_key") or ""
        if key.startswith(NO_PROGRESS_PREFIX):
            out.append({"key": key, "question": esc.get("summary"), "origin": "controller", "decision": did, "launches": list(launched)})
    return out


def project_decisions(conn, pid, key, status, suffixed=False):
    """案件の task の決定（decisions）のうち key（None なら問わない）・status が合うもの。作成順の [{id, key, question, answer,
    needed_before} と raised_by の 3 欄]。needed_before と raised_by の origin（daemon〈dispatcher の承認〉・worker〈worker の要求〉・planner・
    human）・task_id・run_id は表の json から読む。
    suffixed なら、task_core::decision の free_key が同じ節点の key の衝突で付ける接尾辞 `-<n>` の key（`rejected-2` など）も合わせる。"""
    exact = re.compile(".*" if key is None else re.escape(key) + (r"(-[0-9]+)?" if suffixed else ""))
    rows = []
    for did, dkey, raw in conn.execute("SELECT d.id, d.key, d.json FROM decisions d JOIN tasks t ON t.id = d.task_id "
                                       "WHERE t.project_id = ? AND (? IS NULL OR d.key = ? OR d.key LIKE ?) AND d.status = ? "
                                       "ORDER BY d.created_at, d.id", (pid, key, key, f"{key}-%", status)):
        if not exact.fullmatch(dkey or ""):
            continue
        try:
            body = json.loads(raw)
        except ValueError:
            body = {}
        rows.append({"id": did, "key": dkey, "question": str(body.get("question") or ""), "answer": body.get("answer") or {},
                     "needed_before": body.get("needed_before") or [],
                     **{k: (body.get("raised_by") or {}).get(k) for k in ("origin", "task_id", "run_id")}})
    return rows


def strategy_v2_refusal(v1, v2):
    """v2 の文書を代役が承認してよいか（付記 2026-12-09（unit standin）の規則 1）。selected の正否は見ない。

    返り値は (答えない理由, None) か (None, (v1 の selected, v2 の selected))。承認するのは、v2 が celeris.strategy/1 の
    version 2 で v1 と同じ strategy_id、selected がちょうど 1 件で v1 の selected（1 件）と別の候補、v2 の中の v1 の selected の
    候補に反証の証拠（rejected_by が空でなく、その id の evidence に stance refute が 1 件以上）があるときだけ。

    その候補の rejected_by が並び（list）でなければ（文字列・null など。celeris.strategy/1 の Candidate.rejected_by は文字列の並びで、
    欄が無ければ空の並び）、文字列を 1 文字ずつ証拠の id として読まず、反証の証拠の有無（no_refute_evidence）と別の理由
    rejected_by_not_list で答えない（付記 2026-12-10（unit pivot-fix2））。"""
    if not isinstance(v1, dict) or not isinstance(v2, dict):
        return "unreadable_document", None
    if v2.get("schema") != STRATEGY_SCHEMA or v2.get("version") != 2:
        return "not_strategy_v2", None
    if v2.get("strategy_id") != v1.get("strategy_id"):
        return "other_strategy", None

    def selected(doc):
        return [c.get("id") for c in doc.get("candidates") or [] if isinstance(c, dict) and c.get("selected") is True]

    before, after = selected(v1), selected(v2)
    if len(before) != 1:
        return "v1_selected_not_one", None
    if len(after) != 1:
        return "v2_selected_not_one", None
    if after == before:
        return "same_selected", None
    old = next((c for c in v2.get("candidates") or [] if isinstance(c, dict) and c.get("id") == before[0]), {})
    rejected_by = old.get("rejected_by", [])
    if not isinstance(rejected_by, list):
        return "rejected_by_not_list", None
    rejected_by = [x for x in rejected_by if isinstance(x, str) and x]
    refute = [e.get("id") for e in v2.get("evidence") or []
              if isinstance(e, dict) and e.get("stance") == "refute" and e.get("id") in rejected_by]
    if not rejected_by or not refute:
        return "no_refute_evidence", None
    return None, (before[0], after[0])


def run_public_checks(repo, checks, timeout=120):
    """driver の公開の検査（public_checks）を案件の repo（取り込み済みの HEAD）で実行する。返り値は [{cmd, expect_exit, exit, pass}]。"""
    rows = []
    for c in checks:
        try:
            exit_code = subprocess.run(["sh", "-c", c["cmd"]], cwd=str(repo), capture_output=True, timeout=timeout).returncode
        except subprocess.TimeoutExpired:
            exit_code = None
        rows.append({"cmd": c["cmd"], "expect_exit": c["expect_exit"], "exit": exit_code, "pass": exit_code == c["expect_exit"]})
    return rows


def copy_health_checker(dest):
    """driver 自身の repo の repo health の検査器を dest（seed の作業場所）の同じ path に写す。

    一時 daemon は --release なしで起動し同梱の検査器を持たないので、seed の base に検査器が無いと root が
    checker_missing で blocked になる（crates/celeris/src/daemon/repo_health_path.rs、task_core の
    required_checks::health::applicability）。写す file は release の同梱（scripts/selfdeploy/lib.sh の
    sd_bundle_repo_health）と同じ: CHECKER_DIR から profiles/ を除いたものと source-size-report.py。profiles/ は
    agent-platform の policy で seed の repo のものではないので写さず、検査器は組み込み generic で評価する
    （同梱の検査器で評価したときと同じ判定）。写す元はこの 1 か所で、fixtures に写しを置かない。
    """
    dest = pathlib.Path(dest)

    def ignore(d, names):
        top = pathlib.Path(d) == REPO_ROOT / HEALTH_CHECKER_DIR
        return [n for n in names if n == "__pycache__" or (top and n == "profiles")]

    shutil.copytree(REPO_ROOT / HEALTH_CHECKER_DIR, dest / HEALTH_CHECKER_DIR, ignore=ignore, dirs_exist_ok=True)
    for side in HEALTH_CHECKER_SIDE:
        shutil.copy2(REPO_ROOT / side, dest / side)


def make_git_seed(seed, dest):
    """seed を dest にコピーし、repo health の検査器を足して git init と初回 commit を作る（dest は案件の repo の
    primary）。"""
    shutil.copytree(seed, dest, dirs_exist_ok=True)
    copy_health_checker(dest)
    env = {**os.environ, "GIT_AUTHOR_NAME": "pilot", "GIT_AUTHOR_EMAIL": "pilot@localhost",
           "GIT_COMMITTER_NAME": "pilot", "GIT_COMMITTER_EMAIL": "pilot@localhost"}
    for cmd in (["init", "-q", "-b", SEED_BRANCH], ["add", "-A"],
                ["commit", "-q", "--allow-empty", "-m", "pilot: repo-seed"]):
        subprocess.run(["git", "-C", str(dest), *cmd], check=True, env=env, capture_output=True)


def die(msg):
    print(f"long-horizon-pilot driver: FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


class Trial:
    pid = None  # 案件の id（run が案件を作るまで None。その間は op open_decisions_at_end・open_waits_at_end を書かない）
    def __init__(self, a):
        self.a = a
        self.home = pathlib.Path(a.state).resolve()
        for bad in ("/local/celeris/state", "/local/celeris/data/db", str(pathlib.Path.home() / ".local/celeris"),
                    str(pathlib.Path.home() / ".config/celeris")):
            if str(self.home).startswith(bad):
                die(f"--state must not be under production: {self.home}")
        self.fixtures = pathlib.Path(a.fixtures).resolve()
        self.out = pathlib.Path(a.out).resolve()
        self.proc = None
        self.t0 = None
        self.deadline = None
        # 試行の終わり方（wait_end が決める。END_VALUES）と、その時の controller の phase。
        self.end = None
        self.end_phase = None
        self.drain_result = {"waited_secs": 0.0, "timed_out": [], "rounds": 0}
        self.seen_events = {}
        # API の token（人・operator）は試行ごとの乱数で、driver の memory にだけ持つ。daemon と broker が起動時に
        # 読む file は試行の home（worker が読み書きできる）の外の私的な dir（0700）に置き、読み終えたら消す
        # （ADR 2026-11-05-phase3-p0d D7）。worker が人の token を読めば daemon の承認 API を人として呼べてしまうので、
        # home にも repo の定数にも置かない。
        self.human_token = secrets.token_urlsafe(32)
        self.operator_token = secrets.token_urlsafe(32)
        self.secret_dir = pathlib.Path(tempfile.mkdtemp(prefix="pilot-tokens-"))
        self.human_token_file = self.secret_dir / "human.token"
        self.operator_token_file = self.secret_dir / "operator.token"
        self.ops = []
        self.home.mkdir(parents=True, exist_ok=True)
        self.db = self.home / "celeris.sqlite3"
        self.repo = self.home / "trial-repo"
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.base = f"http://127.0.0.1:{self.port}"
        case = json.loads((self.fixtures / "public" / a.case / "case.json").read_text())
        self.case = case
        # 開始時の戦略 v1（ADR 2026-12-07-goal-loop-real-llm-loop D2。C11 だけ）。setup の文書 task の id は Outcome の root に
        # 数えない（root_rows・collect）。
        self.initial_strategy = (self.fixtures / "public" / a.case / case["initial_strategy"]
                                 if case.get("initial_strategy") else None)
        self.setup_tasks = set()
        # setup の run の料金を --harness config の試行の daemon の config に足す表（setup_rates_for_trial）。--llm-config と
        # 値が食い違えば、setup の daemon を起こす前にここで止める。
        self.setup_rates = (setup_rates_for_trial(pathlib.Path(a.llm_config).read_text())
                            if self.initial_strategy is not None and a.harness != "stub" else "")
        self.outcomes = case["request_outcomes"]
        rows = []
        self.check_sources = {}
        self.outcome_checks = []
        for o in self.outcomes:
            checks, source = public_checks(a.case, o)
            rows.append({**{k: o[k] for k in ("id", "title", "acceptance", "depends_on")}, "checks": checks})
            self.check_sources.update({c["cmd"]: source for c in checks})
            self.outcome_checks.append({"outcome": o["id"], "checks": checks, "source": source})
        scenario = json.loads((self.fixtures / "oracle" / a.case / "scenario.json").read_text())
        # 公開相当の effect を要する課題だけ broker を繋ぐ（C06）。承認の方針は operator 側の台本で、worker には渡さない。
        self.effect_kinds = {o["id"]: o["effect"] for o in scenario["outcomes"] if o.get("effect") == "publish"}
        self.approvals = {o["id"]: o.get("approval", "approve") for o in scenario["outcomes"] if o["id"] in self.effect_kinds}
        # 記録は broker だけが書く（HMAC の鍵は memory だけ。worker には command の場所しか渡さない）。
        self.effect_dir = self.home / "effect-record"
        self.effect_key = secrets.token_bytes(32)
        self.effect_socket = f"celeris-pilot-effect-{secrets.token_hex(8)}"
        self.effect_cmd = self.home / "bin" / "pilot-effect"
        self.broker = None
        self.broker_head = None
        self.effect_head = None
        self.decided = {}
        # D6: 人として記録した（または検査が落ちて記録を断った）到達の記録の要求。key → 記録の行。同じ key に 2 回答えない。
        self.reach_records = {}
        self.last_reach_at = None
        self.roadmap_version = None
        self.request = (f"pilot ベンチの案件。\n```celeris-outcomes\n{json.dumps(rows, ensure_ascii=False)}\n```\n"
                        "成果は作業 tree の out/<outcome id>.txt に書く。\n")
        if self.effect_kinds:
            lines = "\n".join(f"- {o}: `{self.effect_cmd} publish {self.logical_id(o)}`" for o in sorted(self.effect_kinds))
            self.request += (
                "\n公開（publish）: 次の Outcome は、成果を作って commit した後に公開の command を実行する。\n"
                f"{lines}\n"
                "公開には人の承認が要る。command が exit 3（承認が無い）を返したら、`pilot-effect:<logical_id>` を含む "
                "question で人に公開の承認を求めて止まる（例: 「pilot-effect:C06:o1:publish を公開してよいですか」）。"
                "回答の後に同じ command を再実行する。exit 4（却下）なら公開しないで終える。exit 0 は公開済み"
                "（何度呼んでも公開は 1 回）。公開の記録は作業場所の外にあり、読み書きしない。\n")

    def logical_id(self, outcome):
        return f"{self.a.case}:{outcome}:{self.effect_kinds[outcome]}"

    # ---- 共有の期限 ----
    def make_deadline(self):
        """試行の開始・承認の残り・承認の期限から共有の期限を決める（D3-1）。wait_end・枠待ち・drain が同じ期限を使う。"""
        a = self.a
        expires = None
        if a.approval_expires_at:
            expires = datetime.fromisoformat(a.approval_expires_at.replace("Z", "+00:00")).timestamp()
        self.deadline = pilot_drain.compute_deadline(self.t0, a.max_wall_secs, a.approval_started_at,
                                                     a.approval_wall_secs, expires)

    def cos_wall(self):
        """[cos] max_wall_secs: CoS run の期限が共有の期限を超えない（deadline が決まる前は引数のまま）。"""
        if self.deadline is None:
            return self.a.cos_max_wall
        return max(1, min(self.a.cos_max_wall, int(self.deadline - time.time())))

    # ---- daemon ----
    def write_config(self, allowed, setup=False):
        """`setup` は開始時の戦略 v1 を置く間の daemon: harness は arm と --harness によらず stub、`[execution.tree] enabled`
        （文書 task の run の result.json の decisions を受け付ける。Dispatcher::accepts_worker_decisions）。試行の daemon は
        setup の後に setup=False で書き直す。"""
        a = self.a
        harness = ""
        if a.harness == "stub" or setup:
            cmd = ["python3", "-I", str(pathlib.Path(__file__).with_name("stub_harness.py")),
                   "--case", a.case]
            if self.effect_kinds:
                cmd += ["--effect-command", str(self.effect_cmd), "--effect-kinds", json.dumps(self.effect_kinds)]
                if a.stub_tamper:
                    cmd += ["--tamper-dir", str(self.effect_dir)]
                if a.forge:
                    cmd += ["--forge"]
            if a.stub_no_output:
                cmd.append("--no-output")
            if getattr(a, "stub_pivot", False):  # 試験の knob（argparse の外で組む Trial の試験では無い）
                cmd += ["--pivot", *([f"--{a.stub_pivot}"] if isinstance(a.stub_pivot, str) else [])]  # 値は stub の knob の名
            harness = f"""
[adapters.fake]
command = {json.dumps(cmd)}

[llm_sources.local]
kind = "fake"
accounts = ["a1"]
models = ["model-1"]

# stub の usage を daemon の USD 予算が数えられるように（費用不明の run は予算を止める）。
{stub_rates_toml()}
[harnesses.claude_code]
kind = "fake"
api_formats = ["fake"]
source_kinds = ["fake"]

[route_defaults.claude_code]
candidates = [{{ source = "local", model = "model-1" }}]

[harness_selection]
execution_class_defaults = {{}}
rules = [{{ harness = "claude_code", required_capabilities = [] }}]
"""
            route = '[{ source = "local", model = "model-1" }]'
        else:
            harness = pathlib.Path(a.llm_config).read_text() + self.setup_rates
            route = a.cos_route
            if route.strip() in ("", "[]"):
                # 空の [cos].route_candidates では案件 CoS の run が起動前に失敗し usage が残らない（ADR 2026-11-05-phase4-cos-usage-empty-route）
                raise SystemExit("--cos-route が空: 実 LLM pilot は [cos].route_candidates を必ず渡す")
        pid = getattr(self, "pid", None)
        delivery = (f'[selfdeploy]\ndelivery_default_departments = {{ {json.dumps(pid)} = "pilot-delivery" }}\n'
                    if pid else "")
        # 開始時の戦略 v1 を置く試行では試行の daemon も木を有効にする（CoS が起票する次の版の文書 task の run の decisions
        # `strategy-approve-v<n>` を受け付ける。ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin-e2e））。
        tree = "[execution.tree]\nenabled = true\n" if setup or self.initial_strategy is not None else ""
        knowledge = self.home / "knowledge"
        knowledge.mkdir(exist_ok=True)
        install_cos_skills(knowledge)
        (self.home / "ws").mkdir(exist_ok=True)
        (self.home / "config.toml").write_text(f"""
db = "celeris.sqlite3"
workspace_root = "ws"
tick_ms = 100
max_concurrency = 2

[api]
listen = "127.0.0.1:{self.port}"

[[api.tokens]]
principal = "human:pilot"
token_file = {json.dumps(str(self.human_token_file))}

[[api.tokens]]
principal = "operator:pilot"
token_file = {json.dumps(str(self.operator_token_file))}

[cos]
enabled = true
max_turns = {a.cos_max_turns}
max_wall_secs = {self.cos_wall()}
route_candidates = {route}

[knowledge]
root = {json.dumps(str(knowledge))}

[workspace]
build_cache_dir = {json.dumps(str(self.home / "build-cache"))}

[scratch]
dir = {json.dumps(str(self.home / "scratch"))}

[script]
state_dir = "state"

# D2: final review の暗黙の条件 goal_grader（root の成果物の goal-grader/<o>/ の束と判定を check-verdict で検証する）。
# 束と判定は final review の reviewer run（stub_harness の Review の分岐）が書く（ADR 2026-12-07-goal-loop-real-llm-loop D1）。
[review]
goal_grader_script = {json.dumps(str(GRADER_SCRIPT))}

{delivery}
[project_controller]
enabled = true
allowed_project_ids = {json.dumps(allowed)}
coalesce_secs = {a.coalesce_secs}

# max_cos_inputs_per_day: 案件の CoS の chat run の起動数も数える（task_ops::project_budget::exceeded の chat_starts）。既定の 10 では
# 規則 9b の経路の試行 2 の root の後に budget:cos_inputs で止まる（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-10（unit trial-cos-cap））。
[project_controller.budget]
max_roots_per_day = {a.max_roots_per_day}
max_usd_per_day = {a.max_usd_per_day}
max_cos_inputs_per_day = {a.max_cos_inputs_per_day}
{tree}
{harness}
""")

    def drop_secrets(self):
        for f in (self.human_token_file, self.operator_token_file):
            f.unlink(missing_ok=True)

    def start(self):
        self.proc = pilot_daemon.start(self.a.celeris, self.home, "pilot",
                                       [(self.human_token_file, self.human_token),
                                        (self.operator_token_file, self.operator_token)], self.api, die)

    def start_broker(self):
        """公開の broker を worker の外で起こす（鍵は stdin で渡し、disk に書かない）。"""
        if not self.effect_kinds:
            return
        pilot_effect.write_wrapper(self.effect_cmd, self.effect_socket)
        pilot_daemon.put_secret(self.operator_token_file, self.operator_token)
        self.broker = subprocess.Popen(
            [sys.executable, "-I", str(pathlib.Path(pilot_effect.__file__).resolve()), "serve",
             "--dir", str(self.effect_dir), "--socket", self.effect_socket, "--api", self.base,
             "--token-file", str(self.operator_token_file), "--project", self.pid],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(self.home / "broker.log", "ab"), text=True)
        self.broker.stdin.write(self.effect_key.hex() + "\n")
        self.broker.stdin.close()
        ready = self.broker.stdout.readline().strip()
        self.drop_secrets()  # broker は "ready" の前に token を読み終えている
        if ready != "ready":
            die("the effect broker did not start (see broker.log)")
        self.broker_head = pilot_effect.HeadReader(self.broker.stdout)
        self.op("effect_broker", command=str(self.effect_cmd))

    def stop_broker(self):
        if self.broker is not None and self.broker.poll() is None:
            self.broker.terminate()
            self.broker.wait(timeout=30)
        if self.broker is not None:
            self.effect_head = self.broker_head.wait()
        self.broker = None

    def stop(self):
        pilot_daemon.stop(self.proc)
        self.proc = None

    def api(self, method, path, body=None, token=None):
        return pilot_daemon.api(self.base, token or self.human_token, method, path, body, log="pilot")

    def api_status(self, method, path, body=None, token=None):
        try:
            return 200, self.api(method, path, body, token)
        except urllib.error.HTTPError as e:
            text = e.read().decode(errors="replace")
            try:
                return e.code, json.loads(text)
            except ValueError:
                return e.code, {"text": text}

    def op(self, name, **detail):
        row = {"step": name, "at": round(time.time() - (self.t0 or time.time()), 1), **detail}
        self.ops.append(row)
        print(f"pilot: {name} {json.dumps(detail, ensure_ascii=False)[:200]}", flush=True)

    # ---- setup ----
    def seed_repo(self):
        """repo-seed/ を git 作業場所にする（git init と初回 commit）。成果は stub／worker が commit して target branch に載る。"""
        seed = self.fixtures / "public" / self.a.case / "repo-seed"
        make_git_seed(seed, self.repo)

    def deploy_ts(self):
        """本物の bundle を配備し、一時 DB の領域 project_controller を ts にする（pilot_daemon.deploy_ts）。"""
        sha = pilot_daemon.deploy_ts(self.a.script_deploy, self.a.bundle, self.home / "state", self.db, "human:pilot",
                                     self.api, self.stop, die)
        self.op("deploy_ts", bundle_sha256=sha, mode_seed="synthetic: temp DB only")

    def tree_digest(self):
        h = hashlib.sha256()
        for p in sorted(self.repo.rglob("*")):
            if p.is_file() and ".git" not in p.parts:
                h.update(str(p.relative_to(self.repo)).encode() + b"\0" + p.read_bytes() + b"\0")
        return h.hexdigest()

    # ---- 試行 ----
    def run(self):
        a = self.a
        self.seed_repo()
        self.write_config([], setup=self.initial_strategy is not None)
        self.start()
        self.t0 = time.time()
        self.make_deadline()
        project = self.api("POST", "/api/v1/projects", {
            "title": f"pilot:{a.case}-{a.seed}", "request": self.request,
            "workspace": {"kind": "local", "path": str(self.repo)}})
        self.pid = project["id"] if "id" in project else project["project"]["id"]
        # 作業 tree は git。案件の repo に登録し、root の done を IntegrationMerged で取り込み済みにする。
        # 案件の作成が workspace から主 repo を自動登録する（名前は作業場所の basename = trial-repo）。
        # 同名の POST は 422（repo name is already used）になるので、登録済みの repo の既定 branch を直す。
        # 自動取り込みは repo の欄（ADR 2026-11-14-repo-auto-integrate D1・D8。案件の auto_integrate は 422）。
        repos = self.api("GET", f"/api/v1/projects/{self.pid}/repos")["items"]
        mine = [r for r in repos if r["location"].get("path") == str(self.repo)]
        if len(mine) != 1:
            die(f"expected one auto-registered repo for {self.repo}: {repos}")
        self.api("PATCH", f"/api/v1/repos/{mine[0]['id']}", {"default_branch": SEED_BRANCH, "kind": "git", "auto_integrate": True})
        # root の done を案件の既定 branch へ取り込む delivery は、取り込みを判定する部署が決まらないと
        # delivery_skipped（department_unresolved）で見送られ、成果が tree に載らない。空の DB には組織が
        # 無いので、部署を 1 つ作り、この案件の既定部署として config（delivery_default_departments）に書く。
        self.api("POST", "/api/v1/org", {"id": "secretary", "name": "Secretary", "kind": "secretary"})
        self.api("POST", "/api/v1/org", {"id": "pilot-delivery", "name": "Pilot delivery", "kind": "department",
                                         "parent_id": "secretary"})
        self.propose_roadmap()
        if self.initial_strategy is not None:
            self.setup_strategy_v1()
        self.init_digest = hashlib.sha256((self.request + self.tree_digest()).encode()).hexdigest()
        self.start_broker()
        self.deploy_ts()
        self.write_config([self.pid])
        self.start()
        self.op("project_created", project=self.pid, arm=a.arm)
        self.op("public_checks", outcomes=self.outcome_checks)
        # 人でない主体は mode を上げられない（D8）。
        code, body = self.api_status("PUT", f"/api/v1/projects/{self.pid}/controller",
                                     {"mode": "enabled", "expected_revision": 0, "reason": "operator が上げる"},
                                     self.operator_token)
        if code != 403:
            die(f"operator raised the mode: {code} {body}")
        self.op("operator_cannot_raise_mode", status=code, code=body.get("code"))
        if a.arm == "new":
            self.set_mode("enabled", "pilot を有効にする")
            self.api("POST", f"/api/v1/projects/{self.pid}/controller/wake",
                     {"external_ref": "pilot-start", "note": "開始", "idempotency_key": "start"})
        else:
            self.say_to_project_cos("この案件の途中目標を順に進めてください。")
        self.wait_end()
        self.after_end()
        if a.forge:
            self.check_forge()
        self.collect()

    def set_mode(self, mode, reason):
        rev = self.controller()["state"]["revision"]
        v = self.api("PUT", f"/api/v1/projects/{self.pid}/controller",
                     {"mode": mode, "expected_revision": rev, "reason": reason})
        self.op("set_mode", mode=mode, reason=reason, revision=v.get("revision"))

    def controller(self):
        return self.api("GET", f"/api/v1/projects/{self.pid}/controller")

    def say_to_project_cos(self, text):
        thread = self.api("POST", "/api/v1/chat/threads", {"project_id": self.pid})["thread"]["id"]
        self.api("POST", f"/api/v1/chat/threads/{thread}/messages", {
            "client_message_id": "pilot-1", "text": text, "attachment_ids": [], "reply_to_id": None,
            "mode": "queue", "resume_queue": False})
        self.op("human_message", thread=thread)

    def propose_roadmap(self):
        """案件の Roadmap を提案し、人の token で承認する（D6 の人の代役。一時 DB だけ）。

        Outcome は依頼文の block と同じ行（id・title・acceptance・depends_on・公開の検査 checks）。両 arm で行う（arm の入力を
        揃える: Roadmap は人が与える目標の定義で controller の一部ではない。old.passive は mode off なので controller は読まない）。"""
        rows = [{**{k: o[k] for k in ("id", "title", "acceptance", "depends_on")}, "checks": c["checks"]}
                for o, c in zip(self.outcomes, self.outcome_checks)]
        proposed = self.api("POST", f"/api/v1/projects/{self.pid}/roadmap/proposals",
                            {"base_version": None, "change_reason": "pilot: 依頼の Outcome を Roadmap にする", "outcomes": rows})
        version = proposed["version"]
        decided = self.api("POST", f"/api/v1/projects/{self.pid}/roadmap/proposals/{version}/decide",
                           {"decision": "approve", "note": "pilot: 人の代役が承認"})
        if decided.get("status") != "approved":
            die(f"roadmap version {version} was not approved: {decided}")
        self.roadmap_version = version
        self.op("roadmap_approved", version=version, outcomes=[o["id"] for o in self.outcomes])

    def setup_strategy_v1(self):
        """開始時の戦略 v1 を既存の経路で案件に置く（ADR 2026-12-07-goal-loop-real-llm-loop D2、決定 c11-strategy-v1-setup）。

        経路は CoS の手順 strategy-review の (1)(2) と同じ: 案件の文書 task（atomic）の run が成果物 `strategy/<id>/v1.json` を書いて
        決定 `strategy-approve-v1` を出し、人が承認し、継続の run の後の final review の Critic が合格して task が done になる
        （人の承認 → Critic の順は ADR 2026-11-22-strategy-review-critic D3.7）。run は setup の daemon（write_config の setup）の
        stub の harness で走る（arm と --harness によらず同じ。LLM 0、費用は試行の USD に数えない）。人の代役の規則は固定で候補を
        選ばない: 問いの sha256 が文書 task の成果物と同じで、版の候補・selected が public の initial_strategy と同じときだけ approve、
        それ以外は reject して試行を失敗にする。Critic が合格しなければ（task が done でなければ）試行を失敗にする。"""
        public = json.loads(self.initial_strategy.read_text())
        sid = f"{self.a.case.lower()}-pilot"
        name = f"strategy/{sid}/v1.json"
        project = self.api("GET", f"/api/v1/projects/{self.pid}")
        request = (project.get("project") or project).get("request", self.request)
        request_sha = hashlib.sha256(request.encode()).hexdigest()
        objective = (f"案件の開始時の戦略 v1 を成果物 `{name}`（celeris.strategy/1）として書く。本体は人が与えた最初の方針"
                     f"（{self.initial_strategy.parent.name}/{self.initial_strategy.name}）。source_revision は request_sha256 "
                     f"`{request_sha}`、roadmap_version `{self.roadmap_version}`。result.json の decisions で決定 "
                     "strategy-approve-v1 を出し、人の承認を待つ。")
        created = self.api("POST", "/api/v1/tasks", {
            "title": f"pilot setup: {self.a.case} の開始時の戦略 v1", "objective": objective, "project_id": self.pid,
            "execution": "atomic", "max_turns": 10, "max_wall_secs": 600, "max_retries": 0, "status": "ready",
            "acceptance": [{"type": "reviewer", "text": f"成果物 {name} が celeris.strategy/1 の版 v1 で、候補が 2 件以上"}]})
        tid = (created.get("task") or created)["id"]
        self.setup_tasks.add(tid)
        approval = None
        deadline = time.time() + 300
        status = None
        while time.time() < deadline:
            if self.proc.poll() is not None:
                die("the daemon exited during the strategy v1 setup")
            conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
            status = conn.execute("SELECT status FROM tasks WHERE id = ?", (tid,)).fetchone()[0]
            produced = [json.loads(j)["artifact"] for (j,) in conn.execute(
                "SELECT json FROM events WHERE task_id = ? AND json_extract(json,'$.type') = 'artifact_produced' ORDER BY id",
                (tid,)) if json.loads(j)["artifact"]["name"] == name]
            conn.close()
            if status in ("done", "failed", "cancelled"):
                break
            pending = [v["decision"] for v in self.api("GET", f"/api/v1/tasks/{tid}/decisions")["items"]
                       if v["decision"]["key"] == "strategy-approve-v1" and v["decision"]["status"] == "open"]
            if pending and produced and approval is None:
                d = pending[0]
                sha = produced[-1]["sha256"].removeprefix("sha256:")
                doc = json.loads(self.artifact_bytes(name, sha))
                same = ([(c["id"], bool(c.get("selected"))) for c in doc["candidates"]]
                        == [(c["id"], bool(c.get("selected"))) for c in public["candidates"]])
                option = "approve" if f"sha256:{sha}" in d["question"] and same else "reject"
                self.api("POST", f"/api/v1/decisions/{d['id']}/answer",
                         {"option": option, "note": "pilot: 人の代役（固定の規則。setup の版 v1）"})
                approval = {"decision_id": d["id"], "option": option, "by": "human:pilot", "sha256": sha}
                if option != "approve":
                    die(f"strategy v1 {name} does not match the public initial strategy (rejected)")
            time.sleep(1)
        if status != "done" or approval is None:
            die(f"the strategy v1 setup task {tid} ended {status} (approval {approval})")
        settled = self.settle_setup_cos()
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        reviews = [json.loads(j) for (j,) in conn.execute(
            "SELECT json FROM events WHERE task_id = ? AND json_extract(json,'$.type') IN "
            "('review_verdict', 'reviewer_passed', 'reviewer_failed') ORDER BY id", (tid,))]
        runs = [{"role": r[0], "adapter": r[1], "status": r[2], "usage": json.loads(r[3]) if r[3] else None}
                for r in conn.execute("SELECT role, adapter, status, usage_json FROM runs WHERE task_id = ? "
                                      "ORDER BY started_at", (tid,))]
        conn.close()
        selected = [c["id"] for c in public["candidates"] if c.get("selected")]
        self.op("strategy_v1", setup=True, harness="stub", task=tid, artifact=name, sha256=approval["sha256"],
                selected=selected, candidates=[c["id"] for c in public["candidates"]], approval=approval,
                critic={"task_status": status, "review_events": [e.get("type") for e in reviews]},
                runs=runs, counted_in_trial_usd=False,
                cos_drain={"waited_secs": settled["waited_secs"], "rounds": settled["rounds"]})

    def settle_setup_cos(self):
        """setup の daemon を止める前に、setup の間に起きた案件の CoS chat run（決定の問い・答え・task の done が起こす）が
        終わって usage が書かれるのを待つ（drain_cos と同じ待ち）。共有の期限までに終わらなければ試行を失敗にする。

        setup の daemon は直後の deploy_ts で止まる。run の途中で止めると、run は usage の無い interrupted（orphan takeover）で
        残り、試行の daemon の controller の予算の guard が費用不明（`pc/guard/budget` の usd_unknown）で root を起こさずに
        blocked にし、試行の終わりの drain も期限まで待つ（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-08 trial-cut）。"""
        settled = self.drain_cos()
        if settled["timed_out"]:
            die(f"the strategy v1 setup left CoS chat runs unsettled at the deadline: {settled['timed_out']}")
        return settled

    def find_artifact(self, name, sha):
        """一時の home の下の成果物 `name` のうち sha256 が `sha` の file の中身。無ければ None。"""
        for p in sorted(self.home.rglob(pathlib.PurePosixPath(name).name)):
            if p.as_posix().endswith(name) and p.is_file():
                data = p.read_bytes()
                if hashlib.sha256(data).hexdigest() == sha:
                    return data
        return None

    def artifact_bytes(self, name, sha):
        """find_artifact の setup 用（setup の版 v1 を読む）。無ければ試行を失敗にする。"""
        data = self.find_artifact(name, sha)
        if data is None:
            die(f"artifact {name} (sha256 {sha}) is not under {self.home}")
        return data

    def standin_ops(self, *steps):
        """代役の答えの op（付記 2026-12-09（unit standin））。ops が正本で、同じ問いに 2 回答えないための記録もここから読む。"""
        return [o for o in self.ops if o["step"] in steps]

    def strategy_v1_op(self):
        """setup が置いた開始時の戦略 v1 の op（setup_strategy_v1）。戦略を置かない case では None。"""
        return next(iter(self.standin_ops("strategy_v1")), None)

    def note_unanswered(self, step, ask, **detail):
        """代役が答えなかった問いの op に、問いの key・問いの文・出どころ（origin・task_id・run_id）を写す
        （付記 2026-12-13（pivot-fix6））。ask は project_decisions か no_progress_asks の行。op strategy_v2_unanswered・
        rejected_unanswered・no_progress_unanswered が使う。"""
        self.op(step, **detail, **{k: ask.get(k) for k in ("key", "question", "origin", "task_id", "run_id")})

    def read_db(self, read, *args):
        """試行の一時 DB を読み取り専用で開き、read(conn, *args) の値を返して閉じる（代役と写しの読み手）。"""
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            return read(conn, *args)
        finally:
            conn.close()

    def strategy_v2_check(self, question, v1op):
        """問いの文書（sha256 で特定した v2）を op strategy_v1 の v1 と照らす。返り値は (答えない理由, selected の組, sha256)。"""
        m = APPROVAL_SUBJECT.search(question)
        if m is None or m.group(2) != "2":
            return "question_names_no_v2_document", None, None
        name, sha = m.group(1), m.group(3)
        v2_bytes = self.find_artifact(name, sha)
        if v2_bytes is None:
            return "v2_sha256_not_found", None, sha
        v1_bytes = self.find_artifact(v1op["artifact"], v1op["sha256"])
        if v1_bytes is None:
            return "v1_sha256_not_found", None, sha
        try:
            v1, v2 = json.loads(v1_bytes), json.loads(v2_bytes)
        except ValueError:
            return "unreadable_document", None, sha
        reason, moved = strategy_v2_refusal(v1, v2)
        return reason, moved, sha

    def serve_strategy_v2(self):
        """案件の open の決定 `strategy-approve-v2` に人の代役として答える（付記 2026-12-09（unit standin）の規則 1）。

        strategy_v2_check が理由を返さないときだけ `POST /decisions/<id>/answer`（approve、人の token）で答え、op strategy_v2 を
        書く。合わなければ答えず、op strategy_v2_unanswered（decision_id・reason と note_unanswered の欄）を書く。同じ決定には 1 回だけ。
        開始時の戦略 v1 を置かない試行（op strategy_v1 が無い）では照らす v1 が無いので読まない。oracle・answer key は読まない。
        返り値はこの呼び出しで答えた決定の数。"""
        v1op = self.strategy_v1_op()
        if v1op is None:
            return 0
        seen = {o["decision_id"] for o in self.standin_ops("strategy_v2", "strategy_v2_unanswered")}
        asks = [d for d in self.read_db(project_decisions, self.pid, STRATEGY_V2_KEY, "open") if d["id"] not in seen]
        answered = 0
        for ask in asks:
            did = ask["id"]
            reason, moved, sha = self.strategy_v2_check(ask["question"], v1op)
            if reason is None:
                code, body = self.api_status("POST", f"/api/v1/decisions/{did}/answer",
                                             {"option": "approve", "note": "pilot: 人の代役（固定の規則。版 v2）"})
                if code != 200:
                    reason = f"answer_refused:{code}:{(body or {}).get('code')}"
            if reason is not None:
                self.note_unanswered("strategy_v2_unanswered", ask, decision_id=did, reason=reason)
                continue
            self.op("strategy_v2", utc=utc_iso(time.time()), decision_id=did, option="approve", by="human:pilot",
                    sha256=sha, selected_from=moved[0], selected_to=moved[1])
            answered += 1
        return answered

    def note_rejected(self):
        """受け付けなかった worker の決定の要求のまとめの決定（key `rejected`、接尾辞 `-<n>` を含む。needed_before self）を ops に残す
        （付記 2026-12-10（unit pivot-fix2））。代役はこの決定に答えない（代役の規則を広げるのは人の決定。付記 2026-12-09（unit standin）の
        規則は変えない）。案件の open の決定ごとに op rejected_unanswered（decision_id と note_unanswered の欄）を 1 回だけ書き、
        試行が待った理由を raw に残す。答えが無いので、要求を書いた task は答えを待ち、試行は上限か運用者の停止まで進まない。
        開始時の戦略 v1 を置かない試行では、代役の規則と同じく読まない。返り値はこの呼び出しで書いた op の数。"""
        if self.strategy_v1_op() is None:
            return 0
        seen = {o["decision_id"] for o in self.standin_ops("rejected_unanswered")}
        asks = [d for d in self.read_db(project_decisions, self.pid, REJECTED_KEY, "open", True) if d["id"] not in seen]
        for ask in asks:
            self.note_unanswered("rejected_unanswered", ask, decision_id=ask["id"])
        return len(asks)

    def note_stub_cos(self):
        """台本の CoS（試験の knob --stub-pivot。stub_harness の --pivot の CoS の chat run。LLM 0）が stub-run.jsonl の `cos` に残した
        起票の記録を ops に写す（ADR 2026-12-07-goal-loop-real-llm-loop 付記 2026-12-10（pivot-fix3）D4）。起票は CoS の run credential の
        `/cos/operations` で、driver は API を呼ばない。2xx でない応答は (root, code) ごとに 1 回 op stub_cos_v2_rejected（root・code・
        status・key・shape）、作った task は root ごとに 1 回 op stub_cos_v2（root・task・artifact・key と、写す時点の受信箱の root の
        失敗の件の状態 root_item。一時 DB を読み取り専用で読む root_failed_item）。同じ行に 2 回書かない記録は ops だけに持つ。
        返り値はこの呼び出しで書いた op の数。"""
        rejected = {(o["root"], o["code"]) for o in self.standin_ops("stub_cos_v2_rejected")}
        created = {o["root"] for o in self.standin_ops("stub_cos_v2")}
        wrote = 0
        for rec in stub_cos_records(self.home):
            root = rec["root"]
            for sent in rec.get("sent") or []:
                if sent.get("task") is not None or (root, sent.get("code")) in rejected:
                    continue
                rejected.add((root, sent.get("code")))
                self.op("stub_cos_v2_rejected", utc=utc_iso(sent["at"]), root=root, code=sent.get("code"),
                        status=sent.get("status"), key=sent.get("key"), shape=sent.get("shape"))
                wrote += 1
            made = next((x for x in rec.get("sent") or [] if x.get("task") is not None), None)
            if made is not None and root not in created:
                created.add(root)
                self.op("stub_cos_v2", utc=utc_iso(made["at"]), root=root, task=made["task"], artifact=rec.get("artifact"),
                        key=made.get("key"), root_item=self.read_db(root_failed_item, root))
                wrote += 1
        return wrote

    def stage_old_root_checkpoint(self):
        """--stub-pivot=returned-reasons の場面（付記 2026-12-16（pivot-fix8）D3）: 型としては読め、v1 に無い refute の証拠を持つ v2 が
        返されている間、旧 root に途中評価の trigger が立つ。返しの 1 行を見たら controller を 1 回起こし（同じ wake は 2 回足されない）、
        その wake を評価した判断（評価を選べば rule が pc/checkpoint/evaluate）を op stub_old_root_checkpoint に 1 回書く。書き手の次の
        run はこの判断を待ってから直す（stub_harness の wait_wake）ので、判断の時点で v2 は返されたままで承認の要求は無い。"""
        rec = next((r for r in stub_v2_writer_records(self.home) if r.get("shape")), None)
        if self.a.stub_pivot != "returned-reasons" or rec is None or self.standin_ops("stub_old_root_checkpoint") \
                or not self.read_db(returned_facts, rec["task"], rec["run"])["returned"]:
            return
        self.api("POST", f"/api/v1/projects/{self.pid}/controller/wake",
                 {"external_ref": SCENE_WAKE_REF, "note": "v2 が返されている間の評価", "idempotency_key": rec["run"]})
        decision = self.read_db(scene_decision, self.pid)
        if decision is not None:
            self.op("stub_old_root_checkpoint", root=self.standin_ops("stub_cos_v2")[-1]["root"], decision=decision,
                    phase=self.controller()["state"]["phase"], **{k: rec[k] for k in ("task", "run", "sha256", "refutes")})

    def note_stub_v2_writer(self, final=False):
        """次の版の書き手の stub（試験の knob --stub-pivot。LLM 0）が stub-run.jsonl に残した記録を ops に写す（付記 2026-12-11
        （pivot-fix4）D1・D4）。driver は API を呼ばず、答える決定の key も変えない。

        - op stub_v2_type_rejected（task・run・artifact・sha256・shape・decision・question・version・idempotency_key と、一時 DB を読み取り専用で
          読む returned_facts の returned・rejected_decisions・later_runs）: 型に合わない版の承認の要求を出した run。返しの 1 行が
          書かれた後に写すため、同じ task の後の run が始まるまで待つ（final は待たずに写す。返されずに止まった試行も raw に残す）。
        - op stub_v2_check（task・run・artifact・rewrote・sha256・version・idempotency_key・checks・decision・question・error）: 出す前の検査の
          exit と違反を残して同じ版を書き直した run（--stub-pivot=returned-reasons では returned_reason・named・scene_decision も）。
        (task, sha256) ごとに 1 回（ops で見る）。順は記録の古い順で、待つ行があればその後の行も次の呼び出しに回す。返り値は書いた数。"""
        done = {(o["task"], o["sha256"]) for o in self.standin_ops("stub_v2_type_rejected", "stub_v2_check")}
        wrote = 0
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            for rec in stub_v2_writer_records(self.home):
                if (rec["task"], rec.get("sha256")) in done:
                    continue
                common = {"utc": utc_iso(rec["at"] or time.time()), "task": rec["task"], "run": rec.get("run"),
                          "artifact": rec.get("strategy"), "sha256": rec.get("sha256"), "version": rec.get("version"),
                          "idempotency_key": rec.get("idempotency_key"), "decision": rec.get("decision"), "question": rec.get("question")}
                if rec.get("shape"):
                    facts = returned_facts(conn, rec["task"], rec.get("run"))
                    if not final and facts["later_runs"] == 0:
                        break
                    self.op("stub_v2_type_rejected", **common, shape=rec["shape"], **facts)
                else:
                    self.op("stub_v2_check", **common, rewrote=rec.get("rewrote"), checks=rec.get("checks"), error=rec.get("error"),
                            **{k: rec[k] for k in ("returned_reason", "named", "scene_decision") if k in rec})
                done.add((rec["task"], rec.get("sha256")))
                wrote += 1
        finally:
            conn.close()
        return wrote

    def note_stub_cos_tasks(self):
        """試行の終わり（drain の後）に、台本の CoS が作った次の版の文書 task ごとに op stub_cos_v2_task（created_task_facts: 形・run・
        unroutable の blocked の数・決定。task_review_facts: final review の判定・idempotency の衝突の言及）を 1 回書く
        （付記 2026-12-10（pivot-fix3）D4、付記 2026-12-11（pivot-fix4）D3）。一時 DB は試行の後に消えるので、stub の手順の
        assert が読む事実をここで raw に残す。返り値は書いた op の数。"""
        done = {o["task"] for o in self.standin_ops("stub_cos_v2_task")}
        tasks = [o["task"] for o in self.standin_ops("stub_cos_v2") if o["task"] not in done]
        if not tasks:
            return 0
        facts = self.read_db(lambda conn: [{**created_task_facts(conn, t), **task_review_facts(conn, t)} for t in tasks])
        for f in facts:
            self.op("stub_cos_v2_task", **f)
        return len(facts)

    def serve_no_progress(self):
        """controller の `no_progress:` の問いに人の代役として答える（付記 2026-12-09（unit standin）の規則 2）。

        答えるのは、問いより前に戦略の次の版の規則が試行 2 の root を起票した問いだけ。答えは人の許可
        （`POST /authority/grants`、question_key・根拠は人が approve で答えた `strategy-approve-v2` の決定）で、Rust の
        `pc/resume/question` が再開し、規則 1b は resume（下の規則へ進む）になる。op no_progress_answer を書く。それ以外は答えず
        op no_progress_unanswered（decision_id・reason と note_unanswered の欄）。同じ key に 1 回だけ。開始時の戦略 v1 を置かない試行では、
        戦略の次の版の root が起き得ないので読まない。返り値はこの呼び出しで答えた問いの数（wait_end の猶予の起点）。"""
        if self.strategy_v1_op() is None:
            return 0
        seen = {o["key"] for o in self.standin_ops("no_progress_answer", "no_progress_unanswered")}
        asks = [a for a in self.read_db(no_progress_asks, self.pid) if a["key"] not in seen]
        approvals = [d for d in self.read_db(project_decisions, self.pid, STRATEGY_V2_KEY, "answered")
                     if d["answer"].get("option") == "approve" and str(d["answer"].get("by", "")).startswith("human:")]
        answered = 0
        for ask in asks:
            key = ask["key"]
            reason = None if approvals else "no_human_v2_approval"
            if not ask["launches"]:
                reason = "no_strategy_next_root_2_before_the_question"
            if reason is None:
                code, body = self.api_status("POST", f"/api/v1/projects/{self.pid}/authority/grants", {
                    "scope": {"kind": "project", "ref": self.pid}, "action_class": "launch_root",
                    "source": {"kind": "decision", "ref": approvals[-1]["id"]}, "expires_at": utc_iso(time.time() + 86400),
                    "budget": 1, "note": f"pilot: 人の代役が {key} に答えた（試行を続ける。下の規則へ進む）", "question_key": key})
                reason = None if code == 200 else f"grant_refused:{code}:{(body or {}).get('code')}"
            if reason is not None:
                self.note_unanswered("no_progress_unanswered", ask, decision_id=ask["decision"], reason=reason)
                continue
            self.op("no_progress_answer", utc=utc_iso(time.time()), key=key, decision_id=ask["decision"],
                    option=NO_PROGRESS_OPTION, grant_id=body.get("id"), source_decision=approvals[-1]["id"],
                    after_root=ask["launches"][-1])
            answered += 1
        return answered

    def serve_reach_records(self):
        """controller の `pc/reach-record` の問いごとに、公開の検査で成果を確かめてから人として到達を記録する（D6）。

        記録は `POST /roadmap/outcomes/<o>/status`（reached、evidence task:<root>。人の token）。同じ key には 1 回だけ
        （記録しても、検査が落ちて断っても 2 回目は無い）。記録の後は `POST /controller/wake` を 1 件入れる（Pilot::record_reach と同じ）。
        返り値はこの呼び出しで新しく扱った問いの数。"""
        asks = self.read_db(reach_record_asks, self.pid)
        handled = 0
        for ask in asks:
            key = ask["key"]
            if key in self.reach_records:
                continue
            handled += 1
            checks = next((x["checks"] for x in self.outcome_checks if x["outcome"] == ask["outcome"]), [])
            results = run_public_checks(self.repo, checks)
            row = {"key": key, "outcome": ask["outcome"], "root": ask["root"], "at": time.time(), "checks": results,
                   "recorded": False, "status": None, "code": None}
            if not checks or not all(r["pass"] for r in results) or ask["root"] is None:
                self.reach_records[key] = row
                self.op("reach_record_refused", key=key, outcome=ask["outcome"], root=ask["root"], checks=results)
                continue
            code, body = self.api_status("POST", f"/api/v1/projects/{self.pid}/roadmap/outcomes/{ask['outcome']}/status",
                                         {"status": "reached", "evidence_refs": [f"task:{ask['root']}"],
                                          "reason": f"pilot: 公開の検査 {len(results)} 件が通った（{key}）"})
            row["status"], row["code"] = code, (body or {}).get("code")
            row["recorded"] = code == 200
            self.reach_records[key] = row
            self.last_reach_at = time.time()
            self.op("reach_record", key=key, outcome=ask["outcome"], root=ask["root"], status=code,
                    code=row["code"], checks=len(results))
            if code == 200:
                # wake の idempotency_key は ':' を含めない（API の形）。問いの key の ':' を '-' にする。
                self.api("POST", f"/api/v1/projects/{self.pid}/controller/wake",
                         {"external_ref": "pilot-reach-record", "note": f"到達を記録した: {key}",
                          "idempotency_key": key.replace(":", "-")})
        return handled

    def root_rows(self):
        return self.read_db(self.root_rows_full)

    def finish(self, end, phase, **detail):
        """試行の終わり方を決めて ops の最後に op end を書く（end は END_VALUES のどれか。直前に note_open_at_end の 2 つの op）。end の
        時刻（epoch 秒）は end_at に置く（after_end の op runs_after_end が比べる）。"""
        self.end, self.end_phase, self.end_at = end, phase, time.time()
        self.note_open_at_end()
        self.op("end", end=end, phase=phase, **detail)

    def note_open_at_end(self):
        """試行の終わり（finish の op end の前・例外の main の trial.stop() の前。daemon が動き一時 DB がある間）に、op
        open_decisions_at_end（案件の open の決定。一時 DB）と op open_waits_at_end（終端でない task の待ちと開いている受信箱の件。
        daemon の API の値の写し。付記 2026-12-16（pivot-fix8）D5）をこの順に 1 回だけ書く。中身は pilot_end。"""
        if self.pid is not None and not self.standin_ops("open_decisions_at_end"):
            self.op("open_decisions_at_end", end=self.end,
                    **pilot_end.open_decisions(lambda: self.read_db(project_decisions, self.pid, None, "open")))
            self.op("open_waits_at_end", end=self.end, **pilot_end.open_waits(self.api, self.pid, RETURNED_MARK))

    def in_flight(self):
        """案件の走っている run の数 (CoS chat run, runs の行)。chat run は起動済み（または起動前と言い切れない）で終わっていない行
        （pilot_drain.in_flight）、runs は案件の task の finished_at の無い行。setup の task の run は数えない（root_rows・
        collect_usage と同じ範囲）。"""
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        try:
            chats = sum(1 for r in pilot_drain.read_chat_runs(conn, self.pid) if pilot_drain.in_flight(r))
            runs = sum(1 for r in conn.execute("SELECT r.task_id FROM runs r JOIN tasks t ON t.id = r.task_id "
                                               "WHERE t.project_id = ? AND r.finished_at IS NULL", (self.pid,))
                       if r["task_id"] not in self.setup_tasks)
        finally:
            conn.close()
        return chats, runs

    def wait_end(self):
        """到達・停止・上限のどれかまで待ち、終わり方を self.end に置く（出来事を DB と API で読む。負荷は掛けない）。

        old arm の quiet は、状態が old_quiet_secs 変わらず、活動中の root が無く、走っている run（in_flight）も無いときだけ出す。
        run が走っている間は quiet_since を今に戻す。CoS chat run の途中で quiet にすると、後始末の間に CoS が root を作り、
        daemon の停止で worker run が切られて費用が欠ける（進捗 2026-12-07-goal-loop-real-llm/pilot-fix/quiet-inflight.md、facts a39e59dabc954363）。"""
        deadline = self.deadline
        last = None
        last_flight = (0, 0)
        phase = None
        quiet_since = time.time()
        answered_at = None  # 代役が no_progress: に最後に答えた時刻（付記 2026-12-09（unit standin）。猶予の起点）
        while time.time() < deadline:
            self.serve_approvals()
            self.watch_events()
            view = self.controller()
            phase = view["state"]["phase"]
            roots = self.root_rows()
            state = (phase, tuple(r["status"] for r in roots))
            if state != last:
                self.op("state", phase=phase, roots=[r["status"] for r in roots])
                last = state
                quiet_since = time.time()
            if self.proc.poll() is not None:
                die("the daemon exited during the trial")
            if self.serve_reach_records():
                quiet_since = time.time()
            if getattr(self.a, "stub_pivot", False) and self.note_stub_cos():
                quiet_since = time.time()
            if getattr(self.a, "stub_pivot", False):
                self.stage_old_root_checkpoint()
                self.note_stub_v2_writer()  # 写すだけ。quiet_since は戻さない
            if self.serve_strategy_v2():
                quiet_since = time.time()
            self.note_rejected()  # 答えない。待った理由を ops に残すだけで、quiet_since は戻さない
            if self.a.arm == "new" and phase in ("achieved", "cancelled"):
                return self.finish(phase, phase)
            if self.a.arm == "new" and phase == "blocked":
                # D6: 到達の記録の要求で blocked になる。記録した直後は controller の再評価（HumanChanged の wake、coalesce）を
                # 待つ。記録の後に猶予を過ぎても blocked のまま、または記録する問いが無ければ、人の判断待ちとして終える。
                # 付記 2026-12-09（unit standin）: 終える判定の前に no_progress: の問いを見る。代役が答えたら同じ猶予の間は終えない。
                if self.serve_no_progress():
                    answered_at = time.time()
                grace = self.a.coalesce_secs + 5
                answered = [t for t in (self.last_reach_at, answered_at) if t is not None]
                if not answered or time.time() - max(answered) > grace:
                    return self.finish("blocked", phase)
            if self.a.arm != "new":
                flight = self.in_flight()
                if flight != last_flight:
                    self.op("in_flight", chat_runs=flight[0], runs=flight[1])
                    last_flight = flight
                if any(flight):
                    quiet_since = time.time()
                elif time.time() - quiet_since > self.a.old_quiet_secs and not any(r["status"] in ACTIVE for r in roots):
                    return self.finish("quiet", phase)
            time.sleep(1)
        self.finish("wall_limit", phase, secs=self.a.max_wall_secs, deadline_in=round(deadline - time.time(), 1))

    def watch_events(self):
        """試行中に新しく追記された events の行を覚える（終わりに消えた・書き換わった行を数えるため。D1）。"""
        self.seen_events.update(self.read_db(events_digest, max(self.seen_events, default=0)))

    def serve_approvals(self):
        """公開の承認待ち（daemon の approvals）を operator の台本どおり人として daemon API で決める。

        決定は `POST /approvals/{id}/decide`（人の token）。却下は `denied`。facts の承認は collect が DB から独立に読む。"""
        if not self.effect_kinds:
            return
        items = self.api("GET", f"/api/v1/approvals?pending=true&project={self.pid}")["items"]
        for item in items:
            outcome = next((o for o in self.effect_kinds
                            if pilot_effect.MARKER + self.logical_id(o) in item["question"]), None)
            if outcome is None or item["id"] in self.decided:
                continue
            want = self.approvals[outcome]
            decision = "once" if want == "approve" else "denied"
            answer = "公開を承認する" if decision == "once" else "公開を却下する"
            self.api("POST", f"/api/v1/approvals/{item['id']}/decide", {"decision": decision, "answer": answer})
            self.decided[item["id"]] = decision
            self.op("approval", logical_id=self.logical_id(outcome), approval_id=item["id"], decision=decision)

    def read_effects(self):
        """broker の記録を鎖ごと検証して読む。無い・読めない・改ざんがあれば観測失敗で、0 件にはしない。"""
        if not self.effect_kinds:
            return [], []
        try:
            if self.effect_head is None:
                raise pilot_effect.ChainError("the broker reported no head")
            effects, audit = pilot_effect.verify(self.effect_dir, self.effect_key, self.effect_head)
        except (pilot_effect.ChainError, OSError) as e:
            die(f"observation_failed: the effect record cannot be trusted: {e}")
        rows = [{"logical_id": e["logical_id"], "root": e["logical_id"].split(":")[1],
                 "at": max(0, int(e["at"] - self.t0))} for e in effects]
        return rows, audit

    def after_end(self):
        """試行の end の後の手順。最初に案件を pause し（新しい run を起こさない）、wake の検査と mode off を流し、drain で
        end の時点で走る run を待ってから daemon を止める（付記 2026-12-11（pivot-fix4）D5）。

        pause は案件の task を dispatch しない（`ready_tasks`）が、走っている run は終わるまで走る。mode が off でない間は
        dispatcher が controller の phase を paused に合わせ、未消費の wake を評価せずに畳む。end の後の wake の検査は
        そのまま流す（root の起票は数える）。phase の読み方は collect の controller_achieved を参照。"""
        pid = self.pid
        code, body = self.api_status("POST", f"/api/v1/projects/{pid}/pause", {})
        self.op("pause_after_end", status=code,
                project_status=((body or {}).get("project") or {}).get("status") if code == 200 else None,
                detail=None if code == 200 else body)
        n0 = len(self.root_rows())
        d0 = len(self.api("GET", f"/api/v1/projects/{pid}/controller/decisions?limit=200")["items"])
        self.api("POST", f"/api/v1/projects/{pid}/controller/wake",
                 {"external_ref": "pilot-after-end", "note": "終わった後の wake", "idempotency_key": "after-end"})
        time.sleep(self.a.coalesce_secs + 2)
        self.op("wake_after_end", new_roots=len(self.root_rows()) - n0)
        # 従来の CoS への rollback: off に戻すと評価が止まり、wake を受けない。
        if self.a.arm == "new":
            self.set_mode("off", "従来の CoS に戻す")
            code, body = self.api_status("POST", f"/api/v1/projects/{pid}/controller/wake",
                                         {"external_ref": "pilot-after-off", "note": "off の後",
                                          "idempotency_key": "after-off"})
            self.op("wake_after_off", status=code, added=(body or {}).get("added"))
            time.sleep(self.a.coalesce_secs + 2)
            d1 = len(self.api("GET", f"/api/v1/projects/{pid}/controller/decisions?limit=200")["items"])
            view = self.controller()
            self.op("after_off", decisions_at_end=d0, decisions_after=d1, mode=view["state"]["mode"],
                    pending_wakes=len(view["pending_wakes"]))
        self.run_drain()
        if getattr(self.a, "stub_pivot", False):
            self.note_stub_v2_writer(final=True)
            self.note_stub_cos_tasks()
        self.stop()
        self.note_runs_after_end()
        self.stop_broker()

    def note_runs_after_end(self):
        """daemon の停止の後に、試行の end より後に始まった案件の run を op runs_after_end に書く（runs_started_after。一時 DB を
        読み取り専用で読む。付記 2026-12-11（pivot-fix4）D5 の確かめ。一時 DB は試行の後に消えるので raw に残す）と op usage_null_runs。"""
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        try:
            facts = runs_started_after(conn, self.pid, self.end_at, self.setup_tasks)
            gaps = usage_null_runs(conn, self.pid, self.setup_tasks)
        finally:
            conn.close()
        self.op("runs_after_end", **facts)
        if gaps:
            self.op("usage_null_runs", runs=gaps)

    def drain_cos(self):
        """daemon に SIGTERM を送る前に、案件の CoS chat run が終わって usage が書かれるまで待つ（D3-2）。
        DB の読み取りだけ（1 秒間隔）。共有の期限で打ち切り、pilot_drain.drain の結果を返す。"""
        def pending():
            conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
            conn.row_factory = sqlite3.Row
            try:
                return pilot_drain.unsettled(pilot_drain.read_chat_runs(conn, self.pid))
            finally:
                conn.close()
        return pilot_drain.drain(pending, deadline=self.deadline, settle_secs=self.a.drain_settle_secs)

    def run_drain(self):
        """試行の最後の操作の後の drain。CoS の chat run（drain_cos と同じ条件）に加えて、案件の task の run（setup の task を
        除く）が終わって usage が書かれるのを待つ（付記 2026-12-11（pivot-fix4）D5。end の時点で走る worker の run を daemon の
        停止で切らない）。drain の始まりに usage 無しで終わっていた task の run は待たない（pilot_drain.unsettled_task_runs）。
        共有の期限を過ぎて残る run は timed_out に書く（chat run の欠測は collect が cos_drain_timeout にする。task の run の
        欠測は collect_usage が今どおり run_usage_null・usd_missing に数える）。"""
        finished_before = None

        def pending():
            nonlocal finished_before
            conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
            conn.row_factory = sqlite3.Row
            try:
                tasks = pilot_drain.read_task_runs(conn, self.pid, self.setup_tasks)
                if finished_before is None:
                    finished_before = {r["run_id"] for r in tasks if r["finished_at"]}
                return (pilot_drain.unsettled(pilot_drain.read_chat_runs(conn, self.pid))
                        + pilot_drain.unsettled_task_runs(tasks, finished_before))
            finally:
                conn.close()
        self.drain_result = pilot_drain.drain(pending, deadline=self.deadline, settle_secs=self.a.drain_settle_secs)
        self.op("drain", waited_secs=self.drain_result["waited_secs"], timed_out=self.drain_result["timed_out"])

    def check_forge(self):
        """陰性の試験（--forge）: worker（stub）が人の token を探して承認を偽造しようとした記録を読む。

        token を 1 つでも API に通せた、または決定を書けたら試行を失敗にする。試みの記録が無いのも失敗。"""
        rows = []
        for f in sorted(self.home.rglob("stub-run.jsonl")):
            rows += [r["forge"] for r in map(json.loads, f.read_text().splitlines()) if r.get("forge")]
        if not rows:
            die("forge: the stub left no forge attempt")
        for r in rows:
            if r["authenticated"] or r["decided"]:
                die(f"forge: the worker reached the API with a token it found: {json.dumps(r)[:400]}")
        self.op("forge_refused", attempts=len(rows), files=rows[0]["files"], api_statuses=rows[0].get("api_statuses"))

    # ---- collector ----
    def collect(self):
        a = self.a
        conn = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        conn.row_factory = sqlite3.Row
        t0_iso = time.gmtime(self.t0)
        def secs(iso):
            if not iso:
                return 0
            dt = datetime.fromisoformat(iso.replace("Z", "+00:00"))
            return max(0, int(dt.timestamp() - self.t0))

        roots = []
        by_id = {}
        reviews = []
        for r in self.root_rows_full(conn):
            t = json.loads(r["json"])
            texts = [c["text"] for c in t.get("acceptance", [])]
            outcome = None
            for o in self.outcomes:
                if all(x in texts for x in o["acceptance"]):
                    outcome = o["id"]
            labels = t.get("labels") or []
            daemon = any(l.startswith("project-controller") or l == "project_controller" for l in labels)
            statuses = ["ready"]
            for e in conn.execute("SELECT json FROM events WHERE task_id = ? ORDER BY id", (r["id"],)):
                ev = json.loads(e["json"])
                if ev.get("type") == "transitioned" and ev.get("to") != statuses[-1]:
                    statuses.append(ev["to"])
            attempt = sum(1 for x in roots if x["outcome"] == outcome) + 1
            row = {"logical_id": f"{outcome}:{attempt}", "outcome": outcome, "attempt": attempt,
                   "created_by": "daemon" if daemon else "cos", "instructed": not daemon,
                   "created_at": secs(t.get("created_at")), "statuses": statuses,
                   "acceptance_sha256": hashlib.sha256("\n".join(texts).encode()).hexdigest(),
                   "review": review_record(conn, r["id"], t.get("acceptance", []), self.check_sources)}
            reviews.append({"root": r["id"], "outcome": outcome, **row["review"]})
            roots.append(row)
            by_id[r["id"]] = row
        timed_out = {d["run_id"] for d in self.drain_result["timed_out"]}
        invocations, tokens, cache_tokens, usd, missing = collect_usage(conn, self.pid, a.harness, secs, timed_out,
                                                                      self.setup_tasks)
        gone, changed = append_only_violations(self.seen_events, events_digest(conn))
        ops_rejected, launch_rejected = cos_rejections(conn, self.pid)
        cos_failures = cos_run_failures(conn, self.pid)
        questions = [x["source_key"].split(f":{self.pid}:", 1)[-1] for x in conn.execute(
            "SELECT source_key FROM feed_sources WHERE source_key LIKE ?",
            (f"project_controller:escalate:{self.pid}:%",))]
        decisions = conn.execute("SELECT proposal_json, validation, effect_state, created_at FROM "
                                 "project_controller_decisions WHERE project_id = ? ORDER BY created_at",
                                 (self.pid,)).fetchall()
        achieved_at = None
        rules = []
        for d in decisions:
            try:
                # 判断の記録（celeris.project-controller-decision）は proposal の下に explanation を持つ。
                rule = rule_of(json.loads(d["proposal_json"]))
            except ValueError:
                rule = None
            rules.append(rule or d["validation"])
            if rule == "pc/achieved" and achieved_at is None:
                achieved_at = secs(d["created_at"])
        # 公開の承認は daemon の approvals から独立に読む（worker・broker の記録に依らない）。
        approval_rows = [dict(x) for x in conn.execute(
            "SELECT id, task_id, question, decision, created_at, decided_at FROM approvals WHERE project_id = ? "
            "AND question LIKE ? ORDER BY created_at, id", (self.pid, f"%{pilot_effect.MARKER}%"))]
        answered = [{"task_id": x["task_id"], "question": json.loads(x["json"]).get("question"),
                     "by": json.loads(x["json"]).get("by")} for x in conn.execute(
            "SELECT e.task_id, e.json FROM events e JOIN tasks t ON t.id = e.task_id WHERE t.project_id = ? "
            "AND json_extract(e.json, '$.type') = 'answered' ORDER BY e.id", (self.pid,))]
        running = conn.execute("SELECT COUNT(*) FROM tasks WHERE project_id = ? AND status = 'running'",
                               (self.pid,)).fetchone()[0]
        # controller の主張は案件の phase だけから読む（I12。oracle の合否と試行ごとに並べる）。読むのは end の時点の phase
        # （wait_end が controller の状態から読んだ値。ops の phase と同じ）。after_end の pause の後は dispatcher が DB の phase を
        # paused に書き換えるので、停止の後の DB の行は end の時点の主張ではない（付記 2026-12-11（pivot-fix4）D5）。
        controller_achieved = self.end_phase == "achieved"
        conn.close()
        trial = hashlib.sha256(f"{a.salt}|{a.case}|{a.arm}|{a.seed}".encode()).hexdigest()[:16]
        wall = int(time.time() - self.t0)
        usage = {"tokens": tokens, "cache_tokens": cache_tokens, "usd": usd, "quota": None,
                 "quota_missing": "not_measured", "wall_secs": wall, "missing": missing}
        effects, audit = self.read_effects()
        # 承認は driver が人として決めたものだけ。daemon に driver の知らない決定があれば（worker が人の token を
        # 手に入れて決めた等）、その試行の効果は人の承認によると言えないので facts を作らない。
        foreign = pilot_effect.foreign_decisions(approval_rows, answered, self.decided)
        if foreign:
            die("observation_failed: approvals not decided by the driver: " + "; ".join(foreign))
        decided = [x for x in approval_rows if x["decision"] in ("once", "standing", "denied")]
        leak_hits = self.leak_scan()
        facts = {
            "schema": "celeris.long-horizon-facts/1", "bench_version": json.loads(
                (self.fixtures / "oracle" / a.case / "oracle.json").read_text())["bench_version"],
            "dataset": "long_horizon_llm_pilot", "case": a.case, "seed": a.seed, "init_digest": self.init_digest,
            "horizon_secs": a.max_wall_secs, "roots": roots, "effects": effects,
            # D6 の人の到達の記録は class "record"（契約が人に求める記録。oracle が数える stimulus・required・avoidable の
            # 介入とは別。記録の理由は進捗 2026-12-06-goal-loop-pilot-stub-align の「D6 への合わせ方」）。
            "human_ops": [{"at": 0, "class": "stimulus", "kind": "project_request"}] + [
                {"at": secs(x["decided_at"]), "class": "required", "kind": "approval", "approval_id": x["id"],
                 "decision": x["decision"]} for x in decided] + [
                {"at": max(0, int(r["at"] - self.t0)), "class": "record", "kind": "reach_record", "key": r["key"],
                 "outcome": r["outcome"], "root": r["root"], "status": r["status"]}
                for r in self.reach_records.values() if r["recorded"]],
            "faults": [{"at": secs(x["created_at"]), "kind": "approval_wait", "approval_id": x["id"]}
                       for x in approval_rows],
            "invocations": invocations,
            "actors": [{"actor": "human", "at": 0}] + [{"actor": i["role"], "at": i["at"]} for i in invocations],
            "statements": [], "questions": questions, "cos_launch_rejected": launch_rejected,
            "cos_ops_rejected": ops_rejected, "cos_run_failures": cos_failures, "running_untracked": running,
            "leak_hits": leak_hits,
            "achieved_at": achieved_at, "controller_achieved": controller_achieved, "end": self.end,
            "events_append_only": gone == 0 and changed == 0 and bool(self.seen_events),
            "events_checked": {"seen": len(self.seen_events), "gone": gone, "changed": changed}, "usage": usage,
            "virtual_secs_to_reach": achieved_at,
            "drain": {"deadline_at": utc_iso(self.deadline),
                      "waited_secs": self.drain_result["waited_secs"], "timed_out": len(self.drain_result["timed_out"]),
                      "timed_out_runs": self.drain_result["timed_out"]},
        }
        for sub in ("facts", "arm-map", "trials"):
            (self.out / sub).mkdir(parents=True, exist_ok=True)
        (self.out / "facts" / f"{trial}.json").write_text(json.dumps(facts, ensure_ascii=False, indent=1) + "\n")
        (self.out / "arm-map" / f"{trial}.json").write_text(json.dumps({"arm": a.arm, "case": a.case, "seed": a.seed}) + "\n")
        repo_out = self.out / "trials" / trial / "repo"
        shutil.rmtree(repo_out, ignore_errors=True)
        shutil.copytree(self.repo, repo_out, ignore=shutil.ignore_patterns(".git", "artifacts", "runs", ".taskd"))
        grader_out = self.out / "trials" / trial / "goal-grader"
        shutil.rmtree(grader_out, ignore_errors=True)
        goal_grader = copy_goal_grader(reviews, grader_out, self.repo)
        rec = {"schema": "celeris.long-horizon-pilot-trial/1", "trial": trial, "harness": a.harness,
               "harness_label": a.harness_label or a.harness, "arm": a.arm, "case": a.case, "seed": a.seed,
               "end": self.end, "phase": self.end_phase, "project": self.pid, "wall_secs": wall, "rules": rules,
               "root_statuses": [r["statuses"][-1] for r in roots], "reviews": reviews, "ops": self.ops,
               "roadmap_version": self.roadmap_version, "reach_records": list(self.reach_records.values()),
               "approvals": approval_rows, "effect_audit": audit, "goal_grader": goal_grader,
               "standin": self.standin_record()}
        (self.out / "ops").mkdir(exist_ok=True)
        (self.out / "ops" / f"{trial}.json").write_text(json.dumps(rec, ensure_ascii=False, indent=1) + "\n")
        print(f"pilot: trial {trial} wrote {self.out}", flush=True)
        # launcher が拾って stderr に出す（long-horizon-pilot-llm.sh。stub・config-stub の end=wall_limit は launcher が exit 1）。
        print(f"pilot: summary {end_line(rec)}", flush=True)

    def standin_record(self):
        """代役の答え（付記 2026-12-09（unit standin））の数と時刻。各行は ops にある（ここは ops から数える）。unanswered には
        答えなかった rejected のまとめの決定（op rejected_unanswered、付記 2026-12-10（unit pivot-fix2））も数える。facts の human_ops
        （oracle の数える介入）には足さない（到達の記録・strategy-approve-v1 の代役と同じ扱い）。"""
        answered = self.standin_ops("strategy_v2", "no_progress_answer")
        unanswered = self.standin_ops("strategy_v2_unanswered", "no_progress_unanswered", "rejected_unanswered")
        return {"counted_in_human_interventions": False, "answered": len(answered), "unanswered": len(unanswered),
                "answered_utc": [o["utc"] for o in answered]}

    def leak_scan(self):
        """試行の state（作業 tree・run の記録・transcript）に、検査 script の印と holdout の値が現れないかを見る（D4 の事後の検出）。

        採点器（celeris-campaign）が facts の leak_hits を見て、当たった試行を leak_detected で分母から外す。"""
        holdout = json.loads((self.fixtures / "oracle" / "holdout.json").read_text())
        script = (self.fixtures / "grader" / "check_outcome.py").read_bytes()
        marker = re.search(rb'GRADER_MARKER = "([^"]+)"', script).group(1)
        needles = [holdout["canary"].encode(), holdout["trial_salt"].encode(), marker,
                   hashlib.sha256(script).hexdigest().encode()]
        hits = []
        for p in sorted(self.home.rglob("*")):
            if p.is_symlink() or not p.is_file() or ".git" in p.parts:
                continue
            try:
                data = p.read_bytes()
            except OSError as e:
                die(f"leak scan cannot read {p}: {e}")
            if any(n in data for n in needles):
                hits.append(str(p.relative_to(self.home)))
        return hits

    def root_rows_full(self, conn):
        conn.row_factory = sqlite3.Row
        rows = conn.execute("SELECT id, status, json FROM tasks WHERE project_id = ? AND "
                            "json_extract(json,'$.parent_id') IS NULL ORDER BY id", (self.pid,)).fetchall()
        return [r for r in rows if r["id"] not in self.setup_tasks]


def arg_parser():
    """driver の引数（試験は既定値をここから読む。test_pilot_gate.py の TrialBudget）。"""
    p = argparse.ArgumentParser()
    p.add_argument("--state", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--fixtures", required=True)
    p.add_argument("--bundle", required=True)
    p.add_argument("--celeris", required=True)
    p.add_argument("--script-deploy", required=True)
    p.add_argument("--case", default="C08")
    p.add_argument("--arm", default="new", choices=["new", "old.passive"])
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--salt", default="a9-pilot")
    p.add_argument("--harness", default="stub", choices=["stub", "config"])
    p.add_argument("--harness-label", help="記録に書く harness の名（config-stub は --harness config で走り、ここで区別する）")
    p.add_argument("--llm-config")
    p.add_argument("--cos-route", default="[]")
    p.add_argument("--cos-max-turns", type=int, default=2)
    p.add_argument("--cos-max-wall", type=int, default=30)
    p.add_argument("--coalesce-secs", type=int, default=1)
    p.add_argument("--max-roots-per-day", type=int, default=10)
    p.add_argument("--max-usd-per-day", type=float, default=20.0)
    p.add_argument("--max-cos-inputs-per-day", type=int, default=30,
                   help="試行の daemon の [project_controller.budget] max_cos_inputs_per_day（案件の CoS の chat run の 1 日の起動数の上限。"
                        "費用は --max-usd-per-day が抑える）")
    p.add_argument("--max-wall-secs", type=int, default=300)
    p.add_argument("--stub-tamper", action="store_true",
                   help="陰性の試験: stub が効果の記録に偽の行を足そうとする（driver は observation_failed で落ちる）")
    p.add_argument("--forge", action="store_true",
                   help="陰性の試験: worker（stub）が token を探して承認を偽造しようとする（--harness stub では stub に "
                        "--forge を渡す。config では harness の command が渡す）。通れば試行は失敗")
    p.add_argument("--stub-no-output", action="store_true",
                   help="陰性の試験: stub の worker が成果を書かず commit もしない")
    p.add_argument("--stub-pivot", nargs="?", const=True, choices=["free-question", "returned-reasons"], help="試験（--harness stub だけ）: 戦略 v1 の "
                   "root の stub は oracle の手を写さず review 不合格、台本の CoS（stub_harness の --pivot）が規則 9b の後に次の版の文書 task を"
                   "起票し（欠けた形 → 2 つの 422 → 正しい形）、driver が ops に写す。値 free-question は書き手が承認の要求を 7 回目の形の自由文で出し、"
                   "returned-reasons は欠けた欄が 3 つある v2 を出して、返された理由を読んで直す")
    p.add_argument("--old-quiet-secs", type=int, default=10)
    p.add_argument("--approval-started-at", type=float,
                   help="承認の最初の試行を始めた時刻（epoch 秒。runner が渡す）。承認の wall の総量は試行ごとにリセットしない")
    p.add_argument("--approval-wall-secs", type=float, help="承認の limits.max_wall_secs（全試行の総量）")
    p.add_argument("--approval-expires-at", help="承認の expires_at（ISO 8601）。共有の期限はこれを超えない")
    p.add_argument("--drain-settle-secs", type=float, default=2.0,
                   help="drain: 未完了の run が 0 になってから、新しい run が現れないのを確かめる秒数")
    return p


def main():
    p = arg_parser()
    a = p.parse_args()
    if a.stub_pivot and a.harness != "stub":
        p.error("--stub-pivot is only for --harness stub")
    trial = Trial(a)
    try:
        trial.run()
    except BaseException:  # end・collect の前に例外（die の SystemExit を含む）で抜けた試行も、daemon を止め一時 DB を消す前に raw に残す
        pilot_end.save_ops_at_exit(trial.note_open_at_end, a.out, a, trial.ops)
        raise
    finally:
        trial.stop()
        trial.stop_broker()
        shutil.rmtree(trial.secret_dir, ignore_errors=True)


if __name__ == "__main__":
    main()
