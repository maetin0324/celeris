---
title: strategy-root / ts-launch — launch_root が承認済みの戦略の版・selected の候補・反証の条件を objective と refs に書く
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: blocked
updated: 2026-12-08
---
# strategy-root / ts-launch（WU）

完了日: 2026-12-08

基準は `$CELERIS_WU_BASE`。[ADR 2026-12-07-goal-loop-real-llm-loop](../../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）の (2)（TS の `refs`）と (3)（objective の段落）を TS の `launch_root` に実装した。Rust の
snapshot の導出・`validate_launch`（unit snapshot）、`LaunchRootMeta`・checkpoints（unit root-link）には触れていない。LLM の run・
実 LLM の pilot は起こしていない。本番に触れていない。

## 実装前 brief
1. 根本原因: `control-ts/src/domains/project_controller.ts` の規則 10（`launch_root`）が objective を Outcome・先の root・
   retry の理由・依頼の原文だけで組み、snapshot の承認済みの戦略を読まない。さらに `parseInput` は欄の集合を固定しており、
   unit snapshot が足した `strategy` の欄を持つ snapshot を `unknown field strategy` で断る。
2. 責務 owner: TS の領域 `project_controller.ts`（型 `ProjectSnapshot`・`RootSpec`、`parseInput`、`decide` の規則 10）。
3. 既存の再利用先: Rust の `SnapshotStrategy`・`RootSpec.refs`・`validate_root_refs`（unit snapshot）、TS の `truncate`・`strList`・
   objective の組み立て（`filter` で空の要素を落とす形）、fixture の生成 `project_proposal_fixture.rs` と `compare.mjs`。
4. 選択肢: (a) 付記 (3) のとおり、戦略の段落を先の root の続きの後・`retry.why` の前に置き、依頼の原文を最後に残す。
   (b) 依頼の原文の後に置く。(b) では `objectiveMax`（8000 字）の切り詰めで戦略の行が先に切れる。(a) を採った。
5. 新しい状態・分岐・fallback・port: 無し。入力の任意の欄 `strategy`（Rust の導出の欄の写し）と出力の欄 `refs` を足しただけ。
   `strategy` が無い・null の snapshot は「承認済みの戦略が無い」として読む（Rust の `Option` と同じ。新旧の切替ではない）。
6. 撤去対象: 無し（置き換える旧い経路は無い）。ファイル先頭の I11 の注記を「依頼文・Outcome の文と、承認済みの戦略の
   selected の候補の 4 欄だけを写す」に直した。
7. 不変条件と試験: 戦略がある snapshot の root は objective に付記 (3) の段落、refs に `strategy_ref` を持つ。戦略が無い snapshot の
   root は objective・refs（空）・key が base と同じ。続きの root・retry の root も同じ段落を同じ位置に持つ。依頼の原文が長くても
   戦略の行は切れない。試験は下の表。

## 変更
- `control-ts/src/domains/project_controller.ts`
  - 型 `SnapshotStrategy`（Rust の `SnapshotStrategy`・`SnapshotSelectedCandidate` と同じ欄）、`ProjectSnapshot.strategy?`、
    `RootSpec.refs`、`POLICY.strategyLineMax`（256。Rust の `SHORT_TEXT_MAX`）。
  - `parseInput`: `strategy` を任意の欄に足し、`parseStrategy` が欄の集合と型を確かめる（Rust の `deny_unknown_fields` と同じ欄）。
  - 規則 10: `strategyParagraph` が付記 (3) の段落を作り、objective の「先の root の続き」の後・`retry.why` の前に置く。`refs` は
    戦略があれば `[strategy_ref]`、無ければ `[]`。`key`・`title`・`acceptance`・`continues_root_ids` は変えない。
  - 付記 (3) にない細目: 候補の title も 1 行の上限（256 字）で切る（文書の上限は候補の title 2000 字（`strategy::TEXT_MAX_CHARS`）・stop_when の 1 項目 500 字（`LIST_ITEM_MAX_CHARS`）で、objective に
    長い 1 行を入れない）。title が 256 字以下なら段落は付記の文と同じ。
- `control-ts/src/domains/project_controller.test.ts`: describe `project_controller strategy root` に 7 件（下の表）。
- `crates/task-core/src/project_proposal_fixture.rs`: 行 `approved_strategy_may_launch`（`strategy` つきの snapshot、許す行動は
  `first_outcome_may_launch` と同じ）。`control-ts/fixtures/project_controller/invariants.jsonl` を
  `cargo run -q -p task-core --example dump-project-controller-fixtures` で作り直した（19 行 → 20 行。既存の 19 行は byte 一致）。
- `crates/script-runtime/tests/script_host_runner.rs`: 試験用の手書き bundle の `PC_OPTIONAL_KEYS` に `strategy` を足した
  （業務 TS の `parseInput` と同じ任意の欄。前例は goal-loop 8 の `recorded_outcome_ids`）。足さないと fixture の 20 行目を
  `unknown field in snapshot: strategy` で断り、`script_host_runner_match_passes_all_suites_and_activates` が落ちる。

## 試験（守る不変条件と、既存の試験で検出できない理由）
既存の `goal_loop_` の TS の試験は戦略の無い snapshot で、objective の文字列を比べない。段落の欠落・位置・切り詰めの順・refs は
検出できない。

| 試験 | 不変条件 |
|---|---|
| `goal_loop_strategy_root_objective_names_the_selected_candidate_and_stop_when` | Rust の JSON を入口で読み、pc/outcome-open の objective が付記 (3) の段落を含む文字列と完全一致。指示の文の完全一致。空の reevaluate_when は見出しごと出ない |
| `goal_loop_strategy_root_refs_carry_the_strategy_ref` | refs は戦略ありで `[strategy_ref]`、無しで `[]` |
| `goal_loop_strategy_root_objective_unchanged_without_strategy` | 欄なし・null の snapshot で objective・refs（空）・key が base の文字列。続きの root（outcome:o2:1）も同じ |
| `goal_loop_strategy_root_continuation_root_writes_the_strategy_after_the_previous_roots` | 続きの root の objective が「先の root の続き → 戦略 → 依頼」の順で完全一致 |
| `goal_loop_strategy_root_retry_roots_write_the_strategy_before_the_retry_reason` | pc/review-failed/retry（check の失敗、C11 の (B) の形）の objective が完全一致、pc/grader-not-reached/retry も「続き → 戦略 → retry.why → 依頼」の順。両方とも refs あり |
| `goal_loop_strategy_root_objective_max_cuts_the_request_before_the_strategy` | 依頼の原文が 8100 字でも objective は 8000 字で、戦略の段落は全部残る。1 行は 256 字で切る |
| `goal_loop_strategy_root_parse_rejects_a_malformed_strategy` | 欄の欠け・余分な欄（approach・experiment）・型の誤りを断る |

parity: fixture の行 `approved_strategy_may_launch` で、TS の `parseInput` が Rust の `strategy` の直列化を読み、許す行動の内で
`launch_root` を出すことを compare と runner が確かめる。refs と snapshot の一致は Rust の `validate_launch`
（`root_strategy_mismatch`・`root_refs_invalid`。unit snapshot の試験）が守る。compare.mjs・ts-verify の golden の仕組みは変えていない。

## 証拠（提出時の HEAD で実行）
- `cd control-ts && pnpm run typecheck` → exit 0
- `cd control-ts && npx vitest run src/domains/project_controller.test.ts` → 61 passed（うち新規 7）
- `cd control-ts && pnpm run test` → vitest 全件 pass、`node --test scripts/*.test.mjs` 47 pass、exit 0
- `cd control-ts && node scripts/compare.mjs project_controller` → `project_controller: 20/20 matched`、exit 0
- base と HEAD の TS の比較（使い捨ての script。base の `project_controller.ts` を `git show $CELERIS_WU_BASE:…` で取り出し、
  fixture の戦略の無い 19 行に通して refs を除いた出力を比べる）→ `same=19 diff=0 launch_root=1`
- `bash scripts/dev/test-affected.sh`（`script_host_runner.rs` を直す前の commit で実行）→ nextest 9056 件中 9055 passed・1 failed
  （`celeris-script::script_host_runner script_host_runner_match_passes_all_suites_and_activates`。原因は上の手書き bundle）、
  web typecheck+unit・control-ts typecheck+test は pass、`test-ts-verify` 20 passed。exit 100
- 直した後: `cargo nextest run -p celeris-script --test script_host_runner` → 13 passed、exit 0。test-affected の全体は
  時間の都合で再実行していない（直したのは試験の file 1 つで、落ちた 1 件を含む試験の binary を全部走らせた）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0

## 未解決事項
- 範囲 check の誤り（plan_issue で申告、2026-12-08 の 2 回目の run）: WU の範囲 check の除外の正規表現に
  `crates/script-runtime/tests/script_host_runner.rs` が無い。付記 (6) の parity（fixture の行 `approved_strategy_may_launch`）は
  この試験の手書き bundle の `PC_OPTIONAL_KEYS` に `strategy` を足さないと通らない（runner の変更だけを外すと
  `cargo nextest run -p celeris-script --test script_host_runner` → 12 passed・1 failed、`unknown field in snapshot: strategy`、
  exit 100。戻すと 13 passed、exit 0）。fixture の行をやめると付記 (6) を外すことになるので、行を残して範囲の直しを計画に求めた。
  範囲が直るまで status は blocked。
- stub の C11 new の root の objective に `raise-write-size` が入ることの確認は unit stub-c11 が行う（この WU は TS の決定器の試験まで）。
- 付記 (5) の結論（承認済みの v2 の後に次の root を起こす規則が無い）はこの WU では変えていない。

## 提案
- 無し。
