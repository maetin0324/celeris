---
title: pivot-fix8 retry-reason — 書き直しの retry で返した理由を次の run の prompt に載せる
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
updated: 2026-12-16
---
# pivot-fix8 retry-reason（WU、(b) の前半）

完了（2026-12-16、run 2）。文書の検査で返された run の次の run の prompt に、返した理由（違反の全部）が載るようにした。ADR `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md` の付記
pivot-fix8 D2 の前半: 返した理由を前回の run の節で次の run に渡す。違反の全部を 1 回で返す部分は unit violations-all が持つ。

## run 1 でしたこと

- 再現の試験を先に書いた: `crates/task-dispatch/src/dispatcher/tests/strategy_doc_type/returned_reason.rs`
  - `returned_reason_next_run_atomic_prompt_carries_all_violations`（atomic の run。`settle_task_run_decisions` の経路）
  - `returned_reason_next_run_leaf_prompt_carries_all_violations`（木の root の leaf の run。`return_to_writer` の経路）
  - 1 本目の書き手の run は型に合わない v2（`rejected_by` が文字列）を書き、承認の要求の options から approve・reject を外す。1 回の
    検査が違反 2 件（型の誤りと options の誤り）を返す。2 本目の run は正しい v2 を書く。各 run の prompt は全 harness が通る
    `task_worker::claude_code::build_prompt` で作って残す。
  - 確かめること: 2 本目の run の prompt に節「## 前回の run が返された理由」があり、違反 2 件がその節に載る。1 本目の run の
    prompt にはこの節が無い。
- 直す前に落ちることを確かめた（WU の base の上に試験だけを足した木で実行）:
  - `cargo nextest run -p task-dispatch -E 'test(/returned_reason_next_run_/)'` → exit 100、2 tests run: 0 passed, 2 failed。
    2 件とも `returned_reason.rs:130`（次の run の prompt に見出しが無い）で落ちた。前提の assert（書き手の run が 2 本、1 本目の
    outcome に `RETURNED_PREFIX` と違反 2 件）は通った。
- codex・pi・acp の prompt: codex は `claude_code::build_prompt`（`crates/task-worker/src/codex.rs:723`）、pi と acp は
  `build_prompt_with_skill_list`（`pi.rs:199`・`acp.rs:849`・`acp.rs:1034`）で、これは `build_prompt` に skill の一覧を足すだけ。
  別の組み立ては無い。

## 実装前 brief

1. 根本原因: 返した理由は前回の run の `Event::WorkerFinished.outcome` の文にだけ残る。前回の run の節
   （`dispatcher/work_units.rs` の `previous_check_failure_lines`）は `WorkUnitChecksFailed` だけを読み、WU の run にだけ
   `WorkUnitPromptContext.previous_check_failures` で渡す。atomic の run には節が無い。症状は書き手の retry の prompt が同じになること。
2. 責務 owner: 文の書式は `task_core::decision`（`RETURNED_PREFIX`・`returned_outcome`）。次の run の文脈は dispatcher の run の
   context の組み立て（`worker_task.rs` の `run_worker`）、節は `task-worker` の `claude_code/prompt.rs`。
3. 既存の再利用先: `previous_check_failure_lines` とその試験、prompt の節 `previous_check_failures_section`、
   `strategy_doc_type` の `V2Writer`・`setup_with`・`compound_task`。
4. 選択肢と採用:
   - 欄を `RunContext` に 1 つ足す（D2 の書き方）: repo-health の `size.responsibility-growth` の `type_fields`（閾値 40）で落ちる。
     `RunContext` は WU の base で 40 欄ちょうど（`scripts/dev/repo-health/rules/size_growth.py` と同じ数え方で数えた）。41 欄は新しい
     finding になり verdict が fail になる。
   - `RunExtras` に WU の id を足して `run_worker` で使う: `RunExtras` は既に 44 欄で既存の finding（足せば worsened）。
   - atomic の run の範囲を `dispatch_run.rs` で決める: この WU の範囲の check の外。
   - 採用（run 2 で実装する）: `RunContext.interrupt`（ADR-0044 D2、人のコメントで直前の run を止めた本文）と前回の run が返された
     理由を 1 つの欄 `previous_run`（直前の run の終わりについて次の run が知ること）にまとめる。欄の数は 40 のまま。
     前回の run の行は `crates/task-dispatch/src/previous_run.rs` の純粋関数が events だけから作る。この run の WU は
     `WorkUnitTransitioned{to: running, run_id: <この run>}` で、planner の run は `WorkerStarted{run_id: <この run>, role: planner}` で
     分かる（どちらも `dispatch_one` が `run_worker` を起こす前に書く）。WU の run は同じ WU の直前の run（check の不合格と返した理由）、
     atomic の run は WU の run でない直前の worker の run（返した理由）、planner の run は空。`run_worker` の変更は
     `interrupt: extras.interrupt,` の 1 行の置き換えで、関数の行（既存の finding、800 行）を増やさない。
   - 却下: 欄を `ContinuationContext`・`prior_review` に入れる（意味が違う）。別の task が消す予定の `milestone_review` をこの WU で消す
     （範囲の外の `result_report.rs`・`task_ops::milestone_review` が残り、別の task と重なる）。health の例外を足す（方針の変更）。
5. 新しい状態・分岐・fallback・port: 無し（DB の列・event の種類・切替 flag を足さない）。
6. 撤去対象: `WorkUnitPromptContext.previous_check_failures`、`dispatcher/work_units.rs` の `previous_check_failure_lines`、
   `RunContext.interrupt`（`previous_run.interrupt` に移す）、`claude_code/prompt.rs` の `previous_check_failures_section`、
   preamble の決定の要求の節の「次の run の前置きに理由は載りません」。
7. 不変条件: 返された run の次の run の prompt に理由（違反の全部）が載る（`returned_reason_next_run_*`）。WU の check の不合格は
   今どおり次の run に載る（`work_unit_check_failures` の試験）。返した文を解く関数は `task_core::decision` の 1 つ。
   `run_settlement`・`max_retries`・認可の問いは変えない。

## run 2 でしたこと

run 1 は再現の試験だけを commit して終わったので、celeris の check（再現の試験と test-affected）がその試験で落ちた。run 2 で直した。

- 返した文の読み戻し: `task_core::decision::returned_reasons`（`returned_outcome` の逆）。書く側（`returned_outcome`・
  `progress_lines`）と読み戻しは同じ書式の関数 `returned_text` を使う。返した文を解く関数はこの 1 つだけ。
- 前回の run の文脈: `crates/task-dispatch/src/previous_run.rs` の純粋関数 `context(events, run_id, interrupt)`。同じ系列（同じ WU の run、
  または WU に属さない worker の run）の 1 つ前の run について、check の不合格の行と返した理由を作る。planner の run は空。
- 欄: `RunContext.previous_run`（`PreviousRunContext { interrupt, check_failures, returned }`）。brief では行の一覧 1 つにまとめる案だったが、
  check の不合格と返された理由で書き手への指示が違う（check の節だけが `plan_issue` の申告を案内する）ので欄を分けた。
- 節: `crates/task-worker/src/claude_code/prompt/previous_run.rs` の「## 前回の run が返された理由」を、WU の run と atomic の run の両方で
  目的の後に出す。どちらの理由も無い run の prompt は変わらない。
- 前置き: 決定の要求の節の「次の run の前置きに理由は載りません」を「返した理由（違反の全部）は次の run の前置きの「前回の run が
  返された理由」の節に載ります」に変えた。
- 消したもの: `WorkUnitPromptContext.previous_check_failures`、`dispatcher/work_units.rs` の `previous_check_failure_lines`、
  `RunContext.interrupt`（`previous_run.interrupt` に移した）、`claude_code/prompt.rs` の `previous_check_failures_section`。
- 試験: `previous_check_failure_lines_only_describe_the_immediately_preceding_run` に返した理由・atomic・planner・別の WU の場合を足した。
  task-core に `returned_reason_next_run_reads_back_every_returned_reason`（書式の往復）を足した。既存の試験は欄の移動に合わせて
  読む場所だけを変え、確かめる内容は減らしていない。
- 変えていないもの: `run_settlement`、`max_retries`、認可の問い（`returned_cap_question`）、DB の列、event の種類。新旧の切替は無い。
- 生成物: `docs/protocol/worker-protocol.schema.json` を `UPDATE_SCHEMA=1` で作り直した。`node web/scripts/gen-types.mjs` は差分なし
  （`RunContext` は API の型に出ない）。

## 検査（提出時の HEAD。この記録だけを後から足した）

- 計画の check 1: `cargo nextest run -p task-dispatch -E 'test(/returned_reason_next_run_/)' && cargo nextest run -p task-core -p task-dispatch -p task-worker -E 'test(/returned_reason_next_run_/) | test(/strategy_rewrite_approve/) | test(/previous_check_failure/)'`
  → exit 0。1 本目 2 tests run: 2 passed、2 本目 10 tests run: 10 passed。
- 直す前（run 1、WU の base の上に試験だけを足した木）: `cargo nextest run -p task-dispatch -E 'test(/returned_reason_next_run_/)'` → exit 100、
  2 tests run: 0 passed, 2 failed（2 件とも次の run の prompt に見出しが無い assert で落ちた）。
- 広めの絞った試験（変えた試験 file と task-worker の prompt・前置き・protocol の試験）: 323 tests run: 323 passed、exit 0。
- `bash scripts/dev/test-affected.sh` → exit 0。9149 tests run: 9149 passed、36 skipped。中の check-health は verdict=pass、fail_grade=0、new=0。
  末尾の `rm: cannot remove …/own-eval: Permission denied` は scratch の片付けの警告で、exit には効かない。
- `cargo clippy --workspace -- -D warnings && cargo clippy -p task-core -p task-ops -p task-dispatch -p celerisctl --all-targets -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `node web/scripts/gen-types.mjs --check && sh scripts/dev/progress-index.sh --check` → exit 0（`progress-index --check: ok`）。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head HEAD --policy-version 1 --out "$TMPDIR/health.json"`
  → exit 0、verdict=pass、fail_grade=0、new=0、worsened=0、existing=709（size.responsibility-growth は悪化なし）。
- 範囲の check（計画の `scope` の command）→ exit 0、範囲の外の path なし。
- `wc -l crates/task-worker/src/claude_code/prompt.rs` → 1974 行（1999 から減った）。

## commit（件名）

- pivot-fix8 retry-reason: 返した理由が次の run の prompt に載らない再現の試験（atomic と leaf）と記録の run 1
- pivot-fix8 retry-reason: 前回の run が返された理由（check の不合格と文書の検査）を 1 つの節で次の run の prompt に載せ、WU だけの欄と旧い節を消す
- pivot-fix8 retry-reason: 返した文の書式を 1 つの関数にまとめ、protocol・地図・ADR 付記 D2 に前回の run の欄の形を書く
- pivot-fix8 retry-reason: 記録を done にし、直し方と提出時の検査の結果を書く

## 本番への移行

無し（config・DB の変更は無い）。`RunContext` は run ごとに組み立てて渡す値で、保存した旧い形を読み直さない。

## 未解決事項

- `docs/ops/dag-fault-comparison.md:179` が旧い欄名 `previous_check_failures` を書いている（今は `previous_run.check_failures`）。この WU の
  範囲の check の外なので直していない。closeout か後続で直す。
- 確かめたこと: atomic の task が retry を使い切って上限の問い（`returned_cap_question`。理由を含む）で止まった後は、人が答えても
  コメントで再開しても（`task_ops::comment` は blocked の task へのコメントを問いへの回答 `Event::Answered` にする）、問いの文が
  `context.answers` で次の run に載る。この経路は変えていない。
- 返された run の次の run が供給側の失敗などで何もせずに終わると、その次の run には理由が載らない（直前の run だけを見る。check の
  不合格の今までの動きと同じ）。

## 提案

- 無し。
