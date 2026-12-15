---
title: pivot-fix7 fix-question — worker の承認の要求を検証した文書から approval_question の問いで開く
tasks: [01M9WPT84ZFPJFX1ZACGX82HNN]
status: done
updated: 2026-12-15
---
# pivot-fix7 fix-question — worker の承認の要求を検証した文書から approval_question の問いで開く

完了日: 2026-12-15。ADR 2026-12-07-goal-loop-real-llm-loop の付記 2026-12-15（pivot-fix7）D1 のとおりに直し、
`worker_approval_question_` の dispatcher の試験 2 件（unit repro-question が足した、直す前に落ちる試験）を通した。
基準は `$CELERIS_WU_BASE`（この WorkUnit の base）。実 LLM の run は起こしておらず、本番には触れていない。

## 実装前 brief

1. 根本原因: `strategy::approval_subject` は問いに name と sha256 が 1 回ずつあれば通すので、7 回目の試行 1 の問い
   （name と sha256 の間が `、`）は `strategy_approval::violations` を通った。`prepare_worker_decisions_verified` の `verify` は
   `&DecisionSpec` を受けて `Result<(), String>` を返すだけで問いを替えられず、worker の文のまま決定になった。
   症状は driver の代役の `APPROVAL_SUBJECT` に当たらないこと（op `strategy_v2_unanswered`）に出た。
2. 責務 owner: 文書の検査と組み立ての材料は `crates/task-ops/src/project_snapshot/strategy_approval.rs`、問いの文の唯一の定義は
   `task_core::strategy::approval_question`、受け付けと問いの置き換えは `crates/task-core/src/decision.rs` の
   `prepare_worker_decisions_verified`。
3. 既存の再利用先: `approval_subject`（id・版・sha256 の取り出し）、`approval_question`、`progress_lines`（WorkerProgress の行）、
   付記 pivot-fix4 D4 の書き手への差し戻し（`returned`）。
4. 選択肢: (a) 形の違う問いを差し戻す、(b) 検証した文書から問いを組み立てる。付記 D1 の理由（出し直しの run が要らない、
   代役の照合を広げない、`approval_subject` を締めない）で (b)。照合の読み直し（`used.get`）は file を読まずに同じ文へ直す必要が
   あるので、検査の引数を `question`（問いの文だけから正規の文を返す）と `verify`（file を読む検査）の 2 つを持つ trait にした。
   `verify` が文を返す形にすると、読み直しの照合のために正規の文を作る所がもう 1 つ要る（二重の実装）ので採らなかった。
5. 新しい状態・分岐・fallback・port: trait `task_core::decision::RequestCheck`（`prepare_worker_decisions_verified` の引数の型。
   呼び元は dispatcher の `worker_decisions` の 1 か所）と `WorkerDecisionBatch::rewritten`（元の問いを進行の行に渡すための欄）。
   DB の列・event の種類・切替 flag・fallback は足していない。
6. 撤去対象: 検査を通った worker の問いをそのまま決定にする挙動（`verify` の閉包の型 `FnMut(&DecisionSpec) -> Result<(), String>`）を
   消し、trait に置き換えた。試験の `prepare_worker_decisions` の `|_| Ok(())` は試験専用の `Unchecked` にした。
7. 不変条件: 検証を通った `strategy-approve-v<n>` は `approval_question` の形で開き、元の問いは WorkerProgress に残る。
   approve・reject の無い options の承認の要求は決定にならず書き手に返る。同じ `result.json` の読み直しで新しい決定・
   `rejected` のまとめを作らない。承認でない key・検査に通らない要求・planner の予約 key（pivot-fix6）の扱いは変えない。

## 変えたもの

- `crates/task-core/src/decision.rs`: trait `RequestCheck`（`question`・`verify`）を足し、`prepare_worker_decisions_verified` の
  引数 `verify` を `check: impl RequestCheck` にした。`used.get` の照合は `check.question` の文で比べる。`verify` を通った要求は
  正規の文があれば問いを替え、key と元の問いを `WorkerDecisionBatch::rewritten` に入れる。`progress_lines` は
  `REWRITTEN_PREFIX`（「…Celeris が組み立てた問いに替えて開きました（付記 2026-12-15（pivot-fix7）D1）」）、key、元の問いの全文の 1 行を出す。
- `crates/task-ops/src/project_snapshot/strategy_approval.rs`: `strategy_approval_check` は `StrategyApprovalCheck` を返し、
  `RequestCheck` を実装する。`question` は承認の key の要求について `subject`（`approval_subject` のうち版が key と同じもの。
  `violations` と共用）から `approval_question` を返す。`verify` は文書の検査に `options_violation`（options の key に `approve` と
  `reject` の両方が無ければ `Rule::Shape`、path `options`）を足した。
- dispatcher（`tree_units.rs::worker_decisions`）は変えていない。呼び元の試験（task-ops `strategy_rewrite_tests.rs`、
  celerisctl `strategy_tests.rs`）は `strategy_approval_check(..).verify(&spec)` に合わせた（期待は変えていない）。
- 試験を 1 件足した: task-core `decision::tests::worker_approval_question_is_rewritten_and_a_reread_opens_nothing`。
  守る不変条件は、問いが検査の文に替わり元の問いが進行の行に残ること、記録済みの正規の問いと worker の元の問いの読み直しで
  決定もまとめも作らないこと（対照: 記録済みの問いが違えば今どおり人に出す）。既存の batch の試験は問いを替えない検査だけで
  走り、dispatcher の `worker_approval_question_` は 1 回の読みしか見ないので、読み直しの照合の誤りを検出できない。
- ADR 付記 pivot-fix7 D1 に「実装（unit fix-question）」の 1 項を足した。

## 証拠（提出時の HEAD で実行）

| command | exit | 要点 |
|---|---|---|
| `cargo nextest run --status-level pass -p task-dispatch -p task-core -E 'test(worker_approval_question_) \| test(v2_question_)'` | 0 | 8 passed（`worker_approval_question_` の dispatcher 2 件・task-core 1 件、`v2_question_` 5 件） |
| `cargo nextest run -p task-dispatch -p task-ops -p task-core -p celerisctl -E 'test(worker_approval_question_) \| test(v2_question_) \| test(strategy) \| test(decision)'` | 1 | 291 件中 290 passed。落ちた 1 件 `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item` は作業ツリーに control-ts の `node_modules`（esbuild）が無いため（`build-bundle.mjs` の ERR_MODULE_NOT_FOUND）。下の test-affected では通った |
| `bash scripts/dev/test-affected.sh` | 0 | 1251 秒。nextest 9137 passed・36 skipped、web 777 passed（108 files）、ts-verify 20 passed、repo_health_gate all checks passed |
| `cargo clippy --workspace -- -D warnings` | 0 | 警告なし（vendor の deno_core の deprecated の警告は既存で、-D の対象外の依存） |
| `cargo clippy -p task-core -p task-ops -p celerisctl -p task-dispatch --all-targets -- -D warnings` | 0 | 警告なし |
| `cargo fmt --all -- --check` | 0 | 差分なし |
| `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` | 0 | 健全性の検査が通った（size.responsibility-growth を含む。dispatcher の関数の行は増やしていない） |

## commit（件名）

- `pivot-fix7 fix-question: worker の承認の要求を検証した文書から approval_question の問いで開く`
- `pivot-fix7 fix-question: 記録`

## 未解決事項

- 既に開いている形の違う問いの決定は、付記 D1 のとおり自動で閉じず書き換えない（この WU の範囲外）。
- stub の手順（`test-strategy-pivot-stub.sh`）での確かめは unit stub-e2e が行う。

## 提案

- 無し。
