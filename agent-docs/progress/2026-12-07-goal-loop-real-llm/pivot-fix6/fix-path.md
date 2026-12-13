---
title: pivot-fix6 fix-path — 計画の戦略承認 key の予約と replay の維持
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
updated: 2026-12-13
completed: 2026-12-13
---
# pivot-fix6 fix-path

完了日: 2026-12-13（実装と対象試験。workspace all-targets の範囲外 lint と工程 check は未解決節を参照）。

人が 2026-12-13 15:22Z・15:41Z に今回限りで承認した範囲で、予約 key 拒否、replay の順序計算の分離、key 定義の配置を修正した。以下の初回・前回の証拠は当時の結果として残し、今回の結果を末尾に追記する。

## 実装前 brief

1. 根本原因: 計画の決定は文書照合を通らず、戦略承認の key を占有できる。加えて replay が新規採用と同じ検証関数を使う。
2. 責務 owner: 予約拒否は `task-core::execution_plan::validation::validate_v3`。既存計画の復元は `task-ops::replay::topological_order`。
   architecture-map の「実行計画」「決定の要求・plan/phase gate」の行を確認した。
3. 既存の再利用先: `normalized_decisions`、`strategy::approval_decision_key`、`InvalidDecision`、既存 `topo_sort` と `materialized_order`。
4. 選択肢: ADR D1 の予約拒否を採る。人が承認したとおり、新規採用の意味検証とトポロジカル順序計算を分離する。
5. 新しい状態・分岐・fallback・port: 新規計画の予約 key 拒否条件を追加。状態・fallback・port は追加しない。
6. 撤去対象: 予約 key を一般の計画決定として受け付ける挙動、replay の上限なし意味検証への依存。
7. 不変条件: 一般決定、worker の `strategy_approval_check`、代役の条件、既存 events、採用済み計画の replay を維持する。

## 初回の調査と範囲追加の根拠

`crates/task-ops/src/replay.rs::topological_order` は `ExecutionLimits::permissive()` と human の `PlanContext` で
`validate_with` を呼び、エラーなら unit の入力順に戻す。この順序は `rebuild_work_units_and_runs` と
`apply_replan_step` が `seq` の復元に使う。permissive は上限を緩めるだけで、新しい予約 key 拒否は免除されない。

一時診断では既存 fixture `v3-browser.json` の units を逆順にし、h1 を `strategy::approval_decision_key(2)` に置き換え、
参照する `needs_decisions` も更新した。修正前の検証は成功するが、採用時の順序と replay のエラー時の順序が異なる。

- 採用時: p1, p1-note, integrate-phase-1, p2-a, p2-b, integrate-phase-2, p3, integrate-phase-3
- エラー時: p1-note, p1, integrate-phase-1, p2-b, p2-a, integrate-phase-2, p3, integrate-phase-3

診断は実際の `validate_with` と `materialized_order` を呼んだもの。task-ops の replay 全体を実行した試験ではない。
一時診断の source は run の artifacts の `replay-probe.rs`、候補差分は `candidate-validation.patch` に保存した。
診断用の関数 `v2_question_probe_historical_replay_order` と一時的な `validate_v3` の変更は提出差分から除去した。
`validate_v3` の候補は `approval_decision_key(0)` の末尾の 0 を除いて接頭辞を導き、2つ目の定数を作っていない。

## 指示文の確認

`crates/` を `strategy-approve` / `approval_question` で検索した。
planner の prompt (`task-worker/src/claude_code/prompt.rs`) は一般の計画決定を説明するが、戦略承認を計画の decisions に書くよう明示していない。
`task-core/src/proposal_review.rs` の採用文は成果物と承認 key を示すが、計画の decisions を指定しない。
生成文・worker 承認経路・代役・dispatcher 本体・control-ts は変更していない。

## 証拠

基準は `$CELERIS_WU_BASE`。同期は行っていない。以下は初回提出時の調査結果。今回の修正後の結果は後節に分ける。

- `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 100、4件中1成功・3失敗（修正前）。`before.log`。
- 一時診断: `cargo nextest run -p task-core -E 'test(v2_question_probe_historical_replay_order)' --success-output immediate` → exit 0、1件成功。`replay-before.log`。
- 予約拒否を一時適用した同じ診断（`--failure-output immediate`）→ exit 100、1件失敗。permissive の検証も `InvalidDecision` で失敗した。`replay-after.log`。
- 診断の変更は全て復元済み。以下は提出時の HEAD の内容で実行（以後は検査結果の文書追記のみ、同期なし）。
- `cargo clippy --workspace -- -D warnings` → exit 0（1分03秒、vendor deno_core の既存 deprecated warning）。`clippy-workspace.log`。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 101。変更していない `task-api/tests/parent_checkpoint_live.rs:664` の `double_ended_iterator_last` と `campaign/src/ops_r1_intake_tests.rs:336` の `type_complexity`。範囲外のため修正しない。`clippy.log`。
- `cargo fmt --all -- --check`、`git diff --check` → exit 0、差分なし。
- `sh scripts/dev/check-doc-links.sh` → exit 0、check-doc-links: ok。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0、496 files。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `bash scripts/dev/test-affected.sh --list` → exit 0、対象 crate なし。
- `bash scripts/dev/test-affected.sh` → exit 0、repo health pass、検査器・gate の試験成功。対象 crate が無いため Rust の試験は実行していない。`test-affected.log`。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、変更 path はこの進捗ファイルのみ。

## 今回の変更

- `task-core::execution_plan::validation::validate_v3`: `normalized_decisions` が集める plan-level / unit-level の key を検査する。
  `strategy_ref::approval_decision_key(0)` から版の末尾を除いて予約接頭辞を導き、別の定数は置かない。
  接頭辞全体を拒み、`InvalidDecision` に worker の `result.json` と `strategy::approval_question` の案内を含める。
- 同 module の `plan_topological_order`: 既存 `topo_sort` を新規検証と replay が共用するための関数。
  `internal_view` の工程順と unit key による既存の順序規則を維持する。意味検証を含めない。
- `validate_with` / `validate_v3` と `task-ops::replay::topological_order` が同じ関数を使う。
  replay は予約 key の削除や上限値による識別をせず、採用済み spec から seq を復元する。
- 既存の `v2_question_*` 4 件は変更していない。追加の core 試験は計画直下・unit 内の予約接頭辞と一般決定を検査する。
  追加の ops 試験は unit を逆順にした旧計画の events から seq を復元し、入力順 fallback との差を検出する。
  既存の worker 文書検査だけではこの2つの不変条件を検出できなかった。
- ADR D1 に復元経路を追記した。worker 承認・代役・dispatcher・control-ts・評価条件は変更していない。

## 修正後の証拠（提出時の HEAD で実行）

基準は `$CELERIS_WU_BASE`。同期は無し。提出時の HEAD の内容で実行（以後は証拠文書の追記のみ）。

- 条件0: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed（既存4件・追加2件）、4346 skipped。`v2-final.log`。修正前は4件中3失敗、exit 100。
- 条件2・3: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/) | test(/execution_plan::tests/) | test(/replay::tests/) | test(/strategy_doc_type/)'` → exit 0、117 passed、4235 skipped。`regression-final.log`。
  正規の worker 承認、文書無しの拒否、一般決定、旧計画・replan の replay を含む。
- 条件1: `cargo clippy --workspace -- -D warnings` → exit 0。`clippy-workspace-final.log`。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 101。`clippy-all-targets-after.log`。
  範囲外の既存 lint: task-api の parent_checkpoint_live.rs:664 と parent_checkpoint_shadow.rs:574（double_ended_iterator_last）、同 :772・:978（needless_borrows_for_generic_args）、
  task-worker の adapter.rs:600（type_complexity）と cluster_login/tests.rs:1336（manual_contains）。修正していない。
- `bash scripts/dev/check-health.sh` → exit 1。`health-final.log`。
  必須不合格は deps.cycle の1件（既存55単位の循環が56単位へ拡大）。新しい execution_plan → strategy の依存が原因。
  size.responsibility-growth は pass。`validate_v3` の本体行は増やさず、決定の形と予約 key の検査を `plan_decision_errors` に置いた。
- `bash scripts/dev/test-affected.sh --list` → exit 0、task-core と task-ops の逆依存 crate、web 型検査・unit、ts-verify の検査が対象。`affected-list.log`。
  `test-affected.sh` 本体は Objective の指示どおり工程の check に委ねる。今回の候補の health は不合格なので完了扱いにしない。
- `cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0。`clippy-scoped-final.log`。
- `cargo fmt --all -- --check` → exit 0、差分なし。`fmt-final.log`。
- `sh scripts/dev/check-doc-links.sh` → exit 0、ok。`sh scripts/dev/check-adr-numbers.sh` → exit 0、496 files。
- `sh scripts/dev/progress-index.sh --check`、`git diff --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、validation とその試験・replay とその試験・ADR・この記録の6 path のみ。
  dispatcher 本体・control-ts・凍結対象は差分なし。


## 承認後の定義移動

人の 2026-12-13 15:41Z の今回限りの許可に従い、`strategy_ref::approval_decision_key` に本体を移し、`strategy` から同名で再公開した。
`plan_decision_errors` は leaf の定義を使い、validation → strategy の依存を除去する。定数・key の値・worker 承認の条件は増やしていない。
ADR D1 に配置の理由を追記した。前節の replan の阻害要因は今回の health 検査で解消を確認した。

実装前 brief: 原因は validation → strategy の循環依存。owner は既存 leaf の `strategy_ref`。
既存の関数本体を移動して再公開する案を採用し、状態・分岐・fallback・port は追加しない。
strategy 内の旧本体を撤去し、key の値・一般決定・worker 承認・既存 replay を対象の117件で確認する。

## 今回の再検査（提出時の HEAD の内容で実行）

基準は `$CELERIS_WU_BASE`。同期は無し。以下の検査後は証拠文書だけを更新する。

- 条件0: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed、4346 skipped。`v2-approved.log`。
- 条件2・3: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/) | test(/execution_plan::tests/) | test(/replay::tests/) | test(/strategy_doc_type/)'` → exit 0、117 passed、4235 skipped。`regression-approved.log`。
  plan-level / unit-level の接頭辞拒否、一般決定、通常 worker 承認、採用済み計画の replay を確認した。既存試験は弱めていない。
- 条件1: `cargo clippy --workspace -- -D warnings` → exit 0。`clippy-approved.log`。
- `cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0。`clippy-scoped-approved.log`。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 101。範囲外の既存 lint: `task-api/tests/parent_checkpoint_live.rs:664` の `double_ended_iterator_last`、`campaign/src/ops_r1_intake_tests.rs:336` の `type_complexity`。`clippy-workspace-all-approved.log`。条件1の workspace all-targets 合格は満たしていない。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → exit 0。WU基準でも `deps.cycle` と `size.responsibility-growth` は pass、検査器・gate の試験も成功。`health-wu-approved.log`。
- `cargo fmt --all -- --check`、`git diff --check` → exit 0、差分なし。
- `bash scripts/dev/check-health.sh` → exit 0。`deps.cycle` と `size.responsibility-growth` は pass、検査器・gate の試験も成功。`health-approved.log`。
- `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`、`sh scripts/dev/progress-index.sh --check` → exit 0（links ok、496 files、progress ok）。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、承認済み8 path のみ。dispatcher の本体・control-ts・凍結対象に変更無し。
- `test-affected.sh` 本体は Objective の指示どおり工程 check に委ねる。全体 nextest・release gate・実 LLM・本番操作は実行していない。

## 未解決・提案

workspace の all-targets clippy の範囲外 lint は今回の変更対象にしない。`test-affected.sh` は Objective の許可に従い工程 check に委ねる。
実 LLM・本番操作は実施していない。stub と runbook は後続 WU の担当。

control-ts の規則9bの生成文は worker の result.json という提出先を明示していないため、後続で明示する余地がある（今回は変更しない）。

## 本番への移行

DB migration・本番設定の変更は不要。リリース後、新規の /3 計画は予約 key を含むと拒まれる。
承認を求める worker は、文書を記録し `result.json` の decisions に正規の問いを出す。既存の採用済み events は変更せず replay できる。

## commit

- `pivot-fix6 fix: record replay validation conflict requiring replan`

- `pivot-fix6 fix: implement reserved keys and record dependency blocker`

- `pivot-fix6 fix: move approval key definition to leaf module`

## 工程 check の不合格と計画の問題（run 01M9R2PK7BSA9K715TT000EEYG）

前回の提出の後、計画の check 2 本が不合格だった。どちらも、この WU の範囲で成果を直しても通らない。コードは変えていない。

- 範囲 check（許可は `crates/task-core/src/(execution_plan/|strategy/)` とこの記録）→ exit 1。範囲外として挙がったのは
  `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`、`crates/task-core/src/strategy_ref.rs`、`crates/task-ops/src/replay.rs`、
  `crates/task-ops/src/replay/tests.rs`。4 つとも人が 2026-12-13 15:22Z・15:41Z に「今回だけ認める」と許可した path だが、check の正規表現は更新されていない。
- `bash scripts/dev/test-affected.sh && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check` → exit 101。
  test-affected.sh は通り、clippy の all-targets が範囲外の既存 lint で落ちた（task-worker の `adapter.rs:600` の type_complexity と
  `cluster_login/tests.rs:1336` の manual_contains、task-api の `parent_checkpoint_live.rs`・`parent_checkpoint_shadow.rs`、campaign の `ops_r1_intake_tests.rs`）。
  これらの file は WU の基準から HEAD まで変わっておらず、main ではすでに直っている（`git diff HEAD main -- <file>` に差分がある）。
- 提出時の HEAD で再実行: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed、4346 skipped。

計画への提案: (a) 範囲 check の許可に上の 4 path を加える。(b) main を task branch に取り込んでから check を流すか、clippy を
`-p task-core -p task-ops -p task-dispatch --all-targets` に絞る（どちらも前回 exit 0 を確認済み）。

## 計画の問題の申告が届かなかった理由（run 01M9R3QTAKBZF9S058B356Z7KB）

前回の run は result.json に `summary` と `yield.plan_issue` を両方書いた。result.json の読み取りの優先順は
`question` > `wait` > `summary` > `yield`（`crates/task-worker/src/result_report.rs:202`）なので、run は done として扱われた。
その後、同じ check 2 本が同じ理由で落ち、WU は retry（2/2）になった。計画は version 3 のまま変わっていない。

今回は `summary` を書かず、`{"yield": {"plan_issue": …}}` だけを書いて計画の問題を申告する。コードは変えていない。

- 提出時の HEAD で実行: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed、4346 skipped。
- 範囲 check を同じ cwd で実行 → exit 1。範囲外は前回と同じ 4 path（ADR、strategy_ref.rs、replay.rs、replay/tests.rs）。
- all-targets clippy で落ちる 5 file（task-worker の adapter.rs・cluster_login/tests.rs、task-api の parent_checkpoint_live.rs・
  parent_checkpoint_shadow.rs、campaign の ops_r1_intake_tests.rs）は、`$CELERIS_WU_BASE` から HEAD まで差分 0、HEAD から main までは差分あり。

replan で引き継ぐもの: この WU の branch `celeris-wu/01M9PGVBDE0TQCM7S1QCSPPV80/fix-path` の commit
『pivot-fix6 fix: implement reserved keys and record dependency blocker』と『pivot-fix6 fix: move approval key definition to leaf module』が実装の本体。

## 計画 v4 での提出（run 01M9R4JAZJS2PE2VMEEBFS2RXP）

計画 v4 は check を人の許可に合わせて直した（範囲に replay.rs・replay/tests.rs・strategy_ref.rs・ADR を加え、clippy を
workspace と変更した 3 crate の all-targets に分けた）。実装は作り直さず、commit『pivot-fix6 fix: implement reserved keys and record dependency blocker』と
『pivot-fix6 fix: move approval key definition to leaf module』のまま。差分を読み、`plan_topological_order` が /1・/2 では `spec.phases`、
/3 では `stages` の順の rank で旧い `topo_sort` 呼び出しと同じ入力を渡すことを確かめた。範囲外の file は直していない。

検査は提出時の HEAD で実行した。基準は `$CELERIS_WU_BASE`。同期はしていない（以後は本節の追記だけ）。

- 条件0: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed、4346 skipped。
  対象は task-core 1 件（plan-level・unit-level の予約接頭辞と一般決定）、task-dispatch 4 件（repro-current の既存試験）、task-ops 1 件（逆順の旧計画の replay）。
- 条件1: `bash scripts/dev/test-affected.sh` → exit 0（813 秒）。nextest 9134 passed・36 skipped、web 777 passed、test-ts-verify 20 passed、
  repo health verdict=pass（deps.cycle pass、size.responsibility-growth pass）。
- 条件1: `cargo clippy --workspace -- -D warnings` → exit 0。`cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0。
  `cargo fmt --all -- --check` → exit 0。`git diff --check` → exit 0。
- 条件2: `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/) | test(/execution_plan::tests/) | test(/replay::tests/) | test(/strategy_doc_type/)'` → exit 0、117 passed。
  `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_approve_leaf/) | test(/strategy_approval/) | test(/tree_decisions/)'` → exit 0、32 passed（worker の承認の要求の経路）。
- 条件3: 計画 v4 の範囲 check を同じ cwd で実行 → exit 0。変更 path は validation.rs・execution_plan/tests.rs・strategy/mod.rs・strategy_ref.rs・replay.rs・replay/tests.rs・ADR・この記録の 8 つ。
- 条件4: `git grep -h 'pub fn approval_decision_key' -- crates/` は 1 行（strategy_ref.rs）、replay.rs は `plan_topological_order` を使う → check exit 0。
