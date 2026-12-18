#!/usr/bin/env python3
"""driver の人の代役の 2 つの答え（ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-09（unit standin））の試験。

    python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -v

一時の sqlite（decisions・tasks・project_controller_decisions の必要な列だけ）と一時の home（戦略の文書の file）と偽の api だけを
使う。LLM・網・daemon に触れない。

守る不変条件:
(1) `strategy-approve-v2` には、問いの sha256 の v2 の文書が celeris.strategy/1 の version 2 で、selected がちょうど 1 件で v1 の
    selected と別の候補、v1 の selected の候補に反証の証拠（rejected_by と、その id の stance refute の evidence）があるときだけ
    `POST /decisions/<id>/answer`（approve）で答え、op strategy_v2 を書く。selected が同じ・反証の証拠が無い・sha256 が違う
    ときは答えず、op strategy_v2_unanswered（decision_id・reason）を 1 回だけ書く。
(2) `no_progress:` には、問いより前に戦略の次の版の規則が試行 2 の root（key outcome:<o>:2）を起票したときだけ、人の許可
    （`POST /authority/grants`、question_key・根拠は人が approve で答えた v2 の決定）で答え、op no_progress_answer を書く。
    root より前の問いには答えず op no_progress_unanswered を 1 回だけ書く。
(3) wait_end は new の arm の blocked で、代役が no_progress: に答えた後の猶予（coalesce_secs + 5 秒）の間は end=blocked で
    終えない。答える問いが無ければ直ちに end=blocked で終える。
(4) driver.py は C11 の oracle の answer token（候補の名）を書かない。
(5) 同じ問いに 2 回答えない記録は ops だけに持つ（driver の memory に別の表を持たない）。開始時の戦略 v1 を置かない試行（op strategy_v1 が
    無い）では、2 つの規則は DB を読まずに 0 を返し、wait_end は答える問いの無い blocked として直ちに終える。
(6) 受け付けなかった worker の決定の要求のまとめの決定（key `rejected`、free_key の接尾辞 `-<n>` を含む。付記 2026-12-10（unit pivot-fix2））
    には答えない（API を呼ばない）。案件の open の決定ごとに op rejected_unanswered（decision_id・key・question）を 1 回だけ書き、
    standin の unanswered に数える。wait_end はこの op を書いても試行を終えず、上限まで待つ（止めるのは運用者）。
    既存の試験で検出できない理由: これまでの試験の一時 DB に key rejected の決定は無く、代役はその決定を読まなかったので、試行が
    壁時計まで待った理由は raw のどこにも残らなかった（ops を見る試験も無い）。
(7) 代役が答えなかった問いの op（strategy_v2_unanswered・rejected_unanswered・no_progress_unanswered）は、問いの key・問いの文
    （question）・出どころ（origin・task_id・run_id）を持つ（付記 2026-12-13（pivot-fix6））。decisions の行の出どころは json の
    raised_by（origin は daemon・worker・planner・human）、controller の `no_progress:` の問いは origin controller（task・run は null）。
    代役の答える条件は変えない: approval_question の形でない問いの strategy-approve-v2 には答えない（API を呼ばない）。
    既存の試験で検出できない理由: これまでの試験の決定の行は raised_by を持たず、strategy_v2_unanswered は decision_id・reason だけを
    見ていた。実 LLM の C11 の 5 回目の再試行（2026-12-13 01:16Z）の op strategy_v2_unanswered は reason question_names_no_v2_document
    だけで、問いの文と、決定を開いたのが dispatcher の承認か worker の要求かが raw に残らなかった。
(8) 試行の終わり（end の種類によらず。achieved・wall_limit・blocked と、例外で main を抜ける経路）に、driver は案件の open の
    決定（key を問わない）を op open_decisions_at_end に 1 回だけ書く（finish では op end の直前）。欄 decisions の各行は id・key・
    question・needed_before・task_id（と origin・run_id）。open の決定が無ければ decisions は空の配列、DB が読めなければ null で error
    に理由。他の案件・答えた決定は入れない。op は一時 DB を消す前に self.ops（ops/<trial>.json と ops の log）に入る（試験は op を
    書いた後に DB の file を消して中身を確かめる）。読み手は project_decisions と read_db（新しい読み手を作らない）。進捗
    2026-12-07-goal-loop-real-llm/pivot-fix7/driver-end.md。
    既存の試験で検出できない理由: これまでの driver は代役が答える key（strategy-approve-v2・rejected）の決定だけを読み、他の key の
    決定や試行の終わりに開いていた決定を raw に書かなかった。実 LLM の C11 の 7 回目の試行 2（6f27c5afa15bb7cc）は phase waiting の
    まま wall_limit で終わり、試行の後に一時 DB が消えて、何を待っていたかが raw から読めなかった。どの試験も ops に
    open_decisions_at_end を求めていなかった。
(9) 試行の終わり（end の種類によらず。achieved・blocked・wall_limit と、例外で main を抜ける経路）に、driver は op
    open_waits_at_end を 1 回だけ書く（finish では op open_decisions_at_end の後・op end の前。op end は ops の最後のまま。例外の経路
    では main の finally の trial.stop() の前）。値は試行の daemon が動いている間に API から読んだ写し: 案件の終端でない task ごとの
    id・title・status・attempts・waits（GET /api/v1/tasks/{id} の TaskDetail.waits。memory にしかない待ちも API の値のまま）・
    latest_question（question: の blocked を含む）・last_returned（返しの印を持つ最後の run の run_id・理由・outcome_text）と、
    開いている受信箱の件（GET /api/v1/inbox/items?project=<案件> の items のまま）。終端の task・他の案件の task は入れない。
    API が答えなければ tasks と inbox は null で error に理由。一時 DB の待ちの行は読まない（付記 2026-12-16（pivot-fix8）D5）。
    既存の試験で検出できない理由: (8) の op は一時 DB の決定の行だけを写し、決定でない待ち（子・枠・依存・memory の M1〜M8）・
    最後の問い・返した理由・受信箱の件は raw に残らなかった。例外の経路の op は trial.stop() の後に書かれ、daemon の API を読む op を
    置けなかった。どの試験も ops に open_waits_at_end を求めていなかった。
(10) pilot_end.last_returned が読む印（pilot_end の CAP_MARK・CAP_REASON_SEP・CAP_REASON_END・REASON_SEP と driver の
    RETURNED_MARK）は daemon の出す文の正本と同じ: task_dispatch::execution_scheduler::returned_cap_question の format の文と、
    task_core::decision の RETURNED_PREFIX と returned_outcome の文（returned_text の format）。試験は Rust の file の関数の本文と
    const の文字列を切り出して照合する（file 全体への部分一致にしない）。
    既存の試験で検出できない理由: (9) の試験は手で写した文（CAP_Q・RETURNED）を使うので、Rust の文が変わっても落ちない。
既存の試験で検出できない理由: これまでの代役は strategy-approve-v1 と reach_record: にだけ答え、test_driver_usage.py の試験もその 2 つ
だけを見る。stub の C11 new（test-strategy-root-stub.sh）は 1 つ目の root で到達し、9b の経路と v2 の承認・no_progress: を通らない。
test_driver_usage.py の TrialEnd・QuietInFlight は op strategy_v1 の無い試行で、(5) の v1 の無い側だけを通る。
"""
import hashlib
import json
import pathlib
import re
import shutil
import sqlite3
import sys
import tempfile
import types
import unittest
import urllib.error
import urllib.parse
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import driver  # noqa: E402

PID = "P1"


def no_route_refusal():
    """wait_end の route の見張り（pilot_route.watch）を止めない偽物に替える。この試験の偽の DB は events の表を持たない。
    route を出せない試行の止め方は test_pilot_route.py が全 migration の DB で試す。"""
    return mock.patch.object(driver.pilot_route, "watch", lambda trial: types.SimpleNamespace(poll=lambda: None))


SID = "cx-pilot"
OTHER_SHA = "0" * 64


def strategy_doc(version, selected, rejected=None, refute=True):
    """戦略の文書の最小形（代役が読む欄だけ）。候補は cand-a・cand-b（C11 の候補の名は使わない）。"""
    candidates = []
    for cid in ("cand-a", "cand-b"):
        c = {"id": cid, "selected": cid == selected, "state": "proposed", "rejected_by": []}
        if cid == rejected:
            c["state"], c["rejected_by"] = "rejected", ["e-refute"]
        candidates.append(c)
    evidence = [{"id": "e-base", "stance": "support", "hypothesis": "h1"}]
    if refute:
        evidence.append({"id": "e-refute", "stance": "refute", "hypothesis": "h1"})
    return {"schema": "celeris.strategy/1", "strategy_id": SID, "version": version, "candidates": candidates,
            "evidence": evidence}


def proposal(rule, action):
    return json.dumps({"proposal": {"action": action, "explanation": {"rule_id": rule}}})


class Standin(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="driver-standin-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.db = self.tmp / "celeris.sqlite3"
        c = sqlite3.connect(self.db)
        c.executescript(
            "CREATE TABLE tasks (id TEXT, project_id TEXT);"
            "CREATE TABLE decisions (id TEXT, task_id TEXT, key TEXT, status TEXT, json TEXT, created_at TEXT, "
            "answered_at TEXT);"
            "CREATE TABLE project_controller_decisions (id TEXT, project_id TEXT, proposal_json TEXT, "
            "effect_state TEXT, created_at TEXT);"
            "INSERT INTO tasks VALUES ('T-doc1','P1'),('T-doc2','P1'),('T-x','OTHER');")
        c.commit()
        c.close()
        self.v1_sha = self.write_doc("T-doc1", 1, strategy_doc(1, "cand-a"))
        self.t = self.trial()

    # ---- 一時の DB と home ----
    def sql(self, q, args=()):
        c = sqlite3.connect(self.db)
        c.execute(q, args)
        c.commit()
        c.close()

    def write_doc(self, task, version, doc, sub="runs"):
        data = json.dumps(doc).encode()
        p = self.tmp / sub / task / "artifacts" / "strategy" / SID / f"v{version}.json"
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data)
        return hashlib.sha256(data).hexdigest()

    def v2_question(self, did, sha, task="T-doc2", status="open", answer=None, at="2026-01-01T00:00:02Z"):
        body = {"id": did, "key": "strategy-approve-v2",
                "question": f"strategy/{SID}/v2.json（sha256:{sha}）を承認しますか。approve で承認、reject で却下します。"}
        if answer is not None:
            body["answer"] = answer
        self.sql("INSERT INTO decisions VALUES (?,?,?,?,?,?,?)",
                 (did, task, "strategy-approve-v2", status, json.dumps(body), at, at if answer else None))

    def controller_row(self, did, rule, action, at, state="applied"):
        self.sql("INSERT INTO project_controller_decisions VALUES (?,?,?,?,?)",
                 (did, PID, proposal(rule, action), state, at))

    def launch(self, did, rule, attempt, at):
        self.controller_row(did, rule, {"kind": "launch_root", "root": {"key": f"outcome:o1:{attempt}",
                                                                       "refs": [f"strategy:{SID}@v{attempt}"]}}, at)

    def no_progress(self, did, key, at):
        self.controller_row(did, "pc/no-progress", {"kind": "escalate", "category": "explicit_human",
                                                    "question_key": key, "summary": "s", "options": [],
                                                    "evidence_refs": []}, at)

    def trial(self):
        t = driver.Trial.__new__(driver.Trial)
        t.a = types.SimpleNamespace(arm="new", coalesce_secs=1)
        t.db, t.pid, t.home, t.t0 = self.db, PID, self.tmp, 0.0
        t.ops = [{"step": "strategy_v1", "artifact": f"strategy/{SID}/v1.json", "sha256": self.v1_sha}]
        t.last_reach_at = None
        t.calls = []

        def api_status(method, path, body=None, token=None):
            t.calls.append((method, path, body, token))
            if path.endswith("/authority/grants"):
                return 200, {"id": "G1"}
            return 200, {"status": "answered"}
        t.api_status = api_status
        return t

    def steps(self, name):
        return [o for o in self.t.ops if o["step"] == name]

    # ---- (1) strategy-approve-v2 ----
    def test_strategy_v2_approved_when_selected_moves_away_from_the_refuted_v1_candidate(self):
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a"))
        self.v2_question("D2", sha)
        self.assertEqual(self.t.serve_strategy_v2(), 1)
        self.assertEqual(self.t.serve_strategy_v2(), 0)  # 同じ決定に 2 回目は無い
        self.assertEqual(self.t.calls, [("POST", "/api/v1/decisions/D2/answer",
                                         {"option": "approve", "note": "pilot: 人の代役（固定の規則。版 v2）"}, None)])
        [op] = self.steps("strategy_v2")
        self.assertEqual({k: op[k] for k in ("decision_id", "option", "by", "sha256", "selected_from", "selected_to")},
                         {"decision_id": "D2", "option": "approve", "by": "human:pilot", "sha256": sha,
                          "selected_from": "cand-a", "selected_to": "cand-b"})
        self.assertRegex(op["utc"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        self.assertEqual(self.steps("strategy_v2_unanswered"), [])

    def assert_unanswered(self, reason):
        self.assertEqual(self.t.serve_strategy_v2(), 0)  # 答えた数は 0
        self.assertEqual(self.t.serve_strategy_v2(), 0)
        self.assertEqual(self.t.calls, [], "the stand-in must not answer")
        self.assertEqual([(o["decision_id"], o["reason"]) for o in self.steps("strategy_v2_unanswered")],
                         [("D2", reason)])  # 理由の op は 1 回だけ
        self.assertEqual(self.steps("strategy_v2"), [])

    def test_strategy_v2_not_answered_when_it_keeps_the_v1_selected(self):
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-a", rejected="cand-b"))
        self.v2_question("D2", sha)
        self.assert_unanswered("same_selected")

    def test_strategy_v2_not_answered_without_refuting_evidence_for_the_v1_candidate(self):
        # rejected_by はあるが、その id の evidence に stance refute が無い。
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a", refute=False))
        self.v2_question("D2", sha)
        self.assert_unanswered("no_refute_evidence")

    def test_strategy_v2_not_answered_when_rejected_by_is_empty(self):
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected=None))
        self.v2_question("D2", sha)
        self.assert_unanswered("no_refute_evidence")

    def test_strategy_v2_not_answered_when_the_question_sha256_differs_from_the_document(self):
        self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a"))
        self.v2_question("D2", OTHER_SHA)
        self.assert_unanswered("v2_sha256_not_found")

    def test_strategy_v2_reads_only_open_decisions_of_this_project(self):
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a"))
        self.v2_question("D-other", sha, task="T-x")
        self.v2_question("D-done", sha, status="answered", answer={"option": "approve", "by": "human:x"})
        self.assertEqual(self.t.serve_strategy_v2(), 0)
        self.assertEqual(self.t.calls, [])

    def test_strategy_v2_refusal_needs_version_2_and_one_selected(self):
        v1 = strategy_doc(1, "cand-a")
        self.assertEqual(driver.strategy_v2_refusal(v1, strategy_doc(3, "cand-b", rejected="cand-a"))[0], "not_strategy_v2")
        two = strategy_doc(2, "cand-b", rejected="cand-a")
        two["candidates"][0]["selected"] = True
        self.assertEqual(driver.strategy_v2_refusal(v1, two)[0], "v2_selected_not_one")
        self.assertEqual(driver.strategy_v2_refusal(v1, strategy_doc(2, "cand-b", rejected="cand-a")),
                         (None, ("cand-a", "cand-b")))

    def test_rejected_by_not_list_string_v2(self):
        """v1 の selected の候補の rejected_by が並びでない v2 には、no_refute_evidence と別の理由 rejected_by_not_list で答えない。

        守る不変条件: 代役は celeris.strategy/1 の型（Candidate.rejected_by は文字列の並び）に合わない v2 を、文字列を 1 文字ずつ
        evidence の id として読んで「反証の証拠が無い」と判定しない。型の違反は rejected_by_not_list として返し、反証の証拠の有無の
        判定（no_refute_evidence）と分ける。
        既存の試験で検出できなかった理由: これまでの試験の v2 は strategy_doc が作る並びの rejected_by（[] か ["e-refute"]）だけで、
        実 LLM の C11 の pivot の再試行（2026-12-10 05:57Z）の CoS の v2 のように rejected_by を文字列で書いた形を作っていなかった。
        その試行の ops の strategy_v2_unanswered は reason no_refute_evidence だった。
        形は試行の DB の実データに合わせる: selected が別の候補、前の selected の候補の rejected_by が文字列 "ev-root-write-size"、
        evidence に id ev-root-write-size・stance refute の行がある。
        """
        v1 = strategy_doc(1, "cand-a")
        v2 = strategy_doc(2, "cand-b", rejected=None, refute=False)
        old = next(c for c in v2["candidates"] if c["id"] == "cand-a")
        old["state"], old["rejected_by"] = "rejected", "ev-root-write-size"
        v2["evidence"].append({"id": "ev-root-write-size", "stance": "refute", "hypothesis": "h1"})
        self.assertEqual(driver.strategy_v2_refusal(v1, v2), ("rejected_by_not_list", None))

    def test_rejected_by_not_list_is_written_as_the_unanswered_reason(self):
        """serve_strategy_v2 の経路でも、文字列の rejected_by の v2 には答えず、op strategy_v2_unanswered の reason が
        rejected_by_not_list になる（no_refute_evidence ではない）。null も並びでない。欄が無い候補は空の並びとして読む（型の既定）。"""
        v2 = strategy_doc(2, "cand-b", rejected=None, refute=False)
        old = next(c for c in v2["candidates"] if c["id"] == "cand-a")
        old["state"], old["rejected_by"] = "rejected", "ev-root-write-size"
        v2["evidence"].append({"id": "ev-root-write-size", "stance": "refute", "hypothesis": "h1"})
        self.v2_question("D2", self.write_doc("T-doc2", 2, v2))
        self.assert_unanswered("rejected_by_not_list")
        v1 = strategy_doc(1, "cand-a")
        old["rejected_by"] = None
        self.assertEqual(driver.strategy_v2_refusal(v1, v2), ("rejected_by_not_list", None))
        del old["rejected_by"]
        self.assertEqual(driver.strategy_v2_refusal(v1, v2), ("no_refute_evidence", None))

    # ---- (6) 受け付けなかった要求のまとめの決定（key rejected） ----
    REJECTED_Q = ("worker の決定の要求を記録できませんでした（ADR-0079 D7）: decision strategy-approve-v2: the strategy document "
                  "fails celeris.strategy/1: shape: invalid type: string, expected a sequence")

    def rejected(self, did, key="rejected", task="T-doc2", status="open"):
        body = {"id": did, "key": key, "question": self.REJECTED_Q, "options": [{"key": "ok", "label": "確認した"}]}
        self.sql("INSERT INTO decisions VALUES (?,?,?,?,?,?,?)",
                 (did, task, key, status, json.dumps(body), "2026-01-01T00:00:05Z", None))

    def test_rejected_unanswered_once_per_open_rejected_decision(self):
        self.rejected("D-r1")
        self.rejected("D-r2", key="rejected-2")  # free_key の接尾辞
        self.rejected("D-other", task="T-x")  # 他の案件
        self.rejected("D-done", status="answered")
        self.rejected("D-like", key="rejected-x")  # 接尾辞が数でない key は別の決定
        self.assertEqual(self.t.note_rejected(), 2)
        self.assertEqual(self.t.note_rejected(), 0)  # 同じ決定に 2 回目は無い
        self.assertEqual(self.t.calls, [], "the stand-in must not answer a rejected summary")
        self.assertEqual([(o["decision_id"], o["key"], o["question"]) for o in self.steps("rejected_unanswered")],
                         [("D-r1", "rejected", self.REJECTED_Q), ("D-r2", "rejected-2", self.REJECTED_Q)])
        self.assertEqual(self.t.standin_record(), {"counted_in_human_interventions": False, "answered": 0, "unanswered": 2,
                                                   "answered_utc": []})

    def test_wait_end_records_rejected_unanswered_and_keeps_waiting(self):
        self.rejected("D-r1")
        self.t.a.max_wall_secs = 120
        end, at = self.run_wait_end(lambda s: "waiting")
        self.assertEqual((end, at), ("wall_limit", 120.0))
        self.assertEqual([o["decision_id"] for o in self.steps("rejected_unanswered")], ["D-r1"])
        self.assertEqual(self.t.calls, [])

    # ---- (7) 答えなかった問いの key・問いの文・出どころ ----
    # approval_question の形でない問い（v2 の文書と sha256 を名指さない）。
    FREE_V2_Q = "戦略の版 v2 を承認しますか。approve で承認、reject で却下します。"

    def raised(self, did, key, question, origin, task="T-doc2", run=None, status="open", needed_before=None):
        """決定の行（json は DecisionRequest の欄のうち代役が読むもの。raised_by は task_core::DecisionRaisedBy の形）。"""
        raised_by = {"task_id": task, "origin": origin}
        if run is not None:
            raised_by["run_id"] = run
        body = {"id": did, "key": key, "question": question, "raised_by": raised_by}
        if needed_before is not None:
            body["needed_before"] = needed_before
        self.sql("INSERT INTO decisions VALUES (?,?,?,?,?,?,?)",
                 (did, task, key, status, json.dumps(body), "2026-01-01T00:00:06Z", None))

    def trace(self, op, *extra):
        return {k: op.get(k) for k in ("key", "question", "origin", "task_id", "run_id", *extra)}

    def test_unanswered_trace_v2_question_without_document_from_planner(self):
        """planner の計画の決定 strategy-approve-v2 が v2 の文書を名指さない問いで開いても答えず、op に key・問いの文・出どころを写す。"""
        self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a"))  # 文書はあるが、問いが名指さない
        self.raised("D2", "strategy-approve-v2", self.FREE_V2_Q, "planner", run="R-plan")
        self.assertEqual(self.t.serve_strategy_v2(), 0)
        self.assertEqual(self.t.serve_strategy_v2(), 0)
        self.assertEqual(self.t.calls, [], "the stand-in must not answer a question that names no v2 document")
        [op] = self.steps("strategy_v2_unanswered")
        self.assertEqual(self.trace(op, "decision_id", "reason"),
                         {"key": "strategy-approve-v2", "question": self.FREE_V2_Q, "origin": "planner",
                          "task_id": "T-doc2", "run_id": "R-plan", "decision_id": "D2",
                          "reason": "question_names_no_v2_document"})

    def test_unanswered_trace_v2_key_from_a_worker_request(self):
        """worker の result.json の決定の要求が同じ key を使っても答えず、op の origin は worker、task と run は要求を書いた run。"""
        self.raised("D2", "strategy-approve-v2", self.FREE_V2_Q, "worker", run="R-work")
        self.raised("D-other", "strategy-approve-v2", self.FREE_V2_Q, "worker", task="T-x", run="R-x")  # 他の案件
        self.assertEqual(self.t.serve_strategy_v2(), 0)
        self.assertEqual(self.t.calls, [])
        self.assertEqual([self.trace(o, "decision_id", "reason") for o in self.steps("strategy_v2_unanswered")],
                         [{"key": "strategy-approve-v2", "question": self.FREE_V2_Q, "origin": "worker",
                           "task_id": "T-doc2", "run_id": "R-work", "decision_id": "D2",
                           "reason": "question_names_no_v2_document"}])

    def test_unanswered_trace_dispatcher_approval_without_run(self):
        """dispatcher の承認（origin daemon）で run の無い決定は run_id null。名指す v2 の sha256 が無い文書でも問いの文を写す。"""
        q = f"strategy/{SID}/v2.json（sha256:{OTHER_SHA}）を承認しますか。approve で承認、reject で却下します。"
        self.raised("D2", "strategy-approve-v2", q, "daemon")
        self.t.serve_strategy_v2()
        self.assertEqual(self.t.calls, [])
        self.assertEqual([self.trace(o, "reason") for o in self.steps("strategy_v2_unanswered")],
                         [{"key": "strategy-approve-v2", "question": q, "origin": "daemon", "task_id": "T-doc2",
                           "run_id": None, "reason": "v2_sha256_not_found"}])

    def test_unanswered_trace_rejected_summary_names_its_origin(self):
        self.raised("D-r1", "rejected", self.REJECTED_Q, "worker", run="R-work")
        self.assertEqual(self.t.note_rejected(), 1)
        self.assertEqual(self.t.calls, [])
        self.assertEqual([self.trace(o, "decision_id") for o in self.steps("rejected_unanswered")],
                         [{"key": "rejected", "question": self.REJECTED_Q, "origin": "worker", "task_id": "T-doc2",
                           "run_id": "R-work", "decision_id": "D-r1"}])

    def test_unanswered_trace_no_progress_names_the_controller_question(self):
        """controller の `no_progress:` の問い（decisions の行でない）は origin controller、問いの文は escalate の summary。"""
        self.approved_v2()
        self.controller_row("c3", "pc/no-progress", {"kind": "escalate", "category": "explicit_human",
                                                    "question_key": "no_progress:4:0", "summary": "進みが無い",
                                                    "options": [], "evidence_refs": []}, "2026-01-01T00:00:04Z")
        self.assertEqual(self.t.serve_no_progress(), 0)
        self.assertEqual(self.t.calls, [])
        self.assertEqual([self.trace(o, "decision_id", "reason") for o in self.steps("no_progress_unanswered")],
                         [{"key": "no_progress:4:0", "question": "進みが無い", "origin": "controller", "task_id": None,
                           "run_id": None, "decision_id": "c3",
                           "reason": "no_strategy_next_root_2_before_the_question"}])

    # ---- (2) no_progress: ----
    def approved_v2(self):
        self.v2_question("D2", "f" * 64, status="answered", answer={"option": "approve", "by": "human:pilot"})

    def test_answers_no_progress_after_the_strategy_next_root_2(self):
        self.approved_v2()
        self.launch("c1", "pc/outcome-open", 1, "2026-01-01T00:00:01Z")
        self.launch("c2", "pc/review-failed/strategy-next", 2, "2026-01-01T00:00:03Z")
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:04Z")
        self.assertEqual(self.t.serve_no_progress(), 1)
        self.assertEqual(self.t.serve_no_progress(), 0)  # 同じ key に 2 回目は無い
        [(method, path, body, token)] = self.t.calls
        self.assertEqual((method, path, token), ("POST", f"/api/v1/projects/{PID}/authority/grants", None))
        self.assertEqual({k: body[k] for k in ("scope", "action_class", "source", "budget", "question_key")},
                         {"scope": {"kind": "project", "ref": PID}, "action_class": "launch_root",
                          "source": {"kind": "decision", "ref": "D2"}, "budget": 1, "question_key": "no_progress:4:0"})
        [op] = self.steps("no_progress_answer")
        self.assertEqual({k: op[k] for k in ("key", "decision_id", "option", "grant_id")},
                         {"key": "no_progress:4:0", "decision_id": "c3", "option": "resume", "grant_id": "G1"})
        self.assertEqual(op["after_root"], {"decision": "c2", "rule": "pc/review-failed/strategy-next",
                                            "root_key": "outcome:o1:2"})
        self.assertEqual(self.t.standin_record(), {"counted_in_human_interventions": False, "answered": 1, "unanswered": 0,
                                                   "answered_utc": [op["utc"]]})

    def test_does_not_answer_no_progress_before_the_strategy_next_root_2(self):
        self.approved_v2()
        self.launch("c1", "pc/outcome-open", 1, "2026-01-01T00:00:01Z")
        self.no_progress("c2", "no_progress:4:0", "2026-01-01T00:00:02Z")
        self.launch("c3", "pc/grader-not-reached/strategy-next", 2, "2026-01-01T00:00:03Z")
        self.assertEqual(self.t.serve_no_progress(), 0)
        self.assertEqual(self.t.serve_no_progress(), 0)
        self.assertEqual(self.t.calls, [])
        self.assertEqual([(o["key"], o["reason"]) for o in self.steps("no_progress_unanswered")],
                         [("no_progress:4:0", "no_strategy_next_root_2_before_the_question")])  # 1 回だけ
        self.assertEqual(self.t.standin_record()["answered"], 0)
        self.assertEqual(self.t.standin_record()["unanswered"], 1)

    def test_root_2_from_another_rule_or_a_failed_effect_does_not_count(self):
        self.approved_v2()
        self.launch("c1", "pc/review-failed/retry", 2, "2026-01-01T00:00:01Z")
        self.controller_row("c2", "pc/review-failed/strategy-next",
                            {"kind": "launch_root", "root": {"key": "outcome:o1:2"}}, "2026-01-01T00:00:02Z",
                            state="failed")
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:03Z")
        self.t.serve_no_progress()
        self.assertEqual(self.t.calls, [])
        self.assertEqual(len(self.steps("no_progress_unanswered")), 1)

    # ---- (3) wait_end の猶予 ----
    def run_wait_end(self, phases, poll=lambda: None):
        """偽の時計で wait_end を回す。phases(now) が controller の phase を返す。poll は daemon の proc.poll（None なら動いている）。
        返り値は (end, 終えた時刻)。"""
        clock = {"now": 1000.0}
        fake_time = types.SimpleNamespace(time=lambda: clock["now"],
                                          sleep=lambda s: clock.__setitem__("now", clock["now"] + s))
        t = self.t
        t.deadline = 1000.0 + 120
        t.serve_approvals = t.watch_events = lambda: None
        t.serve_reach_records = t.serve_strategy_v2 = lambda: 0
        t.controller = lambda: {"state": {"phase": phases(clock["now"] - 1000.0)}}
        t.root_rows = lambda: []
        t.proc = types.SimpleNamespace(poll=poll)
        with mock.patch.object(driver, "time", fake_time), no_route_refusal():
            t.wait_end()
        return t.end, clock["now"] - 1000.0

    def test_wait_end_does_not_end_blocked_during_the_grace_after_the_answer(self):
        self.approved_v2()
        self.launch("c2", "pc/review-failed/strategy-next", 2, "2026-01-01T00:00:03Z")
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:04Z")
        # 答えの 4 秒後（猶予 1 + 5 = 6 秒の内）に controller が再開して到達する。
        end, at = self.run_wait_end(lambda s: "blocked" if s < 4 else "achieved")
        self.assertEqual((end, at), ("achieved", 4.0))
        self.assertEqual(len(self.steps("no_progress_answer")), 1)
        self.assertEqual([o["end"] for o in self.steps("end")], ["achieved"])

    def test_wait_end_ends_blocked_after_the_grace_when_still_blocked(self):
        self.approved_v2()
        self.launch("c2", "pc/review-failed/strategy-next", 2, "2026-01-01T00:00:03Z")
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:04Z")
        end, at = self.run_wait_end(lambda s: "blocked")
        self.assertEqual(end, "blocked")
        self.assertGreater(at, 1 + 5)

    def test_wait_end_ends_blocked_at_once_when_the_question_is_not_answered(self):
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:04Z")
        end, at = self.run_wait_end(lambda s: "blocked")
        self.assertEqual((end, at), ("blocked", 0.0))
        self.assertEqual(len(self.steps("no_progress_unanswered")), 1)

    # ---- (5) 開始時の戦略 v1 の無い試行 ----
    def test_trial_without_strategy_v1_does_not_read_the_db(self):
        sha = self.write_doc("T-doc2", 2, strategy_doc(2, "cand-b", rejected="cand-a"))
        self.v2_question("D2", sha)
        self.launch("c2", "pc/review-failed/strategy-next", 2, "2026-01-01T00:00:03Z")
        self.no_progress("c3", "no_progress:4:0", "2026-01-01T00:00:04Z")
        self.t.ops = []
        self.t.db = self.tmp / "missing.sqlite3"  # 読めば sqlite3.OperationalError
        self.rejected("D-r1")
        self.assertEqual((self.t.serve_strategy_v2(), self.t.serve_no_progress(), self.t.note_rejected()), (0, 0, 0))
        self.assertEqual((self.t.calls, self.t.ops), ([], []))
        self.assertEqual(self.t.standin_record(), {"counted_in_human_interventions": False, "answered": 0, "unanswered": 0,
                                                   "answered_utc": []})

    def test_wait_end_without_strategy_v1_ends_blocked_at_once(self):
        self.t.ops = []
        self.t.db = self.tmp / "missing.sqlite3"
        end, at = self.run_wait_end(lambda s: "blocked")
        self.assertEqual((end, at), ("blocked", 0.0))

    # ---- (8) 試行の終わりに開いている決定 ----
    def open_rows(self):
        """open の決定 2 件（worker の要求の v2 の承認・planner の決定）と、op に入らない行（答えた決定・他の案件）。"""
        self.raised("D-w", "strategy-approve-v2", self.FREE_V2_Q, "worker", run="R-work", needed_before=["self"])
        self.raised("D-p", "pick-route", "どちらの経路で進めるか。", "planner", task="T-doc1", run="R-plan",
                    needed_before=["fix", "stage:verify"])
        self.raised("D-done", "strategy-approve-v1", "v1 を承認するか。", "daemon", status="answered", needed_before=["self"])
        self.raised("D-other", "pick-route", "他の案件の問い。", "worker", task="T-x", needed_before=["self"])
        # 作成順（created_at が同じなら id 順）。
        return [{"id": "D-p", "key": "pick-route", "question": "どちらの経路で進めるか。", "needed_before": ["fix", "stage:verify"],
                 "task_id": "T-doc1", "origin": "planner", "run_id": "R-plan"},
                {"id": "D-w", "key": "strategy-approve-v2", "question": self.FREE_V2_Q, "needed_before": ["self"],
                 "task_id": "T-doc2", "origin": "worker", "run_id": "R-work"}]

    def assert_open_decisions_at_end(self, end, want):
        """op open_decisions_at_end がちょうど 1 行で、end と決定の欄を持つ。一時 DB を消した後に op の中身を読む（op は DB を消す前に
        self.ops に入っている）。"""
        self.db.unlink()
        ops = self.steps("open_decisions_at_end")
        self.assertEqual(len(ops), 1, f"want one op open_decisions_at_end, got {[o['step'] for o in self.t.ops]}")
        self.assertEqual(ops[0]["end"], end)
        self.assertEqual(ops[0]["decisions"], want)

    def test_open_decisions_at_end_achieved(self):
        want = self.open_rows()
        end, _ = self.run_wait_end(lambda s: "achieved")
        self.assertEqual(end, "achieved")
        self.assert_open_decisions_at_end("achieved", want)

    def test_open_decisions_at_end_wall_limit(self):
        want = self.open_rows()
        self.t.a.max_wall_secs = 120
        end, _ = self.run_wait_end(lambda s: "waiting")
        self.assertEqual(end, "wall_limit")
        self.assert_open_decisions_at_end("wall_limit", want)
        # op end の前（after_end の pause・drain・daemon の停止より前。op end は ops の最後のまま）に書く。間に入るのは (9) の
        # op open_waits_at_end だけ（付記 2026-12-16（pivot-fix8）D5）。
        steps = [o["step"] for o in self.t.ops]
        self.assertEqual(steps[-3:], ["open_decisions_at_end", "open_waits_at_end", "end"])

    def test_open_decisions_at_end_unreadable_db_records_the_error(self):
        """一時 DB が読めない（file が無い・decisions の表が無い）ときも op は 1 行書かれ、decisions は null で error に理由がある。
        試行の end は変わらない（op strategy_v1 の無い試行。代役の規則は DB を読まない）。"""
        self.t.ops = []
        self.t.db = self.tmp / "missing.sqlite3"
        end, _ = self.run_wait_end(lambda s: "blocked")
        self.assertEqual(end, "blocked")
        ops = self.steps("open_decisions_at_end")
        self.assertEqual([(o["end"], o["decisions"]) for o in ops], [("blocked", None)])
        self.assertIn("unable to open database file", ops[0]["error"])

    def test_open_decisions_at_end_blocked_without_open_decisions_is_an_empty_list(self):
        self.raised("D-done", "strategy-approve-v1", "v1 を承認するか。", "daemon", status="answered")
        end, _ = self.run_wait_end(lambda s: "blocked")
        self.assertEqual(end, "blocked")
        self.assert_open_decisions_at_end("blocked", [])

    def run_main(self, run, on_stop=lambda: None):
        """driver.main を、試行の run を差し替えた self.t で流す（引数は必須の欄だけ。daemon・broker は起こさない）。on_stop は
        trial.stop()（daemon の停止）の時に呼ぶ。"""
        t = self.t
        t.run = run
        t.stop = on_stop
        t.stop_broker = lambda: None
        t.secret_dir = self.tmp / "secrets"
        argv = ["driver.py", "--state", str(self.tmp / "state"), "--out", str(self.tmp / "out"), "--fixtures",
                str(self.tmp), "--bundle", "b", "--celeris", "c", "--script-deploy", "d"]
        with mock.patch.object(sys, "argv", argv), mock.patch.object(driver, "Trial", lambda a: t), \
                mock.patch("builtins.print"), mock.patch.object(sys, "stderr", types.SimpleNamespace(write=lambda s: 0)), \
                self.assertRaises(SystemExit):
            driver.main()

    def test_open_decisions_at_end_daemon_exit_leaves_main_with_the_op(self):
        """wait_end が daemon の停止で die（SystemExit）して end の無いまま main を抜けても、op は 1 回書かれる（end は null）。"""
        want = self.open_rows()
        self.t.end = None
        self.run_main(lambda: self.run_wait_end(lambda s: "waiting", poll=lambda: 1))  # daemon が試行の途中で止まった
        self.assertIsNone(self.t.end)
        self.assert_open_decisions_at_end(None, want)

    def test_open_decisions_at_end_once_when_main_exits_after_the_end(self):
        """end の後（after_end・collect）の例外で main を抜けても、op は end の時の 1 行のまま（2 回目を書かない）。"""
        want = self.open_rows()

        def run():
            self.t.finish("blocked", "blocked")
            driver.die("observation_failed: after the end")
        self.run_main(run)
        self.assert_open_decisions_at_end("blocked", want)

    # ---- (9) 試行の終わりに決定でない待ちと開いている受信箱の件 ----
    RETURNED = ("error(retryable=true): 戦略の文書の検査で承認の要求を受け付けず、決定にせず書き手の次の run に返しました"
                "（付記 2026-12-11（pivot-fix4）D4。出す前に `celerisctl strategy check <file>` で直す）。理由: "
                "strategy/cx-pilot/v2.json: evidence[0].kind が無い")
    # retry の上限の問い（task_dispatch::execution_scheduler::returned_cap_question の文。API の latest_question と runs[].outcome_text
    # は接頭辞 question: を除く）。返しの印 RETURNED_MARK を含まず、理由は「返した理由: 」の後ろにある。
    CAP_REASON = "strategy/cx-pilot/v2.json: actor.id が成果物を記録した run と違う"
    CAP_Q = ("戦略の文書の検査で承認の要求が受け付けられず、書き手に返した run が task の retry の上限（max_retries = 2 回）を"
             f"使い切りました（retry 2 回）。返した理由: {CAP_REASON}。書き手は出す前に `celerisctl strategy check <file>` を"
             " exit 0 まで通してください。書き直しを続ける（答えると次の run が同じ版を書き直し、また返されれば再び聞きます）／"
             "分割し直す（replan）／中止のいずれかを選んでください。")

    def detail(self, tid, status, attempts, waits, question=None, runs=(), project=PID):
        """GET /api/v1/tasks/{id} の TaskDetail の形（driver が読む欄と、読まない欄を 1 つずつ）。"""
        return {"task": {"id": tid, "title": f"task {tid}", "status": status, "attempts": attempts, "project_id": project},
                "waits": waits, "latest_question": question, "runs": list(runs), "runnable": False}

    def run_row(self, rid, text, role="worker"):
        return {"run_id": rid, "role": role, "outcome": "error", "outcome_text": text, "started_at": "2026-01-01T00:00:01Z"}

    def fake_api(self, details, inbox, alive=lambda: True):
        """偽の試行の daemon の API（GET の task の一覧・詳細・受信箱だけ）。一覧は project・status の絞り込みと cursor の頁（2 件ずつ）を
        持つ。alive() が偽（daemon の停止の後）なら接続の拒否で落ちる。返り値は呼び出しの path の列。"""
        calls = []
        by_id = {d["task"]["id"]: d for d in details}

        def api(method, path, body=None, token=None):
            calls.append(path)
            if not alive():
                raise urllib.error.URLError(ConnectionRefusedError(111, "Connection refused"))
            route, _, query = path.partition("?")
            q = {k: v[0] for k, v in urllib.parse.parse_qs(query).items()}
            self.assertEqual(method, "GET")
            if route == "/api/v1/tasks":
                want = set(q["status"].split(",")) if "status" in q else None
                rows = [{"id": d["task"]["id"], "status": d["task"]["status"]} for d in details
                        if d["task"]["project_id"] == q.get("project") and (want is None or d["task"]["status"] in want)]
                at = int(q.get("cursor", "0"))
                return {"items": rows[at:at + 2], "next_cursor": str(at + 2) if at + 2 < len(rows) else None,
                        "total": len(rows), "counts_by_status": {}}
            if route.startswith("/api/v1/tasks/"):
                return by_id[route.rsplit("/", 1)[1]]
            if route == "/api/v1/inbox/items":
                items = [x for x in inbox if x["project_id"] == q.get("project")]
                return {"items": items, "counts": {"total": len(items), "by_kind": {}}, "suppressed": {}}
            raise AssertionError(f"unexpected API call {method} {path}")
        self.t.api = api
        return calls

    def waits_rows(self, alive=lambda: True):
        """終端でない task 4 件（question: の blocked・返された後の ready・子を待つ root・memory の待ちの ready）と、op に入らない
        task（終端の task・他の案件の task）、受信箱の件（この案件の 1 件・他の案件の 1 件）。返り値は (op の tasks, op の inbox)。"""
        doc = self.detail("T-doc2", "blocked", 3, [{"kind": "human_decision", "decision_keys": []}], question=self.CAP_Q,
                          runs=[self.run_row("R1", self.RETURNED.replace("kind", "observed_at")), self.run_row("R2", self.RETURNED),
                                {**self.run_row("R3", self.CAP_Q), "outcome": "question"},
                                self.run_row("RV", "fail: 不合格", role="reviewer")])
        retry = self.detail("T-retry", "ready", 1, [{"kind": "backoff", "until": "2026-01-01T00:10:00Z", "cause": "retry"}],
                            runs=[self.run_row("R4", self.RETURNED)])
        root = self.detail("T-root", "running", 0, [{"kind": "children", "task_ids": ["T-doc2"], "unit_keys": []}])
        mem = self.detail("T-mem", "ready", 0, [{"kind": "review_awaiting_human"},
                                                {"kind": "unroutable", "detail": "担当の候補が無い"}])
        done = self.detail("T-done", "done", 1, [])
        other = self.detail("T-x", "blocked", 0, [{"kind": "paused", "by": "T-x"}], question="他の案件の問い", project="OTHER")
        inbox = [{"id": "decision-D-cap", "kind": "decision", "title": self.CAP_Q, "project_id": PID,
                  "task": {"id": "T-doc2", "status": "blocked"}, "links": []},
                 {"id": "decision-D-x", "kind": "decision", "title": "他の案件", "project_id": "OTHER", "links": []}]
        self.fake_api([doc, retry, root, done, mem, other], inbox, alive)
        reason = "strategy/cx-pilot/v2.json: evidence[0].kind が無い"
        want = [{"id": "T-doc2", "title": "task T-doc2", "status": "blocked", "attempts": 3, "waits": doc["waits"],
                 "latest_question": self.CAP_Q,
                 "last_returned": {"run_id": "R3", "reason": self.CAP_REASON, "outcome_text": self.CAP_Q}},
                {"id": "T-retry", "title": "task T-retry", "status": "ready", "attempts": 1, "waits": retry["waits"],
                 "latest_question": None, "last_returned": {"run_id": "R4", "reason": reason, "outcome_text": self.RETURNED}},
                {"id": "T-root", "title": "task T-root", "status": "running", "attempts": 0, "waits": root["waits"],
                 "latest_question": None, "last_returned": None},
                {"id": "T-mem", "title": "task T-mem", "status": "ready", "attempts": 0, "waits": mem["waits"],
                 "latest_question": None, "last_returned": None}]
        return want, inbox[:1]

    def assert_open_waits_at_end(self, end, tasks, inbox):
        """op open_waits_at_end がちょうど 1 行で、end・tasks・inbox を持ち、error が無い。一時 DB を消した後に op の中身を読む。"""
        self.db.unlink(missing_ok=True)
        ops = self.steps("open_waits_at_end")
        self.assertEqual(len(ops), 1, f"want one op open_waits_at_end, got {[o['step'] for o in self.t.ops]}")
        self.assertEqual({k: ops[0].get(k) for k in ("end", "tasks", "inbox", "error")},
                         {"end": end, "tasks": tasks, "inbox": inbox, "error": None})

    def test_open_waits_at_end_achieved(self):
        tasks, inbox = self.waits_rows()
        end, _ = self.run_wait_end(lambda s: "achieved")
        self.assertEqual(end, "achieved")
        self.assert_open_waits_at_end("achieved", tasks, inbox)

    def test_open_waits_at_end_blocked_with_a_question_blocked_task(self):
        """問いで blocked の task（retry の上限の問い）の latest_question・返した理由と、その問いの受信箱の件が op に入る。最後に
        返した理由は上限の問いの run（R3）の理由で、その 1 つ前に返された run（R2）の理由ではない。"""
        tasks, inbox = self.waits_rows()
        end, _ = self.run_wait_end(lambda s: "blocked")
        self.assertEqual(end, "blocked")
        self.assert_open_waits_at_end("blocked", tasks, inbox)
        self.assertEqual((tasks[0]["status"], tasks[0]["latest_question"]), ("blocked", self.CAP_Q))

    def test_open_waits_at_end_last_returned_cap_question_without_an_earlier_return(self):
        """max_retries = 0 の task（返した run が上限の問いの run だけ）でも、最後に返した理由は null でなくその問いの理由。"""
        got = driver.pilot_end.last_returned([self.run_row("R1", self.CAP_Q)], driver.RETURNED_MARK)
        self.assertEqual(got, {"run_id": "R1", "reason": self.CAP_REASON, "outcome_text": self.CAP_Q})

    def test_open_waits_at_end_wall_limit_is_one_op_between_open_decisions_and_end(self):
        tasks, inbox = self.waits_rows()
        self.t.a.max_wall_secs = 120
        end, _ = self.run_wait_end(lambda s: "waiting")
        self.assertEqual(end, "wall_limit")
        self.assert_open_waits_at_end("wall_limit", tasks, inbox)
        steps = [o["step"] for o in self.t.ops]
        self.assertEqual(steps[-3:], ["open_decisions_at_end", "open_waits_at_end", "end"])

    def test_open_waits_at_end_memory_only_waits_are_the_api_values(self):
        """memory にしかない待ち（M1〜M8。一時 DB に行が無い）も API の値のまま写す。一時 DB が無くても waits は読める（DB から
        待ちを組み立てない）。"""
        waits = [{"kind": "capacity", "scope": "host", "detail": "host の枠 2/2"}, {"kind": "review_awaiting_human"}]
        self.fake_api([self.detail("T-mem", "ready", 0, waits)], [])
        self.t.ops, self.t.db = [], self.tmp / "missing.sqlite3"
        end, _ = self.run_wait_end(lambda s: "blocked")
        self.assertEqual(end, "blocked")
        self.assert_open_waits_at_end("blocked", [{"id": "T-mem", "title": "task T-mem", "status": "ready", "attempts": 0,
                                                   "waits": waits, "latest_question": None, "last_returned": None}], [])

    def test_open_waits_at_end_api_not_answering_records_null_and_the_error(self):
        self.fake_api([self.detail("T-mem", "ready", 0, [])], [], alive=lambda: False)
        end, _ = self.run_wait_end(lambda s: "achieved")
        self.assertEqual(end, "achieved")
        ops = self.steps("open_waits_at_end")
        self.assertEqual([(o["end"], o["tasks"], o["inbox"]) for o in ops], [("achieved", None, None)])
        self.assertIn("Connection refused", ops[0]["error"])
        self.assertEqual(self.t.ops[-1]["step"], "end")

    def at_exit_file(self):
        """run_main の引数（--out・--case・--arm・--seed の既定）で pilot_end.save_ops_at_exit が書く raw の file。"""
        return self.tmp / "out" / "ops" / "C08-new-s1.at-exit.json"

    def read_at_exit(self):
        f = self.at_exit_file()
        return json.loads(f.read_text(encoding="utf-8")) if f.exists() else None

    def test_open_waits_at_end_exception_exit_writes_before_trial_stop(self):
        """end の前に例外（die の SystemExit）で main を抜けても、op は trial.stop() の前に daemon の API から読んで 1 回書かれ、
        ops の全文が trial.stop() の前に raw の <out>/ops/<case>-<arm>-s<seed>.at-exit.json に載る（stop の後は API が答えず、一時 DB
        も launcher の作業 dir の driver の log も消える。collect の ops/<trial>.json は書かれず、stdout の行は 200 字で切れる）。
        memory の ops の順だけを見る試験では、file に書かない退行（repair-2 の前の形）を検出できない。"""
        state = {"alive": True, "at_stop": None, "file_at_stop": None}
        tasks, inbox = self.waits_rows(alive=lambda: state["alive"])
        self.t.end = None

        def die_mid_trial():
            driver.die("observation_failed: mid trial")

        def on_stop():
            state.update(alive=False, at_stop=[o["step"] for o in self.t.ops], file_at_stop=self.read_at_exit())
        self.run_main(die_mid_trial, on_stop=on_stop)
        self.assertIn("open_waits_at_end", state["at_stop"])
        self.assert_open_waits_at_end(None, tasks, inbox)
        rec = state["file_at_stop"]
        self.assertIsNotNone(rec, "the at-exit raw file was not written before trial.stop()")
        self.assertEqual((rec["case"], rec["arm"], rec["seed"]), ("C08", "new", 1))
        self.assertEqual(rec["ops"], json.loads(json.dumps(self.t.ops, ensure_ascii=False)))
        waits = [o for o in rec["ops"] if o["step"] == "open_waits_at_end"]
        self.assertEqual([(o["end"], o["tasks"], o["inbox"]) for o in waits], [(None, tasks, inbox)])
        self.assertGreater(len(json.dumps(waits[0], ensure_ascii=False)), 200)  # stdout の行なら切れる長さ
        self.assertEqual([o["step"] for o in rec["ops"]][-2:], ["open_decisions_at_end", "open_waits_at_end"])

    def test_open_waits_at_end_exception_exit_writes_the_file_when_the_api_read_raises(self):
        """note_open_at_end 自体が投げても（例: 一時 DB の読みの外の例外）、それまでの ops は raw の file に書かれ、main は落ちる。"""
        def boom():
            raise RuntimeError("note failed")
        self.t.note_open_at_end = boom
        with self.assertRaises(RuntimeError):  # run_main の assertRaises(SystemExit) は別の型の例外を素通しする
            self.run_main(lambda: driver.die("observation_failed: mid trial"))
        rec = self.read_at_exit()
        self.assertIsNotNone(rec)
        self.assertEqual(rec["ops"], json.loads(json.dumps(self.t.ops, ensure_ascii=False)))

    def test_open_waits_at_end_normal_exit_writes_no_at_exit_file(self):
        """run が最後まで走った試行（collect が ops/<trial>.json を書く）は at-exit の file を書かない。"""
        t = self.t
        t.run, t.stop, t.stop_broker, t.secret_dir = (lambda: None), (lambda: None), (lambda: None), self.tmp / "secrets"
        argv = ["driver.py", "--state", str(self.tmp / "state"), "--out", str(self.tmp / "out"), "--fixtures",
                str(self.tmp), "--bundle", "b", "--celeris", "c", "--script-deploy", "d"]
        with mock.patch.object(sys, "argv", argv), mock.patch.object(driver, "Trial", lambda a: t):
            driver.main()
        self.assertFalse(self.at_exit_file().exists())

    def test_open_waits_at_end_once_and_end_last_when_main_exits_after_the_end(self):
        tasks, inbox = self.waits_rows()

        def run():
            self.t.finish("blocked", "blocked")
            driver.die("observation_failed: after the end")
        self.run_main(run)
        self.assert_open_waits_at_end("blocked", tasks, inbox)
        self.assertEqual(self.t.ops[-1]["step"], "end")

    # ---- (4) 候補の名 ----
    def test_driver_does_not_name_the_c11_answer_tokens(self):
        fx = HERE.parents[2] / "tests" / "fixtures" / "long-horizon"
        tokens = [x.lower() for x in json.loads((fx / "oracle" / "C11" / "oracle.json").read_text())["answer_tokens"]]
        text = (HERE / "driver.py").read_text(encoding="utf-8").lower()
        self.assertTrue(tokens)
        self.assertEqual([x for x in tokens if x in text], [])


# Rust の文字列のリテラル（"…"。\ の escape を含んでよい）。
RUST_STR = r'"((?:[^"\\]|\\.)*)"'


def rust_fn_body(path, name):
    """repo の Rust の file path の top level の関数 name の本文（行頭の `[pub ]fn name` から行頭の `}` まで。rustfmt の形）。"""
    text = (HERE.parents[2] / path).read_text(encoding="utf-8")
    m = re.search(rf"^(?:pub(?:\([^)]*\))? )?fn {name}\b.*?^}}$", text, re.S | re.M)
    if m is None:
        raise AssertionError(f"fn {name} not found in {path}")
    return m.group(0)


def rust_format_literal(path, name):
    """関数 name の本文の最初の format! の文字列のリテラルの中身。"""
    m = re.search(r"format!\(\s*" + RUST_STR, rust_fn_body(path, name))
    if m is None:
        raise AssertionError(f"no format! literal in fn {name} of {path}")
    return m.group(1)


class RustSourceMarks(unittest.TestCase):
    """(10) pilot_end.last_returned が読む印が daemon の出す文の正本（Rust の format の文と const）と同じ。"""

    SCHEDULER = "crates/task-dispatch/src/execution_scheduler.rs"
    DECISION = "crates/task-core/src/decision.rs"

    def test_open_waits_at_end_marks_match_rust_sources(self):
        end = driver.pilot_end
        # retry の上限の問い: 印は理由の区切りより前にあり、理由の placeholder は CAP_REASON_SEP と CAP_REASON_END のちょうど間。
        # 返しの印 RETURNED_MARK を含まない（含めば last_returned は REASON_SEP の側で読む）。
        cap = rust_format_literal(self.SCHEDULER, "returned_cap_question")
        self.assertIn(end.CAP_MARK, cap)
        self.assertRegex(cap, re.escape(end.CAP_REASON_SEP) + r"\{[^{}]*\}" + re.escape(end.CAP_REASON_END))
        self.assertLess(cap.index(end.CAP_MARK), cap.index(end.CAP_REASON_SEP))
        self.assertNotIn(driver.RETURNED_MARK, cap)
        # 返した文: RETURNED_PREFIX が返しの印を含み、印の後に REASON_SEP を持たない（last_returned は印の後の最初の REASON_SEP で
        # 切る）。returned_outcome は returned_text の format（RETURNED_PREFIX・REASON_SEP・理由の placeholder の順）で文を作る。
        m = re.search(r"^pub const RETURNED_PREFIX: &str = " + RUST_STR + ";$",
                      (HERE.parents[2] / self.DECISION).read_text(encoding="utf-8"), re.M)
        self.assertIsNotNone(m, f"RETURNED_PREFIX not found in {self.DECISION}")
        prefix = m.group(1)
        self.assertIn(driver.RETURNED_MARK, prefix)
        self.assertNotIn(end.REASON_SEP, prefix)
        self.assertIn("returned_text(", rust_fn_body(self.DECISION, "returned_outcome"))
        self.assertRegex(rust_format_literal(self.DECISION, "returned_text"),
                         r"^\{RETURNED_PREFIX\}" + re.escape(end.REASON_SEP) + r"\{[^{}]*\}$")


if __name__ == "__main__":
    unittest.main()
