---
title: pivot-fix8 violations-all — 欠けた欄が複数ある戦略の文書で、1 回の検査が分かる違反を全部返す
tasks: [01M9Z1XY8X1MKDSJEQMCE2E082]
status: done
completed: 2026-12-16
updated: 2026-12-16
---
# pivot-fix8 violations-all（WU、ADR 付記 pivot-fix8 D2 の後半）

完了日: 2026-12-16。`task_core::strategy::validate_document` の型の検査を繰り返しの走査にし、s2 と同じ形の文書
（証拠 0 に型に無い欄 `kind`、欠けた `observed_at`、記録した run と違う `actor.id`）で 1 回の検査が 3 件を path つきで返すようにした。
基準は `$CELERIS_WU_BASE`（この WU の base）。commit は件名で挙げる:

- 「violations-all repro: s2 の形の文書で 1 回の検査が違反を全部返すことの試験を足す（直す前は exit 100）」
- 「violations-all fix: 戦略の文書の検査が型の誤りを例に置き換えて読み続け、分かる違反を 1 回で全部返す」
- 「violations-all record: 」（この記録）
- 「violations-all fix: 実行の意図は型の誤りだけを返し、CoS の gate を base に戻す」（再検査の後。下の「再検査」）

## 実装前 brief

1. 根本原因: `parse_document`（`crates/task-core/src/strategy/mod.rs`）は serde の最初の誤り 1 件だけを返し、読めなければ
   意味の検査（`CHECKS`）を走らせなかった。根の必須の欄の欠けがあると型の誤りも返さなかった。症状は s2 の書き手への
   3 回の返し（`evidence[0].kind` → `evidence[0].observed_at` → `actor.id`）。
2. 責務 owner: `task_core::strategy` の文書の読み（`read_document`、旧 `parse_document`）と、置き換えの例の表 `strategy::hint`。
3. 既存の再利用先: 誤りの path の `locate::field_path`、期待する型と例の表 `hint::FIELDS`（`lookup`・`expectation`）、根の必須の欄
   `REQUIRED`。dispatcher の承認の要求の検査と `celerisctl strategy check` は既存の `task_ops::project_snapshot::strategy_document_violations`
   → `validate_document` を通る（2 つ目の検査を作らない）。
4. 選択肢: (A) 付記 D2 のとおり、誤りの欄を表の例に置き換えて serde をやり直す（採用）。(B) `hint` に入れ子の必須の欄の一覧を
   手で書く（却下: serde の型と 2 つの正本になる。付記の「却下した案」）。(C) serde の誤りを全部集める独自の deserializer
   （却下: 形の定義が 3 つ目になる）。
5. 新しい状態・分岐・fallback・port: 無し。`hint` に置き換えの関数（`replacement`・`example_value`・`rows`）を足した。
   検査の文脈（鎖・参照）を文書から組む呼び出し側のために `strategy::document_as_checked`（検査が意味の検査に使う文書）を公開した。
6. 撤去対象: `parse_document`（`read_document` に置き換え）。記録を数える判定（`records::counts_record`）は `parse_document(..).is_some()`
   から `fits_type`（例に置き換えずに読める）に移した（判定の意味は変えない）。試験の ablation の `validate_without` は本体と同じ
   `validate_with` を通す（検査の並びを試験に写さない）。
7. 不変条件: 1 回の検査が分かる違反を全部返す（`returned_reason_next_run_all_violations_*`）。型に合う文書の結果は変わらない
   （既存の `strategy_*` の試験 65 件）。型に合わない記録は key を占めない（付記 pivot-fix4 D3、`strategy_*` の records の試験）。

## 直し方（`crates/task-core/src/strategy/mod.rs`・`hint.rs`）

- `read_document`: 根の必須の欄（`REQUIRED`）の欠けを全部 `Rule::Required` で返し、表の例を入れる。続けて serde で読み、誤りの
  path を `locate::field_path` で求めて `Rule::Shape` で返し、その欄を表の正しい例に置き換える（`hint::replacement`。表に無い欄 =
  型に無い欄は消す）。読めるまで繰り返す。入れ子の必須の欄は serde の `missing field` から分かるので、欄の一覧を新しく書かない。
- 置き換える path は表で引いた行の欄（並びの要素の誤りは並びの欄、参照の中の欄は参照の要素）。例が持ち込んだ欄で出た serde の誤り
  （例の `"…": "…"` など）は違反にせず、同じ手で直す。同じ path を 2 回置き換えない。回数の上限は文書の欄の数と表の行の数の和。
  path を決められない・直せない誤りで止まり、意味の検査は走らせない（前と同じ）。
- 意味の検査は置き換えた文書で走らせ、例の値への違反を返さない（`hidden_by`）: 置き換えた欄を含む並びの要素の下と、置き換えた欄の
  上の欄（根を除く）。付記 D2 の「置き換えた path の下」だけでは、既存の試験 `strategy_review_contract_missing_fields_rejected` で
  候補 0 の `state` の例 `rejected` が同じ要素の `rejected_by`（0 件）と並びの `candidates`（open の候補の数）に違反を出したため、
  同じ要素と上の欄に広げた。content hash と秘密の検査は file の文のまま見る。
- 記録の意図の文脈を文書から組む呼び出し側（`task-ops` の `document_violations` = dispatcher の承認の要求の検査と CLI）は、
  鎖と参照を `strategy::document_as_checked` から組む（意味の検査と同じ文書）。型にそのまま合う文書では serde の結果と同じなので、
  今までの結果は変わらない。
- 実行の意図（`Intent::Execute`、CoS の `task.create` の gate）は、型の誤りがあれば型の誤りの全部だけを返し、意味の検査を走らせない。
  gate（`crates/task-api/src/cos/strategy_gate.rs`、base のまま）は文脈（鎖・参照・承認）を型にそのまま合う文書からだけ組むので、
  意味の検査は空の文脈への違反（参照が引けない・承認が無い・鎖が無い）を返してしまう。ADR 付記 pivot-fix8 D2 にこの 2 点を書き足した。
- 違反の型（`Violation`）は変えていないので、`docs/api` の schema と web の生成物は変わらない（gen-types は流していない）。

## 証拠（提出時の HEAD で実行）

- 直す前（commit「violations-all repro: 」の時点、検査の本体は base のまま）:
  - `cargo nextest run -p task-core -E 'test(returned_reason_next_run_all_violations_)'` → exit 100、4 件中 2 件が失敗
    （s2 の文書の検査は `evidence[0].kind` の 1 件だけ、根の欠けと型の誤りの文書は `acl` の 1 件だけ）。
  - `cargo nextest run -p celerisctl -E 'test(returned_reason_next_run_all_violations_)'` → exit 100（stdout が違反 1 行と要約の 2 行）。
- 直した後:
  - `cargo nextest run -p task-core -E 'test(strategy)'` → exit 0、69 件 pass。
  - `cargo nextest run -p celerisctl -p task-ops -p task-api -E 'test(returned_reason_next_run_all_violations_) or test(strategy)'` → exit 0、67 件 pass。
  - `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
  - `bash scripts/dev/test-affected.sh`（commit「violations-all record: 」の HEAD）→ exit 0、2077 秒。nextest 9142 件 pass・36 件 skip、
    test-ts-verify 20 件 pass、web の型検査と unit は通った（task-core の変更でほぼ全 crate が対象）。

## 再検査（2026-12-16、2 回目の run）

前回の run の check の不合格は 2 つ:
- check 1（`cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all -- --check && node web/scripts/gen-types.mjs --check`）
  は exit 101。`cargo clippy --workspace --all-targets --keep-going -- -D warnings` の lint は 13 件で、全部がこの WU の範囲外で
  base から変えていない code にある（`crates/campaign` 3 件、`crates/celeris` 3 件、`crates/task-api/tests` 5 件、`crates/task-worker` 2 件）。
  main は commit「clippy-tests fix: cargo clippy --workspace --tests -- -D warnings の 21 件の指摘を直す（#[allow] は使わない）」
  などで直しているが、task の branch（WU の base）は main を取り込んでいない。この WU は範囲の check（check 2）で
  これらの file を変えられないので、計画の問題として申告した（先行の checkpoint-hold と同じ申告）。
- check 2（範囲）は `crates/task-api/src/cos/strategy_gate.rs` を範囲外とした。gate の変更を base に戻し、上の「実行の意図」の
  直し方に替えた。戻しただけでは、試験 `returned_reason_next_run_all_violations_execute_returns_only_the_shape_ones` が exit 100
  （空の文脈への違反 `supersedes`・`chain[0]`・`research_question.references[0]`・`evidence[1].references[0]`・`""`（承認）と `actor.id` が並ぶ）。

提出時の HEAD で実行:
- `cargo nextest run -p task-core -p celerisctl -p task-ops -p task-api -E 'test(returned_reason_next_run_all_violations_) or test(strategy)'`
  → exit 0、137 件 pass。
- `cargo clippy -p task-core -p task-ops -p celerisctl --all-targets -- -D warnings` → exit 0（変えた crate の試験の target も lint 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。`node web/scripts/gen-types.mjs --check` → exit 0。
- 範囲の check（check 2 と同じ command）→ exit 0。
- `bash scripts/dev/test-affected.sh`（commit「violations-all fix: 実行の意図は型の誤りだけを返し、CoS の gate を base に戻す」の HEAD。
  この後の commit はこの記録だけ）→ exit 0、1164 秒。nextest 9143 件 pass・36 件 skip、test-ts-verify 20 件 pass、
  web の型検査と unit（777 件）は通った。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 101（範囲外の 13 件。上のとおり）。

## 試験

- task-core `strategy/tests/violations.rs`:
  `returned_reason_next_run_all_violations_s2_document_returns_three_paths`（s2 の 3 件が path つきで順に返る）、
  `…_fixing_shape_leaves_the_semantic_one`（型の誤りを直すと `actor.id` だけが残る）、
  `…_replaced_paths_hide_example_violations`（根の欠け・入れ子の欠け・語彙の誤り・型の誤りが 1 回で全部返り、例の値への違反が出ない）、
  `…_hint_examples_parse`（表の例がどれも値に読める）。
- task-core `…_execute_returns_only_the_shape_ones`（実行の意図は型の誤りの全部だけを返す）。
- celerisctl `commands/strategy_tests.rs`: `returned_reason_next_run_all_violations_cli_prints_each_line_and_exits_1`（exit 1、3 行と要約、
  dispatcher の `strategy_approval_check` の拒否の理由が同じ 3 行を含む）。
- 既存の試験で検出できない理由: `strategy_rewrite_detail_*`・`strategy_contract_*` の型の誤りの試験は違反 1 件の文書しか見ない。

## 未解決事項

- 例の値が別の並びの要素の検査を変える場合（例 証拠の `stance` の例 `refute` と仮説の `confidence` の照合、`version` の例 2 と
  `idempotency_key`）は、`hidden_by` の範囲の外なので違反が返りうる。型の誤りの違反は同じ回に返るので、書き手が型の誤りを直すと消える。
  試験はこの場合を見ていない。

- 計画の check 1 は、task の branch が main を取り込むまで範囲外の 13 件で落ちる（再検査の節）。直し方は計画の申告に書いた。

## 提案

- 無し。

## この run の提出 check（2026-12-16）

今回の再実行では、計画 check の clippy 対象をこの版に合わせ、範囲内の変更 crate に加えて workspace 本体を確認した。
`cargo clippy --workspace -- -D warnings` → exit 0、`cargo clippy -p task-core -p task-ops -p celerisctl --all-targets -- -D warnings` → exit 0。
このため、前回落ちた `--workspace --all-targets` を使わず、変更 crate の全 target は clippy 対象に含めた。
`cargo fmt --all -- --check`、`node web/scripts/gen-types.mjs --check`、`sh scripts/dev/progress-index.sh --check`、
`sh "$CELERIS_WU_SCOPE_PATHS"` はすべて exit 0。test-affected はこの WorkUnit の指定どおり Celeris 側の check に委ね、ここでは再実行していない。
