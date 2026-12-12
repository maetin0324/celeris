---
title: fix-detail — 出す前の検査 celerisctl strategy check と、拒否の理由の欄の path・期待する型・正しい例
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-detail（WU、pivot-fix4）

結論: 付記 2026-12-11（pivot-fix4）D1・D2 を実装した。型に合わない戦略の文書の違反に欄の path・期待する型・正しい例が入り、
書き手は `celerisctl strategy check <path> [--task <id>]` で dispatcher と同じ関数を出す前に通せる。`strategy_rewrite_detail_` は通る。
実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: `task_core::strategy::parse_document` が serde の誤りを path 空・serde の文だけで返した（raw の 1〜3 回目）。出す前に同じ検査を通す手段が無かった。
2. 責務 owner: 文は `crates/task-core/src/strategy/`（`parse_document`）。文脈の組み立ては `crates/task-ops/src/project_snapshot/strategy_approval.rs`。
3. 再利用: `RefReader`・`strategy::record_context`・`validate_document`・`strategy_artifact`（name の逆）、celerisctl の `knowledge::root_of`、`SqliteStore::open_client`。
4. 選択肢: (a) CLI に文脈の組み立てを写す（2 つ目の検査になる。不採用）。(b) task-ops の検査から byte 列の検査を切り出して両方が呼ぶ（採用。付記 D1）。
   path は serde_json の誤りの位置（行・列）から決める（付記 D2「serde の誤りの位置から決める」）。最初の提出は `serde_path_to_error` を
   足したが、WU の範囲の check が `crates/task-core/Cargo.toml`・`Cargo.lock` を範囲の外とするので外した（下の「範囲の check の不合格と直し」）。
5. 新しい状態・分岐・fallback・port: 無し。CLI の exit 2（使い方の誤り）は新しい command の契約。
6. 撤去対象: 無し（置き換えた仕組みは無い。`strategy_approval.rs` の違反の文の組み立ては `Violation` の `Display` 1 か所に寄せた）。
7. 不変条件と試験: 下の表。

## 変えたもの
- `crates/task-core/src/strategy/hint.rs`（新規）: `celeris.strategy/1` の欄ごとの（path、期待する型、正しい例）の表 1 つ（例の正本）。並びの要素は並びの欄の行を引く。
  参照の要素の中の欄（kind で欄が変わる。例 欠けた `references[1].sha`）は参照の要素の行を引く。表に無い欄は「無い欄なので消す」。
- `crates/task-core/src/strategy/locate.rs`（新規）: serde_json の誤りの行・列を欄の path にする。同じ文書を `from_str` で読み直し、誤りの文が
  `from_value` の文と同じときだけ位置を使う。位置と欄の対応: 値の型・語彙の誤りは値、無い欄は欄の名、欠けた欄は object（欄の名を足す）。
  中身を貯めてから読む参照の要素（`#[serde(tag = "kind")]`）の誤りは並びの終わりの位置になるので直前の要素を指す。2 番目以降の要素が入れ物の
  型の誤りのときは位置から要素を決められないので、並びの欄の path にする（誤った添字を書かない）。
- `crates/task-core/src/strategy/mod.rs`: `parse_document` が `locate::field_path` で欄の path（例 `candidates[0].rejected_by`）を出し、detail を
  `欄の型・語彙が違う: <serde の文>。期待: <型>。例 <例>` にする。入れ子の欠けた欄は path に欄の名を足す。根の欄の欠け（`Rule::Required`）にも期待する型と例を足す。
  `Violation` に `Display`（`<code> <path>: <detail>`。dispatcher の拒否の理由と CLI の出力が使う）。理由の文の形は変えていない。
- `crates/task-ops/src/project_snapshot/strategy_approval.rs`: 文書の byte 列を検査する `strategy_document_violations(store, roots, knowledge_root, task, ArtifactFacts, bytes)` を切り出した。
  dispatcher の `strategy_approval_check` は問いの成果物を引いた後に同じ関数（中の `document_violations`）を通る。`key_sha256s` の作り方は変えていない（D3 は fix-key）。
- `crates/celerisctl/src/commands/strategy.rs`（新規）: `celerisctl strategy check <path> [--task] [--run] [--workspace-root] [--root] [--config] [--json]`。
  name は path の末尾 `strategy/<id>/v<n>.json`、sha256 は file、run は `--run` か `CELERIS_RUN_ID`、task は `--task` か `CELERIS_TASK_ID`、DB は `--db` > `CELERIS_DB` > `CELERIS_RUN_DB`（読むだけ）。
  exit 0 違反なし、1 違反あり（違反ごとに 1 行と要約の 1 行。`--json` は `{"ok","task","name","sha256","violations":[{code,rule,path,detail}]}`）、2 使い方の誤り（task・run・path の形・file・DB・task の不在。DB を開けない時も 2）。
- `crates/celerisctl/src/main.rs`: `Strategy` を共通の store の open の前に扱う（共通の open の失敗は exit 1 で、違反ありと区別できないため）。CoS の run credential の下の読み取り専用の表を関数 `cos_read_only` に出し、`Strategy` を足した（`main` の行数を増やさないため。repo health の `size.responsibility-growth`）。
- `crates/celerisctl/src/commands/knowledge.rs`: 設定ファイルの読み込みを `load_config` に出し、`strategy check` の足回りの root と共有。
- 文書: `docs/ops/project-controller.md` の節「戦略の文書の出す前の検査（`celerisctl strategy check`）」（承認の要求の検査と command の契約・例）。

## 試験（守る不変条件と、既存の試験で検出できない理由は各 file の doc comment）
| 試験 | 守ること |
|---|---|
| task-ops `strategy_rewrite_detail_string_rejected_by_names_path_type_and_example`（repro-doc） | dispatcher の拒否に path `candidates[0].rejected_by`・期待する型・例。直す前は FAIL、今は PASS |
| task-core `strategy_rewrite_detail_hint_table_covers_every_field` | 表が baseline v1・v2 と省略できる欄の全ての path を覆い、使われない行が無い |
| task-core `strategy_rewrite_detail_type_error_names_path_type_and_example` | 型の誤りの path・期待する型・例、並びの要素の誤り、`Display` の形 |
| task-core `strategy_rewrite_detail_missing_and_unknown_fields_name_the_field` | 入れ子の欠けた欄・無い欄の path、根の Required の例 |
| task-core `strategy_rewrite_detail_error_position_names_the_element` | 位置から決める path: 参照の途中・最後の要素の欠けた欄（1 行の JSON も）、参照の kind・証拠の stance の語彙、object の欄の文字列、並びの最初の要素と 2 番目以降の要素の入れ物の型の誤り |
| celerisctl `strategy_rewrite_detail_cli_string_rejected_by_exits_1_with_path_type_and_example` | exit 1、違反の行に path・型・例、`--json` の形。同じ file を記録した後の `strategy_approval_check` の理由がその行を含む（同じ関数） |
| celerisctl `strategy_rewrite_detail_cli_valid_document_exits_0` | 正しい文書で exit 0、dispatcher の検査も `Ok` |
| celerisctl `strategy_rewrite_detail_cli_usage_errors_exit_2` | 環境変数から task・run を読む。task・run が無い、task の id の誤り・不在、path の形、file・DB が無い、で exit 2 |
| celerisctl `strategy_rewrite_detail_cli_artifact_name_is_the_path_tail`・`..._check_is_read_only_under_cos` | name の決め方。CoS の run でも拒まれない |

## 範囲の check の不合格と直し（attempt 1 の再実行）
- 前回の提出は WU の範囲の check で落ちた: 範囲の外の path `Cargo.lock`・`crates/task-core/Cargo.toml`（`serde_path_to_error` の依存）・
  `docs/architecture-map.md`・`docs/protocol/worker-protocol.md`。
- 直し: 依存を外し、path は serde_json の誤りの位置から決める（`strategy/locate.rs`）。command の説明は範囲の中の `docs/ops/project-controller.md` に移した。
  `docs/architecture-map.md` と `docs/protocol/worker-protocol.md` は base に戻した（地図の行の更新は「提案」）。

## 実行した command（提出時の HEAD で実行）
- 範囲の check（計画の command をそのまま）: 出力なし（範囲の外の path 0）。
- `cargo nextest run -p celerisctl -p task-core -p task-ops -E 'test(strategy_)'`: 72 tests run、71 passed、1 failed。落ちたのは repro-doc の
  `strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key`（fix-key が直す）。`strategy_rewrite_detail_` は全部 PASS。
- `cargo fmt --all -- --check`: exit 0。`cargo clippy --workspace -- -D warnings`: exit 0。
- `bash scripts/dev/test-affected.sh`: exit 100。nextest は `9105 tests run: 9103 passed, 2 failed, 36 skipped`。落ちたのは repro-doc の再現の試験
  `strategy_rewrite_key_invalid_first_v2_does_not_hold_the_key`（task-ops）と `strategy_rewrite_approve_valid_rewrite_reaches_human_without_answering_rejected`
  （task-dispatch）の 2 件だけで、直すのは後続の leaf fix-key（付記 D3・D4）。repo-health は `verdict=pass`（fail_grade 0）、`repo_health_gate: all checks passed`、
  web は vitest 777 passed、test-ts-verify 20 passed。
- `sh scripts/dev/progress-index.sh --check`: exit 0（`progress-index --check: ok`）。

## 未解決事項
- `strategy_rewrite_key_`・`strategy_rewrite_approve_` は fix-key が通す。
- CLI は前の版・参照の成果物を store に固定された足回りの root（無ければ設定ファイルの `workspace_root`、`--workspace-root`）で読む。run の sandbox が他の task の足回りを読めない環境では
  前の版が引けず `supersedes` の違反が出る（この run では `/local/celeris/data/workspaces` が読めた。実 LLM の run での確認は未確認）。
- 単体の task-dispatch の試験 `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item` は、control-ts の node_modules（esbuild）が無いと落ちる（この変更とは無関係。test-affected の中では通った）。

## 提案
- `docs/architecture-map.md` の「決定の要求・plan/phase gate」の行に、`crates/celerisctl/src/commands/strategy.rs`（出す前の検査）・
  `crates/task-core/src/strategy/{hint,locate}.rs`（期待する型と例の表、誤りの位置から欄の path）・試験 `strategy_rewrite_detail_` を足す。
  この WU の範囲の外なので、統合か closeout で足す。
