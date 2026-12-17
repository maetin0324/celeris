---
title: pivot-fix6 closeout — 計画の戦略承認と未回答の出どころ
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: complete
completed: 2026-12-13
updated: 2026-12-13
---
# pivot-fix6 closeout — 計画の戦略承認と未回答の出どころ

完了日: 2026-12-13。基準は `$CELERIS_WU_BASE`。closeout は文書のみを変更した。

## 結論

計画の `/3` 採用で `strategy-approve-v<n>` の予約 key を拒否し、正規の worker 文書確認経路に一本化した。代役が答えなかった決定の key・問い・origin・task・run は driver の raw op に記録される。runbook の usage 確認は現行の呼び出しと定義を両方 grep する形に改めた。

人の依頼は 2026-12-13 01:35Z（operator の取り次ぎ 01M9PGN7DDYS・01M9PFKM6KR7）。この記録は決定的な試験と stub の証拠を扱う。実 LLM の 5 回目の試行 2 は launcher exit 0・pilot-gate pass・3.799387 USD だったが、root の o1:1 は review 3 回で failed（fsync_calls 128 > 8）、その後 `strategy-approve-v2`（decision 01M9PGARCEHWSYESSZFAVF1ETE）が問いに v2 文書を名指さず、代役は `question_names_no_v2_document` で回答しなかった。raw の ops log に `strategy_v2_unanswered` はあるが、問い・key の由来・文書の有無は保存されていない。試行 DB は削除済みなので、実試行の決定作成元は特定不能である。

この制限と、再現環境で特定した planner の計画経路は区別する。code と決定的な試験で確認したのは、planner / 人の `/3` 計画の decisions が文書検査を通らず予約 key の問いを開けたこと。消えた実試行 DB が同じ producer 経路だったとは断定しない。

## 実装前 brief

1. 根本原因: `/3` の plan decisions は一般形・件数などだけを検証し、strategy 文書名・sha256・記録有無を照合せず `strategy-approve-v<n>` を占有できた。症状は自由な問いの決定が開き、同一 key の正しい worker 要求を拒むこと。
2. 責務 owner: `task-core::execution_plan::validation::validate_v3`（予約 key 検証）、`task-ops::replay::topological_order`（採用済み plan の順序復元）、`scripts/dev/long-horizon-pilot/driver.py` の `project_decisions` と未回答 op writer（raw provenance）。
3. 再利用先: `strategy_ref::approval_decision_key`、既存 `plan_topological_order`、worker の `strategy_approval_check` / `approval_question`、driver の `project_decisions` と `no_progress_asks`。
4. 選択肢: 計画の問いを書き換える案や採用時に文書確認を複製する案を採らず、予約接頭辞を計画検証で拒否し worker の既存文書検査を正本とした。replay では新規 plan の意味検証を再実行せず、順序計算だけを共有する。未回答 op は decision 行を再読せず共通の読取・記録 helper を使う。
5. 新しい状態・分岐・fallback・port: 予約 key の拒否条件だけ追加。状態・fallback・port は無し。raw op に由来欄を追加。
6. 撤去対象: 一般の plan decision として予約 key を使える挙動、replay が permissive な新規検証に依存する経路、未回答 op の個別欄転記を共通記録へ置換。
7. 不変条件: 有効な戦略承認は文書を名指す worker 要求だけが開く。文書未記録の worker 要求は returned。代役は approval question 形式でない問いに答えない。events・費用集計・pilot gate・end 後の条件は維持する。

## 原因と経路の証拠

- planner plan: `crates/task-dispatch/src/dispatcher/planner_flow.rs` の `validate_with` → `tree_units.rs::apply_tree_plan_holds` → `crates/task-ops/src/tree_plan.rs::plan_hold_writes`。plan-level と unit-level の decisions を集めて `DecisionRequested` にするが、戦略文書検査は無かった。origin は planner、planner run を記録する。
- human plan: `crates/task-ops/src/execution.rs::adopt_human_plan` → 同じ `plan_hold_writes`。origin は human、run は無い。
- worker `result.json`: `tree_units.rs::worker_decisions` が `task-ops::project_snapshot::strategy_approval::strategy_approval_check` を通し、問いの文書名・sha256・同 task の `ArtifactProduced` と file を検証する。記録なしなら returned となり decision を開かない。
- 同じ key の worker 要求: `task-core::decision::prepare_worker_decisions_verified` は既使用 key を拒否する。再現では planner の無文書 decision が key を占有し、正しい worker の問いは rejected になった。key の接尾辞付与は無い。
- leaf 終了の worker decision は同じ worker 検査を通る。auto-leaf、plan-invalid、tree-limit、knowledge curation は別 namespace の固定 key。replay は既存 event から派生状態を戻す口で、新規 producer ではない。

`v2_question_` は修正前 4 件中 3 件が失敗、1 件成功（exit 100）。失敗は planner / human の自由な問いが開くことと、planner が key を 차지して正規 worker 承認が失われること。文書無し worker を returned にする試験は修正前も成功した。修正後は 6 件全て成功（exit 0）。試験名は `v2_question_planner_plan_must_not_open_unbound_approval`、`v2_question_human_plan_must_not_open_unbound_approval`、`v2_question_plan_key_must_not_shadow_valid_worker_request`、`v2_question_worker_without_recorded_document_is_returned` に加え、core の予約接頭辞検査と ops の旧 plan replay 検査。

driver の `test_unanswered_trace_*` 5 件は、修正前の driver に対して全件失敗（exit 1）。修正後は 5 件成功（exit 0）。worker が同じ key を要求した場合も答えず、op には origin=worker と要求 task/run が残る。dispatcher 承認は origin=daemon、run_id=null。planner / human の由来、rejected summary、controller の問いも記録する。文書未記録 worker 要求は試験で returned となり、決定を開かない。

## 設計判断

[ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-13（pivot-fix6）](../../adr/2026-12-07-goal-loop-real-llm-loop.md) に D1〜D3 を記録した。D1 は plan の予約 key 拒否・worker 経路への一本化、replay の順序計算分離と key 定義を leaf module `strategy_ref` に置く理由。D2 は `strategy_v2_unanswered`・`rejected_unanswered`・`no_progress_unanswered` に残す provenance。D3 は runbook で usage の呼び出しと定義を照合する。

実装で `approval_decision_key` の本体を `strategy_ref` に移し、`strategy` から再公開した。定数・挙動・worker 条件は変えていない。予約 key の拒否後も採用済み計画の replay が順序を維持するよう、既存の topological sort を新規意味検証と分離して共用した。plan 内で予約 key を削除する・上限値を replay 識別に使う案は採っていない。

計画 v4 の経緯: 2026-12-13 15:22Z と 15:41Z の人の今回限りの許可で、fix-path の範囲 check に `crates/task-ops/src/replay.rs`、その回帰試験、`crates/task-core/src/strategy_ref.rs`、`crates/task-core/src/strategy/mod.rs`、ADR を追加した。all-targets clippy は workspace 全体から変更した task-core・task-ops・task-dispatch の3 crate に絞った。以前 workspace all-targets で報告された task-api・task-worker・campaign の lint は main で修復済みで、fix-path の base に無い既存 lintだった。範囲外 file は変更していない。replay 順序の分離と key 定義の移動は上記 ADR の判断に従う。

前提の lint 修復 3 WU は試験の表現のみの同値変更。task-core は slice・array・局所 type alias、task-dispatch は現行 API・不要 clone 除去・同値条件・局所 alias、task-ops は型 alias 化。全て試験の入力・assert・件数を維持し、製品コードを変更していない。各 WU の all-targets crate lint は exit 0。task-core の 1,547 件、task-dispatch の test-affected 4,144 件、task-ops の test-affected 7,333 件等の結果は各 [lint-core](pivot-fix6/lint-core.md)・[lint-dispatch](pivot-fix6/lint-dispatch.md)・[lint-ops](pivot-fix6/lint-ops.md) に記録した。初期の test-affected に runner cache 等の環境失敗があった点も各記録の未解決にある。これらの修復を契機に試験契約を変えていない。

## runbook の修正と確認

「pivot の再試行」確認 4 の usage 行を、旧い `cache_read_tokens: Some(0)` grep から次の両方を要求する command に置換した。最後の `ok` は二つの grep がともに成功したときだけ出る。

```sh
git -C ~/workspace/agent-platform grep -q 'Usage::before_prompt()' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-dispatch/src/dispatcher/review_verdict.rs && git -C ~/workspace/agent-platform grep -q 'fn before_prompt' celeris/01M985CY47M9DDTT43VJNZPJYG -- crates/task-core/src/model.rs && echo "ok: pivot-fix2 D1 usage"
```

runbook には旧い grep の文字列を残していない。経緯は [pivot-fix2 の修正記録](pivot-fix2/fix-zero-cache.md) にある。現行 code では `review_verdict.rs` が `Usage::before_prompt()` を呼び、`model.rs` が `fn before_prompt` を定義する。

## 受け入れ条件と実行結果

- 条件0（runbook の両 grep）: `git grep -q 'Usage::before_prompt()' HEAD -- crates/task-dispatch/src/dispatcher/review_verdict.rs && git grep -q 'fn before_prompt' HEAD -- crates/task-core/src/model.rs && echo 'ok'` → 提出時の HEAD で exit 0、両方一致。
- 条件1（記録と本番移行節）: `test -s agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix6.md && rg -q '^## 本番への移行$' agent-docs/progress/2026-12-07-goal-loop-real-llm/pivot-fix6.md` → exit 0。
- 条件2（link・ADR 番号・進捗索引）: `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`、`sh scripts/dev/progress-index.sh --check` → closeout の提出時 HEAD で各 exit 0。ADR 番号検査は 496 files。
- 条件3（本体検査の根拠、closeout 自身は文書のみ）: fix-path が実装と段の統合時に実施した `bash scripts/dev/test-affected.sh` → exit 0、9,134 nextest passed・36 skipped、web 777 passed、ts-verify 20 passed、repo-health pass。`cargo clippy --workspace -- -D warnings` と3 crate の `--all-targets` clippy、`cargo fmt --all -- --check` も各 exit 0。closeout 提出時 HEAD では `bash scripts/dev/test-affected.sh --list` exit 0（対象 crate なし）、`bash scripts/dev/test-affected.sh` exit 0（repo-health pass、126 検査器試験 OK、Rust 対象なし）、`cargo clippy --workspace -- -D warnings` exit 0（51.73秒、vendor deno_core の deprecated warning 1件）、`cargo fmt --all -- --check` exit 0、`git diff --check` exit 0。fix-path の本体検査の最終結果は [fix-path](pivot-fix6/fix-path.md) に記録した。
- 条件4（修正前後の再現）: 修正前 `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100、4件中3失敗。修正後 `cargo nextest run -p task-core -p task-ops -p task-dispatch -E 'test(/v2_question_/)'` → exit 0、6 passed・4,346 skipped。
- 条件5（未回答 raw provenance）: 修正前 `python3 -I scripts/dev/long-horizon-pilot/test_driver_standin.py -v -k unanswered_trace` → exit 1、5件全失敗。修正後同じ command → exit 0、5件 OK。op は key・問い・origin・task_id・run_id を含む。driver の既存全25試験、usage 48、stub-cos 35、pilot-gate 44、copy-grader 7 も記録上 exit 0。
- 条件6（stub 手順）: `bash scripts/dev/long-horizon-pilot/test-strategy-pivot-stub.sh "$d/out"` → exit 0、壁時計260秒。C11 new s1 は achieved、`runs_after_end` の task/chat run は空、unanswered op 0、pilot-gate gaps 0。stub は plan を出さないため直した plan 経路自体は起こせず、決定的な `v2_question_` 試験 6 件と `unanswered_trace_` 試験 5 件で別々に確認した。詳細は [stub-e2e](pivot-fix6/stub-e2e.md)。
- 条件7（範囲・保護）: fix-path の計画 v4 範囲 check は exit 0、8 path。stub-e2e の protected path diff は exit 0。C11 fixtures、oracle、`check_outcome.py`、`pilot_gate.py`、`collect_usage`、評価 prompt/rubric、`approval-item5.json`、上限、`runs_after_end` 条件は変更なし。

closeout の変更はこの記録と `runbook.md` の2文書のみ。Rust/WU の本体試験は fix-path と段の統合時の証拠を参照し、closeout では文書差分に対する指定 check を実行した。提出時 HEAD で文書検査・grep・workspace の必須検査を実行した。基準は `$CELERIS_WU_BASE`。

## 未解決

- 実 LLM 試行 2 の decision の実際の producer、問い本文、key の由来、文書の記録状態は、試行 DB が削除済みのため未確認。今回の再現で特定した planner / human plan の経路を、当該試行の出どころと同一視しない。
- stub の台本に planner の `/3` plan がなく、直した plan 経路の stub 実行は未確認。台本の task 種別・planner 実装・driver raw 読み取りを足す必要があり、「小さな場面を足すだけ」の範囲ではない。
- 実 LLM の次回試行で初めて追加 provenance が raw に実記録される。この task は実 LLM run を起こさない。
- 上位 goal の最重要条件（実 LLM の失敗→pivot→独立 grader による達成）はこの closeout の成果で達成扱いにしない。

## 提案

次回の承認済み非本番実 LLM 試行で、更新済み driver が `strategy_v2_unanswered` 等に出す key・question・origin・task・run を保存し、planner 経路の再現結果と照合する。失われた旧試行の producer は推測で補わない。

## 本番への移行

本番の config・DB・daemon は変更していない。実 LLM run も起こしていない。コードが release に入った後、運用者は次の再試行前に作業 tree の対象 branch で runbook「pivot の再試行」の確認 4 を実行し、strategy-root / pivot-rule / pivot-fix2〜6 の変更が branch に含まれることを確認する。特に usage の2 grep が両方成功して `ok` が出ることを確認してから、既存の確認 1〜3 と承認期限・case/arm 範囲を確認し、既存の手順で非本番 run を行う。本番昇格・config 書換えはこの task の対象外で、人の既存判断に従う。

## 統合差し戻しと再提出記録（record-recheck）

closeout 時点の単体成功と、その後の工程統合失敗は別の結果である。単体の stub は 260 秒で成功したが、統合 check `integrate-verify/1797189646976-0.log` は launcher exit 1（403秒）、C11 new s1 が `end=wall_limit`・`phase=waiting`・`roots=failed`・wall 306秒（上限300秒）で失敗した。`original-integration.log` に残るこの統合時の raw は消えており、停止した具体的な owner は分からない。過去 checkpoint にある browser SSO `navigation_failed` は旧 checkpoint の事象であり、今回の統合失敗の原因とは記録しない。

`repair-stub-wait` は原因修正を完了していない。LLM 0 の診断を一度行ったが、元の待ちは再現せず、製品・試験コードも変更していない。`diagnostic-out/strategy-pivot-stub/summary.json` では今回の trial は 142秒で achieved、root は `[failed, done]`、stand-in の回答は1件、unanswered は0件、`runs_after_end` は空だった。これは診断 run の成功であり、統合失敗を修復した証拠でも、実 LLM の達成証拠でもない。診断で観測した時系列・限界・未解決は [repair-stub-wait](pivot-fix6/repair-stub-wait.md) に記録した。原因の再現と owner の特定は未解決のまま残す。

再提出時に照合した証拠:

- runbook「pivot の再試行」確認4の現行行は `Usage::before_prompt()`（`review_verdict.rs`）と `fn before_prompt`（`model.rs`）を両方 grep する。両方の一致を再確認し、確認を弱めていない。
- `v2_question_` の記録は修正前4件中3件失敗、修正後6件成功。`unanswered_trace_` は修正前5件失敗、修正後5件成功。試験結果の詳細・raw は上記の各節と fix-path / driver-trace の記録にある。
- 凍結対象を `$CELERIS_WU_BASE` と比較した差分は0。C11 fixtures/oracle、`check_outcome.py`、`pilot_gate.py`、usage 集計、承認記録・上限および end 後条件への変更はない。
- 実 LLM の次回試行で新 driver の provenance が raw に実記録されたかは未確認。旧試行 DB が削除されているため、その決定の producer・問い・key の由来・文書記録状態も引き続き未確認。

### record-recheck 提出時の検査

以下は今回の文書追記後、提出時 HEAD（この WU の基準 `$CELERIS_WU_BASE`）で実行した結果。この WU の変更は進捗文書だけで、Rust/WU の本体変更はない。

- 文書3検査: `sh scripts/dev/check-doc-links.sh` exit 0、`sh scripts/dev/check-adr-numbers.sh` exit 0（496 files）、`sh scripts/dev/progress-index.sh --check` exit 0。
- runbook の現行 code 照合: `git grep -q 'Usage::before_prompt()' HEAD -- crates/task-dispatch/src/dispatcher/review_verdict.rs` と `git grep -q 'fn before_prompt' HEAD -- crates/task-core/src/model.rs` は両方 exit 0。旧 grep を使わず、確認項目を維持。
- `bash scripts/dev/test-affected.sh --list` exit 0、対象 crate なし。`bash scripts/dev/test-affected.sh` exit 0、repo-health pass（required fail 0・new 0、検査器126件 OK）。
- `cargo clippy --workspace -- -D warnings` exit 0、workspace 完了。vendor `deno_core` の `TcpStream::set_linger` deprecated warning 1件を出力。
- `cargo fmt --all -- --check` exit 0、差分なし。
- `git diff --check` exit 0。凍結対象の `git diff --quiet "$CELERIS_WU_BASE" -- scripts/dev/goal-loop-eval/fixtures scripts/dev/goal-loop-eval/check_outcome.py scripts/dev/long-horizon-pilot/pilot_gate.py scripts/dev/long-horizon-pilot/collect_usage.py scripts/dev/long-horizon-pilot/approval-item5.json` は exit 0。`sh "$CELERIS_WU_SCOPE_PATHS"` はこの記録ファイル1件だけを表示。

この再提出は統合時の stub 待ちを解決したものではない。実 LLM の閉ループ達成、本番移行、本番昇格も未達・未実施のままである。

## commit 件名

- `pivot-fix6 adr: document reserved strategy approvals and unanswered provenance`
- `pivot-fix6 fix: implement reserved keys and record dependency blocker`
- `pivot-fix6 fix: move approval key definition to leaf module`
- `pivot-fix6 stub-e2e: record stub run and why the plan path is not staged in the stub`
- `pivot-fix6 stub-e2e: record check results`
- `pivot-fix6 closeout: update runbook usage check and record final evidence`
- `pivot-fix6 record-recheck: record integrated stub failure and unresolved diagnosis`
