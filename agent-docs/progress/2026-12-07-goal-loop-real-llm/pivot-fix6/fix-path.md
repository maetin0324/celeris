---
title: pivot-fix6 fix-path — replay の維持に task-ops の変更が必要
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: blocked
updated: 2026-12-13
---
# pivot-fix6 fix-path

未完了。予約 key の拒否だけでは採用済み計画の replay が変わるため、Objective の指示に従い replan を申告する。
製品の変更は残していない。完了日は未設定。

## 実装前 brief

1. 根本原因: 計画の決定は文書照合を通らず、戦略承認の key を占有できる。加えて replay が新規採用と同じ検証関数を使う。
2. 責務 owner: 予約拒否は `task-core::execution_plan::validation::validate_v3`。既存計画の復元は `task-ops::replay::topological_order`。
   architecture-map の「実行計画」「決定の要求・plan/phase gate」の行を確認した。
3. 既存の再利用先: `normalized_decisions`、`strategy::approval_decision_key`、`InvalidDecision`、既存 `topo_sort` と `materialized_order`。
4. 選択肢: ADR D1 の予約拒否を採る。ただし先に replay の検証依存を解く必要があり、別 crate の変更が必須なので範囲を広げず止める。
5. 新しい状態・分岐・fallback・port: 製品には追加していない。上限の特別な値を見て予約拒否を回避する分岐も追加しない。
6. 撤去対象: 予約 key を一般の計画決定として受け付ける挙動。今回は未撤去。
7. 不変条件: 一般決定、worker の `strategy_approval_check`、代役の条件、既存 events、採用済み計画の replay を維持する。

## 確認した阻害要因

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

基準は `$CELERIS_WU_BASE`。同期は行っていない。製品コードは元に戻しており、修正前の結果を修正後の成功と扱わない。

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

## 未解決

受け入れ条件0（v2_question_ 全成功）、1（all-targets clippy）、2（通常 worker 承認の回帰確認）、3（採用済み計画の replay 維持）は未達。
修正後の v2_question_ の全成功を報告しない。この文書差分の test-affected 成功は製品修正の成功ではない。

## 提案

replan で `task-ops/src/replay.rs` とその回帰試験を製品変更の範囲に追加し、ADR D1 に復元経路の扱いを追記する。
既存のトポロジカル順序の計算を新規採用の意味検証から分け、replay がその同じ計算を再利用する案を検討する。
その後、計画直下・unit 内の予約接頭辞拒否、一般決定の維持、通常 worker 承認と既存計画の replay を試験する。
上限値を replay の識別 flag に使う回避策や、replay 内で予約 key を消す回避策は置かない。
control-ts の規則9bの生成文は worker の result.json という提出先を明示していないため、後続で明示する余地がある（今回は変更しない）。

## 本番への移行

製品差分・DB変更・本番操作・実 LLM の実行は無し。移行は行わない。

## commit

- `pivot-fix6 fix: record replay validation conflict requiring replan`
