---
title: stub-cos — 台本の CoS を /cos/operations に移し、欠けた形 → 422 → 作り直しを送る
tasks: [01M9GYPX19NPZQDVTP1KNT8RF6]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# stub-cos（WU、pivot-fix3）

結論: 台本の CoS を driver から stub harness の CoS の chat run に移した（付記 2026-12-10（pivot-fix3）D4）。driver の `stub_cos_next_version`
（人の token で `POST /api/v1/tasks`）は消した。`stub_harness.py` の `--pivot` の CoS の chat run は、controller の依頼（規則
`pc/review-failed/strategy-replan`）を受けると、受信箱の root の失敗の件に答えずに、run credential の環境変数で `/cos/operations` に
`task.create` を 3 回送る: 試行 2 の欠けた形 → 422 `project_cos_task_needs_project`、parent と project_id を足し genre `doc` のまま →
422 `project_cos_task_unroutable`、genre を外した正しい形 → 作成。driver はその記録（stub-run.jsonl）を ops の `stub_cos_v2_rejected`
（code ごとに 1 行）と `stub_cos_v2`（root・task）に写す。stub の手順（`test-strategy-pivot-stub.sh`）を 1 回流し、exit 0・`end=achieved`・
2 つの 422 の後に v2 の文書 task が作られたことを確かめた。stub の結果は simulated で、実 LLM の有効性に数えない。実 LLM は流していない。本番に触れていない。

## 実装前 brief
1. 根本原因: pivot の stub の手順の台本の CoS（`driver.py` の `stub_cos_next_version`）は、人の token で `POST /api/v1/tasks` に正しい形の
   文書 task を直接送っていた。実 LLM の CoS の経路（CoS の chat run の run credential の `/cos/operations`、案件の thread の CoS の検査）を
   通らないので、試行 2（seed 2）の欠けた形も、fix-create が足した 2 つの 422 も stub で示せなかった。
2. 責務 owner: CoS の振る舞いは CoS の chat run（stub では `stub_harness.py` の CoS の chat run の分岐）。driver は人の代役と raw の記録の
   owner で、CoS の代わりに起票しない。
3. 既存の再利用先: daemon が CoS の chat run に渡す `context.cos_chat`（`inputs`・`projects`・`policy_version`・`credential_env`・`api_base_url`）と
   環境変数 `CELERIS_COS_RUN_CREDENTIAL`（`crates/task-dispatch/src/dispatcher/cos_chat/launch.rs` の `cos_run_env`）。依頼の文は
   `crates/task-dispatch/src/dispatcher/project_decider_ts.rs` の `cos_input_text`。次の版の run の読み手 `write_strategy_next`
   （`NEXT_OBJECTIVE_HEAD`・`NEXT_ROOT`・`NEXT_SUPERSEDES`・`SOURCE_REVISION`）。driver の ops の重複の防ぎ方（`standin_ops`）。
4. 選択肢: (a) driver が CoS の run credential を真似る（driver は credential を持たないので不可）。(b) stub harness の CoS の chat run が
   送る。(b) を採った（ADR D4 の指定。実 LLM の CoS と同じ credential・同じ API の検査を通る）。送り方は、決まった 3 つの body を順に送る案と、
   受けた 422 の code で body を直して送り直す案を比べ、後者を採った。前者は API が別の code を返しても 3 回送り切ってしまう。後者は skill
   strategy-review の拒否の code の表（needs_project → parent と project_id を書く、unroutable → genre を外す）と同じ手で、想定外の code・200・
   届かない応答で止まり、受けた code が記録に残る。
5. 新しい状態・分岐・fallback・port: 無し。stub-run.jsonl の行に欄 `cos` を足した（台本の CoS の記録。daemon・DB は読まない）。ops の step
   `stub_cos_v2_rejected` を足し、`stub_cos_v2` の欄を変えた（`controller_decision` を消し `key` を足した。stub は controller の判断の id を
   知らない）。
6. 撤去対象: `driver.py` の `Trial.stub_cos_next_version` と wait_end からの呼び出し、`--stub-pivot` の help の旧い説明、`stub_harness.py` の
   旧い参照（「driver の台本の CoS が起票する」）。
7. 不変条件: 台本の CoS は規則 `pc/review-failed/strategy-replan` の controller の依頼でだけ送る。送るのは `/cos/operations` の
   `POST /api/v1/tasks` だけで、受信箱の件・決定に答えない。送る順は欠けた形 → parent・project_id → genre なし。正しい形の文面は撤去した
   `stub_cos_next_version` と同じ。driver は API に起票を送らず、記録を (root, code)・root ごとに 1 回 ops に写す。確かめる試験は `test_stub_cos.py`。

## 変えたもの
- `scripts/dev/long-horizon-pilot/stub_harness.py`
  - `strategy_replan_ask`: 入力の文が controller の依頼（1 行目が `【案件の controller からの依頼（人の指示ではない）】`）で、「理由:」の行の規則が
    `pc/review-failed/strategy-replan`、「参照」の行に `task:<root>` と `artifact:<task>/strategy/<id>/v<n>.json` があれば、root と前の版を返す。
  - `next_version_task`: 正しい形の body（title・objective・project_id・parent・execution atomic・max_turns 10・max_wall_secs 600・
    max_retries 0・status ready・reviewer の条件）。文面は撤去した `stub_cos_next_version` と同じで、版の番号は前の版 + 1。
  - `trial2_shape`: 正しい形から parent・project_id・repos を外し genre `doc` を足した欠けた形。
  - `fixed_for`: `project_cos_task_needs_project` → parent（不成功の root）と project_id を足す、`project_cos_task_unroutable` → genre を外す。
    他の code、または直しても body が変わらないときは None（止まる）。
  - `cos_api`: `credential_env` の名の環境変数の値を Bearer にして `api_base_url` からの相対 path に送る（値は記録しない）。HTTP の失敗は
    (status, problem の JSON) で返す。
  - `read_next_version_inputs`: 同じ credential の GET で、request の sha256（`/projects/<p>`）・承認済みの Roadmap の版（`/projects/<p>/roadmap`）・
    前の版の sha256（`/tasks/<文書 task>/artifacts` の同じ名の最後の記録）を読む。案件は `cos_chat.projects` の 1 件。
  - `stub_cos_strategy_next`: 上を組み合わせて多くて 3 回送り、記録（root・supersedes・artifact・sent〈key・shape・status・code・task〉・task・error）を返す。
    idempotency_key は `stub-strategy-next-<root>-<n>` で送るたびに変わる（再配送の run は同じ key で同じ応答になる）。
  - `main`: `--pivot` で `context.cos_chat` のある run だけが上を呼び、stub-run.jsonl の行の `cos` に書く。module の docstring を直した。
- `scripts/dev/long-horizon-pilot/driver.py`
  - `stub_cos_next_version` を消した。
  - `stub_cos_records(home)`: 試行の home の `cos/`（CoS の chat run の成果物の dir `cos/threads/<thread>/workspace/.taskd/chat-runs/<run>/`）の
    stub-run.jsonl から `cos` の行を読む。書きかけの行は飛ばす。
  - `Trial.note_stub_cos`: 2xx でない応答を (root, code) ごとに 1 回 op `stub_cos_v2_rejected`（utc・root・code・status・key・shape）、作った task を
    root ごとに 1 回 op `stub_cos_v2`（utc・root・task・artifact・key）に写す。wait_end は `--stub-pivot` のとき毎秒これを呼ぶ（前の
    `stub_cos_next_version` の呼び出しの場所）。
  - module の docstring と `--stub-pivot` の help を直した。
- `scripts/dev/long-horizon-pilot/test_stub_cos.py`（新規。19 件）: 守る不変条件と既存の試験で検出できない理由は file の先頭に書いた。
  - 依頼の文の解析（規則 9b の依頼・別の規則・人の発言・参照の欠け）と、文の形を Rust の `cos_input_text` の source と照らす試験。
  - 3 回の送信の順と body の形、正しい形が撤去前の文面と一致すること、`write_strategy_next` が objective を読めること、`/cos/operations` の
    `POST /api/v1/tasks` 以外を送らないこと。
  - code の扱い（最初に 200・409・別の 422・届かない・500 で止まる、同じ code の 2 回目で止まる、unroutable が先なら genre だけ外す、
    前提が読めなければ送らない、credential が無ければ送らない）。
  - `cos_api` の Bearer と URL（`urllib.request.urlopen` を差し替える）。
  - `stub_harness.main` を CoS の chat run の request で走らせ、driver の `note_stub_cos` が ops に写すこと（再配送で行が増えない、cos の外の
    stub-run.jsonl と書きかけの行は読まない）、wait_end（`--stub-pivot`）が API に何も送らないこと、`Trial` に `stub_cos_next_version` が無いこと。

## knob `--stub-pivot` の扱い（ADR D4 がこの leaf に任せた点）
残す。意味は「stub の試行で pivot を通す」のまま: driver は stub harness に `--pivot` を渡し（試行 1 の root で oracle の手を写さない、
案件の CoS の chat run が台本の CoS として送る）、wait_end で `note_stub_cos` を呼ぶ。launcher の `LONG_HORIZON_PILOT_STUB_PIVOT=1` も今のまま。
`--harness stub` だけで使える（`--harness config` では argparse が断る。今と同じ）。

## raw の ops の形（stub-e2e への申し送り）
- `stub_cos_v2_rejected`: `{"step", "at", "utc", "root", "code", "status", "key", "shape": {"parent", "project_id", "genre"}}`。(root, code) ごとに 1 行。
- `stub_cos_v2`: `{"step", "at", "utc", "root", "task", "artifact", "key"}`。root ごとに 1 行。旧い欄 `controller_decision` は無い。
- 受けた全部の応答は CoS の chat run の成果物の stub-run.jsonl の `cos.sent` にある。

## 実行した command（提出時の HEAD で実行）
1. `python3 -I scripts/dev/long-horizon-pilot/test_stub_cos.py -v`: exit 0、`Ran 19 tests`・`OK`。
2. 直す前に落ちること: `git archive HEAD`（直す前の commit）の `scripts/dev`・`project_decider_ts.rs`・`tests/fixtures/long-horizon` を `$TMPDIR` に
   展開し、新しい `test_stub_cos.py` だけを置いて走らせた: exit 1、`Ran 19 tests`・`FAILED (failures=1, errors=18)`
   （stub harness に台本の CoS の関数が無い、driver に `stub_cos_next_version` がある）。
3. long-horizon-pilot の Python の試験 9 本を 1 本ずつ: どれも exit 0。`test_driver_standin.py` 20 件、`test_driver_usage.py` 39 件、
   `test_stub_cos.py` 19 件、`test_copy_goal_grader.py` 7 件、`test_pilot_budget.py` 23 件、`test_pilot_daemon.py` 11 件、`test_pilot_drain.py` 15 件、
   `test_pilot_effect.py` 21 件、`test_pilot_gate.py` 44 件。
4. stub の手順 `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$TMPDIR/pivot-e2e"`（stub-e2e の担当の file。変えずに走らせた。LLM 0）:
   exit 0、wall 226 秒（試行 139 秒）。C11 new seed 1 は `end=achieved`、root は `failed,done`、goal_grader の o1 は `reached`。raw の ops の要点:
   - 95.6 秒 `stub_cos_v2_rejected` code `project_cos_task_needs_project` status 422、shape parent false・project_id false・genre `doc`（key の末尾 `-1`）。
   - 95.6 秒 `stub_cos_v2_rejected` code `project_cos_task_unroutable` status 422、shape parent true・project_id true・genre `doc`（`-2`）。
   - 95.6 秒 `stub_cos_v2` artifact `strategy/c11-pilot/v2.json`（`-3`）。続けて `strategy_v2`（代役の approve、selected が v1 と別の候補）、
     試行 2 の root は 127.4 秒、`end` は 131.7 秒。
   - 代役の答えは 1 件（`strategy_v2`）だけで、受信箱の root の失敗の件には答えていない（`standin` の answered 1・unanswered 0）。
5. `bash scripts/dev/test-affected.sh`: exit 0（275 秒）。変えた crate は無い（`--list` は空）。repo-health `verdict=pass`（`new=1` は
   `link.unlinked` の `test_stub_cos.py`。この記録が名を書いたので次の検査では消える。`worsened=1` は `dup.contract` の Python の `UsageError`
   の重複で、この WU が変えていない file）。check-no-pattern-kill・long-horizon-pilot の単体試験・test-git-seed・test-stub-reviewer・
   test-launcher-refusals が通った。
6. `cargo fmt --all -- --check`: exit 0。
7. `cargo clippy --workspace -- -D warnings`: exit 0（71 秒）。
8. `sh scripts/dev/progress-index.sh --check`: exit 0、`progress-index --check: ok`。
9. 範囲の確認 `sh "$CELERIS_WU_SCOPE_PATHS"`: exit 0。変えた path は `scripts/dev/long-horizon-pilot/` の `driver.py`・`stub_harness.py`・
   `test_stub_cos.py` とこの記録だけ。pilot_gate.py・C11 の fixtures・oracle・check_outcome.py・評価器の prompt・承認の記録は変えていない。

## commit
- `pivot-fix3 stub-cos: 台本の CoS を stub の CoS の chat run の /cos/operations に移す`
- `pivot-fix3 stub-cos: 記録 stub-cos.md`

## 未解決事項
- `scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh` の先頭の説明（(b) の「driver の stub_cos_next_version」）は旧いまま。この file は
  並行の WU stub-e2e の担当なので変えていない。stub-e2e が 2 つの 422 の assert と一緒に直す。
- ADR の以前の付記（2026-12-09 unit standin-e2e の節）は `stub_cos_next_version` を書いている。当時の記録なので変えていない。付記 pivot-fix3 D4 が撤去を書いている。

## 提案
- `scripts/dev/test-affected.sh` の long-horizon-pilot の単体試験の一覧に `test_stub_cos.py`（と、今も入っていない `test_driver_standin.py`・
  `test_copy_goal_grader.py`）を足す。今は pilot の script を変えても test-affected がこれらを走らせない。この WU の範囲の外なので closeout か別の task で。
