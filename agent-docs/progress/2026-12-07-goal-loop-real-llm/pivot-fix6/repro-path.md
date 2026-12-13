---
title: pivot-fix6 repro-path — 文書を名指さない戦略承認の再現
tasks: [01M9PGVBDE0TQCM7S1QCSPPV80]
status: done
updated: 2026-12-13
---
# pivot-fix6 repro-path — 文書を名指さない戦略承認の再現

再現 WU 完了日: 2026-12-13。旧 repro-path の差し戻し履歴を保持し、lint 統合後の repro-current の結果を末尾に記す。製品の修正は未実施で、再現3件は意図して失敗する。

計画の `decisions` は worker の文書検査を通らず、自由な問いで `strategy-approve-v2` を開ける。
これは code と一時 DB で検証する経路であり、消えた実 LLM 試行 DB の決定の出どころを確定したものではない。
製品コード・driver・ADR・runbook・fixtures・評価器・承認記録は変更しない。LLM と本番操作は 0。

## 実装前 brief
1. 根本原因: `/3` の計画の決定は一般の形だけを検査し、戦略文書の name・sha256・記録との照合を通らない。
2. owner: `task-core::execution_plan::validation`（計画の検証）と `task-ops::tree_plan::plan_hold_writes`（決定の生成）。
   `docs/architecture-map.md` の「実行計画（ExecutionPlan/WorkUnit/Run）」「再帰task木」と戦略の参照・承認の照合の行が参照先。
3. 再利用: `strategy_doc_type` の一時 DB・承認済み v1・V2Writer・`run_until_quiet`、`tree` の /3 計画・承認 helper。
4. 選択: 製品の修正は後続 adr / fix-path に任せ、採用の入口と worker の衝突を試験にする。
5. 新しい状態・分岐・fallback・port: 製品には無し。試験は計画拒否と文書を名指す採用のどちらも許す。
6. 撤去: 無し。
7. 不変条件: 戦略承認は文書を名指す。文書未記録の worker 要求は返す。既存試験は計画の同じ key と worker の要求を組み合わせない。

## 開く口の監査
位置はこの WU の製品コード（変更無し）の行番号。

| 口・関数 | code の位置 | 任意の key / 問いで開けるか |
|---|---|---|
| planner の計画の採用 | `crates/task-dispatch/src/dispatcher/planner_flow.rs:997`（validate_with）、`crates/task-dispatch/src/dispatcher/tree_units.rs:39`（apply_tree_plan_holds）→ `crates/task-ops/src/tree_plan.rs:169`（plan_hold_writes、event は :314） | **開ける**。`normalized_decisions` は計画と unit の両方の decisions を集める。文書検査無し。origin Planner、planner run を記録 |
| 人の計画の採用 | `crates/task-ops/src/execution.rs:246`（adopt_human_plan）、:300（prepare_human_plan_adoption）、:421 → 同じ plan_hold_writes | **開ける**。origin Human、run 無し。execution.rs 自身は DecisionRequested を直接作らない |
| 計画の一般検証 | `crates/task-core/src/execution_plan/validation.rs:1736`（validate_v3 内） | validate_shape、key の重複、needed_before、件数を検査。戦略 key の予約と文書検査は無い |
| worker の result.json | `crates/task-dispatch/src/dispatcher/tree_units.rs:384`（worker_decisions、検査 :432、event :474） | 文書無しでは開かない。`crates/task-ops/src/project_snapshot/strategy_approval.rs:33`（strategy_approval_check）、:86（violations）が問いの name・sha256 と同じ task の ArtifactProduced と file を検査し validate_document(Intent::Record) に通す |
| worker の key 衝突 | `crates/task-core/src/decision.rs:672`（prepare_worker_decisions_verified）、:731（used.get） | 文書検査より前に拒否。同じ key・別の問いは lost → rejected のまとめ。元の戦略 key に接尾辞を付けて開く経路ではない |
| leaf の終了 | `crates/task-dispatch/src/dispatcher/worker_finish.rs:561`（worker_decisions 呼び出し）、:573（auto_leaf_request の event） | worker は上記検査を通る。auto-leaf の key は固定の別 namespace |
| auto-leaf の上限 | `crates/task-dispatch/src/dispatcher/auto_leaf.rs:177`（decision_request、key :204） | `auto_leaf_budget:<wu id>:<run id>`。:100 は event の読み手で新規生成ではない |
| planner の失敗 | `crates/task-dispatch/src/dispatcher/planner_flow.rs:367` → `crates/task-core/src/tree/limits.rs:696`（plan_invalid_decision） | `plan_invalid` 系の固定 key。戦略 key を渡せない |
| leaf が大きすぎる・計画の上限 | `crates/task-ops/src/tree_plan.rs:239,258` → `crates/task-core/src/tree/limits.rs:646,538` | `leaf_too_large:` / `limit:` の固定 prefix |
| 木の上限・replan 上限 | `crates/task-dispatch/src/dispatcher/tree_units.rs:696`（raise_node_replan_limit、event :740）、:790（tree_limit_hold_for、event :837） | `limit:` の固定 prefix |
| CoS 代答の人による取消 | `crates/task-core/src/chat/override_op.rs:81`（cos_operation_override_at、event :244） | answered の元の決定を読み、CoS の答えであることを確認して再開。key と元の問いを保持し問いに人向け prefix を追加。元が不正なら不正を再開し得るが、自由な新 key を入力する口ではない |
| KB 整理 | `crates/celeris/src/knowledge_curation.rs:984`（request_human_decisions、event :1041） | key は :51 の `curation-human` 固定 |
| decisions_replace | `crates/task-core/src/store/execution/decisions.rs:56`、呼び手 `crates/task-ops/src/replay.rs:1236` | 渡された行の置換で文書検査無し。製品の呼び手は replay の再構築。既存 event の不正な問いも再現するが、planner / worker の新しい要求を受ける口ではない。events は変えない |

`rg -n 'DecisionRequested|decisions_replace' crates` で producer と読み手・試験を分けて確認した。
`store/events.rs:420` は event から派生行を書く場所であり、新しい要求の選択をしない。
承認の照合は `strategy/mod.rs:507` の human_approval と `strategy/records.rs:52` の approval_request。
key と問いの版が一致し、問いが name と sha256 を持たなければ承認として扱われない。

## 指示文が計画に書かせるか
- `control-ts/src/domains/project_controller.ts:450` の strategyParagraph は承認済みの戦略・selected・反証条件を root objective に書く。
  計画の decisions も新しい承認 key も指示しない。
- 同 file :1204 の review-failed/strategy-replan は次の文書 task を起票し、人の判断を `strategy-approve-v2` で受けるよう CoS に頼む。
  計画と worker result のどちらに書くか、文書の sha256 を問いに書くことまでは指定していない。
- `crates/task-core/src/proposal_review.rs:85` の review_text（:95,101）は「task の成果物を基に決定で承認を求めよ。これは承認ではない」と書く。
  これも `/3` 計画の decisions に書けとは明示しない。ただし計画経路を禁止してもいない。
- よって「planner に計画の decisions を書かせた」はこの文だけでは断定できない。実試行の問い・origin・run が無いことは未解決のまま。

## 試験
追加先: `crates/task-dispatch/src/dispatcher/tests/strategy_doc_type/v2_question.rs`。
既存の試験 module に `mod v2_question` を追加しただけで、製品コードは変更しない。

- (a) `v2_question_planner_plan_must_not_open_unbound_approval`: 文書を生成しない planner の /3 計画。文書のない自由な問いの承認が開かないことを assert。
- (a) `v2_question_human_plan_must_not_open_unbound_approval`: 人の計画 API と同じ adopt_human_plan で同じ契約を assert。
- (b) `v2_question_plan_key_must_not_shadow_valid_worker_request`: 計画の決定は after だけを止め、doc leaf は正しい v2 を記録して正しい問いを出す。計画の key に遮られて正しい承認を失わないことを assert。計画拒否で直す場合は plan_invalid と戦略決定ゼロを確認する。
- (c) `v2_question_worker_without_recorded_document_is_returned`: 正しい問いの形でも ArtifactProduced が無ければ returned が1件、DecisionRequested は0件。

## 前回の証拠（基準は $CELERIS_WU_BASE）
- `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100。4件中1件成功・3件失敗（2.099秒、build を除く）。
  planner / human の自由な問いが open になり、(b) は valid worker approval was lost で失敗。(c) は成功。
  ログ: run の artifacts の `v2-question-nextest.log`。
- `bash scripts/dev/test-affected.sh --list` → exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
- `sh scripts/dev/check-doc-links.sh` / `sh scripts/dev/check-adr-numbers.sh` / `sh scripts/dev/progress-index.sh --check` → 各 exit 0。
- `bash scripts/dev/test-affected.sh` の初回 → exit 2。repo-health は pass（exit 0）、検査器の126試験と gate 検査は通過。
  `/run/user/1001/celeris/check-slots/slot-0.lock: Read-only file system` により Rust 試験は未実行。sandbox 外で同じコマンドを再実行。repo-health と検査器の126試験は再度成功し、bundle を生成して共有検査枠を取得した。
  初回は control-ts の offline pnpm install も失敗し、bundle 未生成の警告があった。
- `cargo fmt --all -- --check` → exit 0。
- `$CELERIS_WU_BASE` との差分 path の集合を3ファイルと照合 → exit 0。製品コードの差分は0。
- `bash scripts/dev/test-affected.sh` の再実行 → exit 100。4,148件中4,145件成功・3件失敗・11件 skip（686.993秒、build を除く）。
  失敗は追加した v2_question_ の3件だけ。nextest の失敗で script が終了したため、その後の doc test には進んでいない。
  ログ: run の artifacts の `test-affected-retry.log`。初回は `test-affected.log`。
- `cargo clippy --workspace -- -D warnings` → exit 0（1分03秒）。ログ: run の artifacts の `clippy.log`。

## commit
- `pivot-fix6 repro-path: reproduce unbound plan strategy approvals` — 試験とこの記録のみ。
- `pivot-fix6 repro-path: record reproduction and validation results` — 再現結果・必須検査の結果・完了日。

## (b)(c) の結果
- (b) 計画の自由な問いが origin Planner・planner run 付きで `strategy-approve-v2` を占めた。
  doc leaf は `ArtifactProduced` を1件記録し、同じ文書の name・sha256 を持つ正しい問いを出した。
  `prepare_worker_decisions_verified` が `the key is already used on this node` で拒否し、origin Worker・worker run 付きの
  `rejected` 決定（needed_before: doc）が開いた。戦略 key の接尾辞付きの行は無い。
  このまとめには正しい文書の問いが引用されるが key は rejected なので approval_request / human_approval の戦略承認にはならない。
- (c) 正しい問いの形でも同じ task に ArtifactProduced が無ければ returned が1件。
  文書不足の理由に ArtifactProduced が入り、DecisionRequested と決定の件数は0件。rejected の人への決定も作らない。
  worker_decisions の返り値を直接確認する試験であり、run の retry 全体は既存 strategy_rewrite_approve_leaf の範囲。

## 未解決
製品修正は後続 fix-path。再現試験の失敗をこの WU で直さない。
実 LLM 試行の消えた DB の出どころは未確認。

## 提案
後続 adr / fix-path は /3 計画の戦略承認 key の予約を検討する。worker の文書検査と代役の回答条件は弱めない。

## 本番への移行
この WU は試験と記録だけ。本番操作・DB変更・設定変更は無い。製品の修正と移行の判断は後続 adr / fix-path / closeout が担当する。

## check 差し戻しの再調査（2026-12-13）

提出時の HEAD（同期なし、基準は `$CELERIS_WU_BASE`）で指定 check をそのまま再実行した。
- `cargo fmt --all -- --check && cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 101。
  fmt は成功し、clippy は task-core 6件・task-ops 2件・task-dispatch 4件の既存試験の lint で失敗した。
  ログ: run の artifacts の `retry-clippy.log`。
- エラーの11ファイルを `git show "$CELERIS_WU_BASE:<path>"` と作業ツリーの bytes で比較 → exit 0、全件同一。
  再現試験の追加による警告ではない。前回の `cargo clippy --workspace -- -D warnings` は `--all-targets` を指定しておらず、この検査の代わりにならない。
- `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100、4件中1件成功・3件失敗。
  (a) planner / human の文書の無い承認、(b) key の占有による正規 worker 要求の喪失を再確認。(c) 文書無しの要求は returned になり成功。
  ログ: run の artifacts の `retry-nextest.log`。

既存 lint の箇所:
- task-core: `chat/triage_tests.rs:1038`（cloned_ref_to_slice_refs）、`parent_checkpoint/tests.rs:381`（useless_vec）、
  `store/project_wake_migration_tests.rs:25`、`strategy/tests/review.rs:358`、`strategy/tests.rs:357,715`（type_complexity）。
- task-ops: `project_snapshot/strategy_tests.rs:275`、`project_snapshot/root_link_tests.rs:312`（type_complexity）。
- task-dispatch: `dispatcher/tests/goal_loop_impl_e2e.rs:1359`（deprecated）、`dispatcher/tests/review_unlaunched_reviewer.rs:112`（clone_on_copy）、
  `dispatcher/tests/human_gates.rs:759`（collapsible_if）、`review/goal_grader_tests.rs:188`（type_complexity）。

この再現 WU の成果を直しても、範囲外の既存11ファイルの lint は解消しない。規約9（範囲外の回避策を置かず replan）に従い、
check は弱めず、上記の既存試験の lint 修復を前提 WU として追加するか、この WU の修正範囲に明記することを提案する。
本 run は再現試験・製品コードを変更せず、記録のみ更新した。完了とは報告しない。
Phase 完了ではないため、前回実施済みの test-affected と workspace clippy の再実行は行っていない。
commit: `pivot-fix6 repro-path: record pre-existing all-target clippy blocker`。

## lint 統合後の再試行で判明した作業木の未同期（2026-12-13）

この run も未完了。統合先 `$CELERIS_WU_TARGET` には前段3 WU の修復があるが、この作業ブランチには無い。
既存の4試験・module 登録は残っており、復元や重複追加は不要だった。製品コードも試験も編集していない。

- 統合先の commit 件名: `integrate wu/lint-core (phase lint)`、`integrate wu/lint-dispatch (phase lint)`、
  `integrate wu/lint-ops (phase lint)`。
- `git merge-base --is-ancestor "$CELERIS_WU_TARGET" HEAD` → exit 1。統合先はこの HEAD の祖先ではない。
- 前節の lint 対象11ファイルを Python で `git show "$CELERIS_WU_BASE:<path>"` と byte 比較 → exit 0、全件同一。
  同時に `git show "$CELERIS_WU_TARGET:<path>"` と比較 → 全11ファイルが異なる。
- `cargo fmt --all -- --check && cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings`
  → exit 101。fmt は成功、task-core の6件・task-ops の2件の既存 lint で終了。
  今回のログは `recheck-all-targets.log`。task-dispatch の全 lint を今回の出力だけから判定していない。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。差分は既存の試験ファイル・module 登録・この記録の3ファイルだけ。
  この補助は初回 snapshot を固定しているため、統合先をこの WU に merge すると他 WU の11ファイルも差分になる。

指定 check 自体の引数は正しい。前提となる lint 修復済みの作業木と、retry でも固定の範囲基準が揃っていない。
範囲外の11ファイルを手修正せず、snapshot・環境変数・検査条件も変更しない。
再計画では、lint 統合済みの基点で repro-path の作業木と範囲 snapshot を作り直し、既存4試験と記録を引き継ぐ。
その上で同じ all-targets check を実行する。修復の二重実装も試験の二重追加も不要。

Phase 未完了のため、test-affected と workspace clippy は今回再実行していない。
前回の test-affected の exit 100（再現3件の既知の失敗）は成功として扱わない。
今回の検査は提出時の HEAD（同期なし、基準は `$CELERIS_WU_BASE`）で実行した。

- 今回の `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100、4件中1件成功・3件失敗。
  planner / human は `unbound approval`、衝突は `valid worker approval was lost` で失敗。
  衝突時の行は `strategy-approve-v2` と `rejected` だけで、接尾辞付きの戦略 key ではない。
  文書なし worker の試験は成功。ログ: `recheck-nextest.log`。
- `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`、`sh scripts/dev/progress-index.sh --check`、
  `git diff --check` → 各 exit 0。
- commit: `pivot-fix6 repro-path: record missing integrated lint prerequisites`。

## run 01M9Q9V19MSRFY9A1T29AJTPWM の再確認（2026-12-13）

未完了。前節と同じ作業木の未同期が継続している。既存4試験と module 登録を再利用し、試験・製品コードは変更していない。
提出時の HEAD（同期なし、基準は `$CELERIS_WU_BASE`）で確認した。

- 指定 check `cargo fmt --all -- --check && cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings`
  → exit 101。fmt は成功。task-core 6件、task-ops 2件、task-dispatch 4件の既存 lint。ログ `current-all-targets.log`。
- 前節の11ファイルを Python で byte 比較 → exit 0。全件が WU base と同一、全件が統合先と異なる。
  統合先には `integrate wu/lint-core (phase lint)`・`integrate wu/lint-dispatch (phase lint)`・
  `integrate wu/lint-ops (phase lint)` がある。修復済みという計画の前提をこの作業木は満たしていない。
- `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100。
  4件中1件成功・3件失敗。planner / human の文書を名指さない問いが開き、衝突では正規の worker 承認が失われる。
  衝突時の行は `strategy-approve-v2` と `rejected`。接尾辞生成ではなく worker 要求の拒否である。
  文書なし worker の要求を returned にする試験は成功。ログ `current-nextest.log`。
- `rg -n 'DecisionRequested|decisions_replace' crates --glob '*.rs'` と主要 producer の本文、
  strategyParagraph・review-failed/strategy-replan・proposal_review の本文を再確認。前節の経路と指示文の記録に変更なし。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、差分は既存試験・module 登録・本記録の3ファイルだけ。

同じ阻害要因が続いているため、done を返さず result.json の yield.plan_issue で再計画を申告する。
必要なのは lint 統合済みの基点での作業木と範囲 snapshot の再作成であり、再現試験の追加や範囲外 lint の再修復ではない。
Phase 未完了のため test-affected と workspace clippy はこの run では再実行していない。
前回 test-affected の既知の exit 100（再現3件の失敗）は成功とは扱わない。
commit: `pivot-fix6 repro-path: reconfirm unchanged lint integration blocker`。

## run 01M9QA6MAHWEY8HJEMTQDVZZPJ の再確認（2026-12-13）

未完了。前提の lint 修復が今回も作業木に届いていない。既存4試験と module 登録を再利用し、試験・製品コードは変更していない。
検査は提出時の HEAD（同期なし、基準は `$CELERIS_WU_BASE`）で実行した。

- 指定 check `cargo fmt --all -- --check && cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings`
  → exit 101。fmt は成功、task-core 6件・task-ops 2件・task-dispatch 4件の既存 lint で失敗。ログ `run-all-targets.log`。
- 既存 lint 対象11ファイルを Python の byte 比較で確認 → exit 0。全11ファイルが WU base と同一、統合先とは異なる。
  統合先の先頭には `integrate wu/lint-ops (phase lint)`・`integrate wu/lint-dispatch (phase lint)`・
  `integrate wu/lint-core (phase lint)` がある。
- `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100、4件中1件成功・3件失敗。
  planner / human は文書を名指さない承認、衝突は `valid worker approval was lost` で失敗。文書なし worker は成功。
  ログ `run-nextest.log`。衝突は接尾辞の生成ではなく、同じ key の worker 要求を拒否して `rejected` にまとめる経路である。
- producer の検索と plan_hold_writes・worker_decisions・key 衝突の判定・strategyParagraph・proposal_review の本文を再確認。
  本記録の経路・指示文の結論に変更なし。
- `sh "$CELERIS_WU_SCOPE_PATHS"` と `git diff --name-only "$CELERIS_WU_BASE"` → exit 0。
  差分は既存試験・module 登録・本記録の3ファイルだけで製品コードの差分は0。

指定 check の引数は正しい。必要なのは lint 統合済みの基点で作業木と範囲 snapshot を作り直すことである。
同じ前提不足が繰り返されているため、範囲外の lint を直したり check を弱めたりせず、`yield.plan_issue` で運用者に再計画を依頼する。
Phase 未完了のため test-affected と workspace clippy は今回再実行していない。
過去の test-affected の exit 100（再現3件の既知の失敗）は成功とは報告しない。
commit: `pivot-fix6 repro-path: record persistent missing lint prerequisite`。


## repro-current: lint 統合済みの新作業木（2026-12-13）

run: `01M9QE02GKGS019FJS2XGTWSF0`。基準は `$CELERIS_WU_BASE`。この節が今回の結果で、上の未同期・未完了の節は旧 WU の履歴。

### 前提と復元範囲

- 開始時の HEAD に `integrate wu/lint-core (phase lint)`、`integrate wu/lint-dispatch (phase lint)`、
  `integrate wu/lint-ops (phase lint)` がある。開始時の `git diff "$CELERIS_WU_BASE" HEAD --stat` は差分0。
- 既存 lint 対象11ファイルを Python から `git show` で byte 比較した。全件が `$CELERIS_WU_BASE` と同一、
  失敗 WU の `celeris-wu/01M9PGVBDE0TQCM7S1QCSPPV80/repro-path` と異なる（exit 0）。
- 試験復元前の `cargo fmt --all -- --check` → exit 0。
- 試験復元前の `cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0。
  ログは今回の run の artifacts の `pre-fmt.log`・`pre-clippy.log`。依存 vendor の deno_core の既存 warning はあるが検査は成功。
- failed repro-path の新規 `strategy_doc_type/v2_question.rs` と本記録を `git show` で回収し、現在の
  `strategy_doc_type.rs` に `mod v2_question;` の登録行だけを追加した。古い module 全体・製品コード・lint 対象ファイルは復元していない。
  試験4件は既存成果のまま再利用し、重複させていない。
- `rg -n 'DecisionRequested|decisions_replace' crates --glob '*.rs'` と producer の本文を再確認した。
  上の経路表の位置と結論は現在も同じ。`strategyParagraph`・`review-failed/strategy-replan`・`proposal_review::review_text` も再読した。
  計画に承認を書かせたと断定する材料は無く、実試行の DB が消えたため出どころは未確認。

### 今回の検査

検査は提出時の HEAD の内容で実行（同期なし）。

- 復元後の `cargo fmt --all -- --check` → exit 0。
- 復元後の `cargo clippy -p task-core -p task-ops -p task-dispatch --all-targets -- -D warnings` → exit 0。
  ログ: `post-fmt.log`・`post-clippy.log`。復元前後とも lint 修復が保たれた。
- `cargo nextest run -p task-dispatch -E 'test(v2_question_)' --no-fail-fast` → exit 100、4件中1件成功・3件失敗。
  ログ: `v2-question-nextest.log`。planner / human は `unbound approval`、衝突は `valid worker approval was lost` で失敗。
  (b) の ArtifactProduced 1件の assert は通過し、決定の行は `strategy-approve-v2` と `rejected`。
  `the key is already used on this node` による worker 要求の拒否であり、戦略 key への接尾辞生成ではない。
  (c) の文書なし worker は returned 1件・DecisionRequested 0件を確認して成功。
- `bash scripts/dev/test-affected.sh --list` → exit 0。対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
- 旧 WU の試験との byte 比較と試験数確認 → exit 0。既存4件と完全一致。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更は本記録・新規試験・module 登録の3ファイルだけ。
- `sh scripts/dev/check-doc-links.sh`、`sh scripts/dev/check-adr-numbers.sh`、`sh scripts/dev/progress-index.sh --check`、
  `git diff --check` → 各 exit 0。

- `bash scripts/dev/test-affected.sh` 初回 → exit 2。repo-health pass、検査器・gate の試験は通過したが、
  `/run/user/1001/celeris/check-slots/slot-0.lock: Read-only file system` で Rust 試験は未実行。
  control-ts の offline install も失敗し bundle を生成できなかった。ログ: `test-affected.log`。
  通常の共有 check-slot にアクセス可能な権限で同じコマンドを再実行した。

- `bash scripts/dev/test-affected.sh` 再実行 → exit 100。4,148件中4,145件成功・3件失敗・11件 skip（666.060秒、build・枠待ちを除く）。
  失敗は復元した planner・human・key 衝突の3件だけ。文書なし worker は成功。nextest の失敗で終了し doc test は未実行。
  repo-health と検査器の試験は成功し、bundle を生成して共有検査枠を取得した。ログ: `test-affected-retry.log`。
  cleanup は一時ディレクトリ内の own-eval の Permission denied を報告したが、試験の集計は上記のとおり。検査全体を成功とは報告しない。

- `cargo clippy --workspace -- -D warnings` → exit 0。ログ: `workspace-clippy.log`。
- 最終の範囲確認と `git diff --check` → exit 0。差分3ファイルのみで製品コードの変更0。

### 今回の commit

- `phase 1: pivot-fix6 repro-current: restore existing reproduction tests on lint-integrated base`

### 未解決と引き継ぎ

製品修正は後続 adr / fix-path が担当する。意図して失敗する再現試験を含むため、段 fix の統合は fix-path の後に行う。
本 WU は実 LLM・stub 全体・本番操作を実施しない。stub の確認は後続 stub-e2e が担当する。
