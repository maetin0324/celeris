---
title: fix-critic — Critic の対象（critic_subjects）も型に合わない記録と書き換わった記録を数えない
tasks: [01M9HW5CJNFFKVQNSQNE0C1HJB]
status: done
completed: 2026-12-11
updated: 2026-12-11
---
# fix-critic（WU、pivot-fix4）

結論: `task_core::strategy_critic::critic_subjects` が記録を数えるかを、付記 2026-12-11（pivot-fix4）D3 の判定 `task_core::strategy::counts_record`
（1 件ずつの判定。`record_sha256s` も同じ関数を呼ぶ）で決めるようにした。型に合わない v2 の後に同じ path を正しい v2 に書き直した文書 task は、
final review の暗黙の条件 `strategy_critic` が「has two sha256 (conflict)」で落ちない。型に合う 2 つの記録が読めて sha256 が違えば今どおり衝突する。
再現の試験 `strategy_rewrite_key_critic_*` は直す前に落ち、直した後に通る。実 LLM は流していない。本番に触れていない。基準は `$CELERIS_WU_BASE`。

## 実装前 brief
1. 根本原因: `critic_subjects`（`crates/task-core/src/strategy_critic.rs`）は同じ版の `ArtifactProduced` を型も file の今の中身も見ずに全部数え、
   sha256 が 2 つあると `conflict` を立てる。付記 D3 の判定（`record_sha256s`）を使わない 5 つ目の読み手。症状は task-dispatch
   `review/critic.rs` の `problems` の「has two sha256 (conflict)」で、stub-writer の stub の手順で書き直した v2 の文書 task が `failed` になった。
2. 責務 owner: 記録を数える判定は `task_core::strategy::records`（付記 D3 の正本）。Critic の対象の導出は `task_core::strategy_critic::critic_subjects`。
3. 既存の再利用先: `record_sha256s` の中の判定（1 件ずつの関数 `counts_record` に切り出す）。file の読み手は task-api `files::artifact_bytes`
   （`cos/strategy_gate.rs` の `key_sha256s` と同じ）と task-worker `artifact::absolute_path`（記録済みの成果物の path。Critic が文書を読む
   workspace と同じ足回り）。
4. 選択肢: (a) `critic_subjects` に byte 列の読み手を渡し、`counts_record` で数える（採用。objective の指定どおり判定は 1 つ）。
   (b) `review/critic.rs` の `problems` で conflict を無視する（症状の場所の特例で、gate の Critic 済みの判定が別の答えになる。不採用）。
   (c) 書き直した記録を events に別の印で残す（events の新しい欄・種類が要る。D3 は events を書き換えず読むときに決める。不採用）。
5. 新しい状態・分岐・fallback・port: 無し。`counts_record`（判定の切り出し）と `review::critic::subjects_in`（dispatcher の読み手。下の理由で
   dispatcher の module の外に置く）は既存の判定・読み方の置き場所を変えただけ。
6. 撤去対象: `critic_subjects(events)` の読み手なしの形（呼び出し側は全部読み手を渡す）と、task-dispatch の Critic の試験の型に合わない文書 `DOC`
   （baseline の v1 の fixture に替えた）。
7. 不変条件: 数える記録は Critic の対象と idempotency の key で同じ（`strategy_rewrite_key_critic_counts_the_same_records_as_record_sha256s`）。
   書き直しは衝突しない（`..._rewritten_v2_is_one_subject_without_conflict`、`..._rewritten_v2_passes_strategy_critic`）。型に合う 2 つの sha256 は
   衝突（`..._two_valid_v2_still_conflict`、既存の `strategy_critic_same_name_two_sha_is_conflict`）。module の循環を増やさない（repo-health）。

## 変えたもの
- `crates/task-core/src/strategy/records.rs`: 1 件ずつの判定 `counts_record(record, bytes: Option<&[u8]>) -> bool` を切り出し、`record_sha256s` は
  それを呼ぶ。`strategy/mod.rs` で再 export。判定の中身（読めない記録は数える・sha256 が違う=書き換わった記録は数えない・型に合わない記録は数えない）は変えていない。
- `crates/task-core/src/strategy_critic.rs`: `critic_subjects(events, read)`。戦略の成果物の記録にだけ `read` を呼び、`counts_record` が偽なら対象にも衝突にも
  入れない。依存は `strategy_critic` → `strategy` の 1 辺（`strategy` は `strategy_critic` を use しない）。
- `crates/task-dispatch/src/review/critic.rs`: `subjects_in(workspace_dir, events)`（記録の file を `task_worker::artifact::absolute_path(workspace_dir, a)`
  から読む）。`review.rs` が `critic_subjects_in` として再 export し、`dispatcher/review_spawn.rs` は 1 行の呼び出しを替えただけ（`dir` は `review_task` に
  渡す workspace と同じ）。dispatcher の module に読み手の closure を書くと repo-health の `size.responsibility-growth`（`spawn_review` 707 行・
  `dispatcher` の本体の行）が増えるため、関数を Critic の module に置いた。
- `crates/task-api/src/cos/strategy_gate.rs`: `execution_facts` に `roots` を渡し、`critic_subjects` の読み手を `key_sha256s` と同じ `files::artifact_bytes` にした。
- 試験の呼び出し側: task-api `tests/strategy_review_regression.rs`・`tests/strategy_review_shadow.rs`、task-dispatch
  `dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs` は task の workspace から読む読み手を渡す。task-dispatch `review/critic/tests.rs` は
  `subjects_in`（dispatcher と同じ導き方）を使い、文書を型に合う baseline の v1 の fixture にした（前の `DOC` は `schema` と `candidates[].id` だけで型に
  合わず、直した後は対象にならない。試験の意図「Critic の判定の形」は変えず、候補の id を fixture の `cut-min-edges`・`continue-pilots` に替えた）。
  task-core の既存の Critic の試験は file の無い読み手（`no_files`、読めない記録は数える）で、前と同じ入出力を確かめる。
- `agent-docs/adr/2026-12-07-goal-loop-real-llm-loop.md`: 付記 pivot-fix4 D3 に 5 つ目の読み手 `critic_subjects` の段落、D6 の表の `strategy_rewrite_key_` の行に
  `strategy_rewrite_key_critic` を足した（新しい付記は作っていない）。

## 試験（守る不変条件と既存の試験で検出できない理由は各試験の doc comment）
| 試験 | 守ること |
|---|---|
| task-core `strategy_rewrite_key_critic_rewritten_v2_is_one_subject_without_conflict` | 型に合わない v2 → 同じ path に正しい v2 の 2 記録で、対象は 1 件・`conflict` false・sha256 は正しい v2・path は同じ |
| task-core `strategy_rewrite_key_critic_two_valid_v2_still_conflict`（対照） | 型に合う 2 つの v2（別 path、どちらも記録のまま読める）は今どおり `conflict` true |
| task-core `strategy_rewrite_key_critic_counts_the_same_records_as_record_sha256s` | 4 つの場合（型に合う・型に合わない・書き換わった・読めない）で、`critic_subjects`・`record_sha256s`・`counts_record` の数える/数えないが一致 |
| task-dispatch `strategy_rewrite_key_critic_rewritten_v2_passes_strategy_critic` | 書き直しの 2 記録の task の本物の `review_task` で、`strategy_critic` の verdict が合格し reason に conflict が無い |

### 直す前の出力（再現の試験だけの commit で実行）
- `cargo nextest run -p task-core -E 'test(/strategy_rewrite_key_critic/)'`: exit 100、2 tests run: 1 passed（対照）, 1 failed。
  `strategy_rewrite_key_critic_rewritten_v2_is_one_subject_without_conflict` が `tests.rs:168` の `assert!(!subjects[0].conflict)` で落ちた:
  `[CriticSubject { name: "strategy/arch-v4-cycle/v2.json", path: "artifacts/strategy/arch-v4-cycle/v2.json", sha256: "<正しい v2 の sha256>", strategy_id: "arch-v4-cycle", version: 2, conflict: true }]`。
- `cargo nextest run -p task-dispatch -E 'test(/strategy_rewrite_key_critic/)'`: exit 100、1 test run: 0 passed, 1 failed。
  `strategy_rewrite_key_critic_rewritten_v2_passes_strategy_critic` の verdict の reason は
  `reviewer(rev-critic): strategy_critic: strategy/arch-v4-cycle/v2.json has two sha256 (conflict)`（他の不備は無く、衝突だけで落ちた）。

## 同じ版の sha256 を比べる他の読み手の点検
| 読み手 | 衝突を立てるか | 扱い |
|---|---|---|
| task-ops `project_snapshot/strategy_approval.rs`・task-api `cos/strategy_gate.rs` の `key_sha256s` | 立てる（`strategy_idempotency_conflict`） | fix-key で `record_sha256s` に揃え済み。gate の「Critic の対象の版か」（`critiqued`）も今回 `critic_subjects` の読み手を渡して揃えた |
| task-ops `project_snapshot.rs` の文書の事実（`collect_documents` → `pc::StrategyDocumentFacts`） | 立てない | 揃えない。記録ごとに今の file を読んで `parent_checkpoint` に渡すだけで、sha256 を比べない |
| task-core `parent_checkpoint.rs`（`read_document`・`refute_triggers`） | 立てない | 揃えない。型に合わない byte 列は `serde_json` の parse で落ちて数えない（D1.2「読めない文書は数えない」）。書き換わった先の記録は今の file（正しい v2）を読むので同じ文書が 2 回現れるが、反証の trigger の key は証拠 id ごとに 1 つ（`first.entry`）で、重複しない |
| task-ops `project_overview.rs`（`project_snapshot/strategy_series.rs` の `strategy_series`） | 立てない | 揃えない。版ごとに最後の `ArtifactProduced`（`last_artifact`）だけを読み、`record_context` の `key_sha256s` はその 1 件の sha256 だけなので、前の記録は見ない |
| task-api `publish.rs`・task-dispatch `cos_context/discussion_files.rs` | — | fix-key の記録のとおり（manifest の型で意味が違う／添付は検査済みの file だけ） |

## 変わる契約
- 型に合わない戦略の文書しか無い task（同じ strategy_id の型に合う記録が無い）は、Critic の対象が無くなり暗黙の条件 `strategy_critic` が付かない。
  付記 D3 の「型に合わない文書は記録ではない」と同じ扱い。その文書は承認の要求の検査（D4 で書き手に返る）と実行の入口の gate（`validate_document`）で
  落ちるので、承認・実行には進まない。同じ task に型に合う前の版があれば、その版が対象になる。
- 同じ path の書き直しで型に合う v2 が別の型に合う v2 に書き換わった場合も、先の記録は数えず衝突しない（fix-key の `record_sha256s` と同じ）。人に出した版は
  承認の要求の決定が key を占めるので、書き換えた版は承認の要求の検査と gate の `strategy_idempotency_conflict` で止まる（`critic_subjects` は決定を読まない）。

## 実行した command（提出時の HEAD で実行）
- 範囲の check（`sh "$CELERIS_WU_SCOPE_PATHS"`）と `git diff --name-only $CELERIS_WU_BASE HEAD`: 同じ 14 path（上の「変えたもの」の Rust 12 file・ADR・この記録）。
  C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・goal-loop-eval・`approval-item5.json` は差分なし（`git diff --quiet` exit 0）。
- `cargo nextest run -p task-core -E 'test(/strategy_critic|strategy_rewrite/)'`（直した後）: exit 0、11 passed。
- `cargo nextest run -p task-core -p task-dispatch -p task-api -E 'test(/strategy|critic|goal_loop/)'`（直した後）: 159 tests run: 158 passed, 1 failed。
  落ちた 1 件 `strategy_next_replan_question_and_wait_note_say_do_not_wait_for_the_failure_item` は control-ts の `node_modules` に `esbuild` が無く
  `build-bundle.mjs` が `ERR_MODULE_NOT_FOUND` で落ちたもの（この変更と無関係。下の `test-affected.sh` は先に offline の pnpm install を流し、通る）。
- `python3 scripts/dev/repo-health/repo_health.py --repo . --base $CELERIS_WU_BASE --head HEAD --policy-version 1`: exit 0、verdict=pass、new=0、worsened=0
  （`deps.cycle` は既存の 17 件のまま。`spawn_review` の行は base と同じ 707）。
- `bash scripts/dev/test-affected.sh`: exit 0。Summary 9112 tests run: 9112 passed (18 slow), 36 skipped。web の vitest 777 passed、test-ts-verify 20 passed。
  repo-health（main との merge-base が基準）: verdict=pass exit=0 fail_grade=0 new=0 worsened=3 existing=706（worsened の 3 件は fix-key の記録と同じ数）。
- `cargo clippy --workspace -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。`sh scripts/dev/progress-index.sh --check`: exit 0（ok）。

## 未解決事項
- `parent_checkpoint` の反証の trigger の `at`（発生の順の印）: 型に合わない記録の後に同じ path を書き直すと、先の記録も今の file（正しい v2）を読むので、
  trigger の `at` が先の記録の順になる（key は変わらず、重複も衝突も無い）。表示の順が書き直しより前になるだけで、この WU では揃えていない。
- stub の手順で `stub_cos_v2_task` が `done` になることは、この WU では流していない（次の leaf stub-e2e が assert を足して流す）。

## 提案
- stub-e2e: `stub_cos_v2_task` の status が `done` で、Critic の verdict が合格であることを assert に足す。
- closeout: pivot-fix4.md に fix-critic の結果と「変わる契約」の 2 点を写す。

## 本番への移行
無し（コードの変更だけ。daemon・DB・config・skill に触れない）。release の昇格の後は、書き直した戦略の文書 task が final review の `strategy_critic` の衝突で
落ちなくなる。型に合わない戦略の文書しか作らなかった task には Critic の条件が付かない。人の確認は不要。
