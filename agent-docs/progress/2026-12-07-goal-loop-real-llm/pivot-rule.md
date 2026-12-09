---
title: pivot-rule — 戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する（controller の規則 9b と 9a の cp の枝）
tasks: [01M9D19SPCQ01B3PPFSSABER87]
status: done
updated: 2026-12-09
completed: 2026-12-09
---
# pivot-rule — 戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する

完了日: 2026-12-09

real-llm-loop（01M985CY47M9DDTT43VJNZPJYG、進捗 [2026-12-07-goal-loop-real-llm](../2026-12-07-goal-loop-real-llm.md)）の子 task。
人の指示（rmaeda、2026-12-09 09:08Z「規則を足してから流す」）で、[ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の
付記 2026-12-08（unit strategy-root）の (5)(7) の欠落（承認済みの戦略 v2 の次の root を controller が起こさない）を直した。設計は同じ ADR の
付記 2026-12-09（unit pivot-rule）の (1)〜(10)、実装の結果は同じ付記の節『実装の結果』。
基準は `git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG`（親 task の branch）。LLM の run・実 LLM の pilot は起こしていない。本番に触れていない。

## 結論
- 戦略の参照を持つ controller の root（`LaunchRootMeta.strategy` で起票した root）が終わった後の controller の判断を変えた。
  - 規則 9b（review 不合格、`failure_class` `review_failed`。分類 `worker_bug`・`spec_gap`・`human_needed` で同じ順）: 同じ版で直ちに再試行しない。
    CoS に次の版を 1 回頼み（`pc/review-failed/strategy-replan`、key `strategy_next:<root>`、reason_code `review_failed`、refs `[task:<root>, 戦略の参照]`）、
    理由と再開の条件を持つ人の待ち（`pc/review-failed/strategy-replan/waiting`）にする。snapshot の承認済みの版が root の起票時の版より新しく selected が
    別の候補になると、`max_root_attempts_per_outcome` の内で次の試行を起票する（`pc/review-failed/strategy-next`）。評価の実行中は
    `pc/review-failed/strategy-next/evaluating` で待つ。
  - 規則 9a の cp の枝（grader 未達）: `pc/grader-not-reached/replan` → `…/replan/waiting` の後、同じ条件で次の試行を起票する（`pc/grader-not-reached/strategy-next`、
    評価の実行中は `…/strategy-next/evaluating`）。
  - 新しい版の判定は 9a・9b で 1 つの関数 `strategyAdvanced`（`control-ts/src/domains/project_controller.ts`）を共有する。
  - 戦略の無い root、CoS の root（`controller_key` 無し）、`review_failed` でない終端（`infra`・`cancelled`）の判断は変えていない。
- 入力の欄: `SnapshotCheckpoint` に保存しない導出の欄 `strategy_id`・`strategy_version`・`strategy_candidate`（`crates/task-core/src/project_proposal.rs`、
  埋めるのは `task_ops::project_snapshot::checkpoints` が既に読む `root_strategy_ref` と `strategy_artifact`）。
- 新しい表・列・event・状態・fallback・新旧切替の flag は無い（migrations・store・events の差分 0、`invariants.jsonl` は 20 行のまま byte 一致）。
- E2E（LLM 0、本物の TS bundle、一時 DB）: review 不合格の v1 の root → CoS の v2（refute の証拠）→ 承認 → 評価の side run（`pc/checkpoint/evaluate`・`act`）を越えて →
  v2 の selected の候補 B を objective に持つ試行 2 の root が起票される。再起動 2 回の後も重複の起票 0。grader 未達の既存の E2E は正の形に直した。
- 新しく分かった挙動: 9b の経路では試行 2 の起票の後に規則 1b（runaway guard）が人に 1 回聞き（`pc/no-progress`）、phase が `blocked` になる。
  扱いは『未解決』と『提案』。

## unit ごとの記録
| unit | 記録 | 内容 |
|---|---|---|
| adr | [pivot-rule/adr.md](pivot-rule/adr.md) | ADR の付記 2026-12-09 の (1)〜(10) を書いた（code なし） |
| snapshot | [pivot-rule/snapshot.md](pivot-rule/snapshot.md) | `SnapshotCheckpoint` の導出の欄 3 つと Rust の試験 3 件 |
| ts-rule | [pivot-rule/ts-rule.md](pivot-rule/ts-rule.md) | `strategyAdvanced`、規則 9b と 9a の cp の枝、control-ts の decide の試験 9 件 |
| e2e-grader | [pivot-rule/e2e-grader.md](pivot-rule/e2e-grader.md) | grader 未達の E2E を評価の side run を越えて v2 の root が起票される正の形に直した |
| e2e-review | [pivot-rule/e2e-review.md](pivot-rule/e2e-review.md) | review 不合格の root から v2 の root が起票される E2E を足した。規則 1b の `pc/no-progress` を見つけた |
| closeout | この file | 本番への移行、ADR の付記の『実装の結果』、runbook の実行前の確認 1、[strategy-root.md](strategy-root.md) の提案の解決先、CoS の skill、`docs/architecture-map.md` |

## commit（件名）
- pivot-rule adr: ADR 付記 2026-12-09（戦略を持つ root の不成功の後、承認済みの次の版で次の試行を起票する）
- pivot-rule snapshot: SnapshotCheckpoint に root の起票時の strategy_id・版・候補の導出の欄
- pivot-rule snapshot: 記録 pivot-rule/snapshot.md
- pivot-rule ts-rule: 規則 9b と 9a の cp の枝で承認済みの次の版の試行を起票する（strategyAdvanced を共有）
- pivot-rule e2e-grader: 既存の pivot の E2E を評価の side run と act を越えて v2 の root（候補 B、試行 2）が起票される正の形に直す
- pivot-rule e2e-review: review 不合格の v1 の root から評価の side run と act を越えて v2 の root（候補 B、試行 2）が起票される E2E を足す
- pivot-rule closeout: 記録 pivot-rule.md・本番への移行・ADR の実装の結果・runbook・CoS の skill・architecture-map
- pivot-rule closeout: architecture-map の行から path と読まれる script の名前を外す
- pivot-rule closeout: 記録に提出時の HEAD の検査の結果を書く
- 統合の commit（integrate wu/adr・wu/e2e-grader・wu/e2e-review）

## 受け入れ条件ごとの証拠
提出時の HEAD（unit closeout の commit の後）で実行した。1 回目の test-affected は `arch-map.wrong_path`（architecture-map の行に書いた script の名前を path と読んだ）で exit 1 になり、名前を外して取り直した。`b=$(git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG)`。

### Task の受け入れ条件
| 条件 | コマンド | 結果 |
|---|---|---|
| 0 変更した crate・control-ts の試験と clippy・fmt | `cargo test -q -p task-ops --lib goal_loop_strategy_root` | exit 0、11 passed（`goal_loop_strategy_root_pivot_` の 3 件を含む） |
| 0 | `cargo test -q -p task-core --lib goal_loop_strategy_root` | exit 0、2 passed |
| 0 | `cd control-ts && pnpm run typecheck` | exit 0 |
| 0 | `cd control-ts && pnpm test` | exit 0、vitest `Test Files 6 passed`・`Tests 183 passed`、node --test `pass 47`・`fail 0` |
| 0 | `cd control-ts && npx vitest run src/domains/project_controller.test.ts -t goal_loop_strategy_root_pivot_` | exit 0、`9 passed | 61 skipped (70)` |
| 0 | `cargo run -q -p task-core --example dump-project-controller-fixtures > $TMPDIR/inv.jsonl && cmp $TMPDIR/inv.jsonl control-ts/fixtures/project_controller/invariants.jsonl` | 両方 exit 0（byte 一致、20 行） |
| 0 | `bash scripts/dev/test-affected.sh` | exit 0、`repo_health_gate: all checks passed`、`test-affected: 試験対象の変更なし（docs のみ等）`（基準 `$CELERIS_WU_BASE`。下の注） |
| 0 | `cargo clippy --workspace -- -D warnings` | exit 0 |
| 0 | `cargo fmt --all -- --check` | exit 0 |
| 1 pivot の E2E | `d=$(mktemp -d) && bash scripts/dev/goal-loop-impl/run-e2e.sh "$d" goal_loop_strategy_root_pivot_` | exit 0、`2 tests run: 2 passed`（`goal_loop_strategy_root_pivot_review_failed_v1_root_then_v2_root_runs_the_other_candidate` と `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`） |
| 2 凍結の path | `git diff --name-only $b HEAD -- tests/fixtures/long-horizon scripts/dev/goal-loop-eval scripts/dev/long-horizon-pilot agent-docs/progress/2026-12-07-goal-loop-real-llm/approval-item5.json \| wc -l` | `0`（C11 の fixtures・oracle・`check_outcome.py`・`pilot_gate.py`・評価の script・rubric・承認の記録の差分 0） |
| 3 文書の検査 | `sh scripts/dev/progress-index.sh --check`・`bash scripts/dev/check-doc-links.sh`・`bash scripts/dev/check-adr-numbers.sh`・`sh scripts/dev/check-doc-layout.sh scripts/dev/docs-layout.tsv` | 4 つとも exit 0（`progress-index --check: ok`・`check-doc-links: ok`・`check-adr-numbers: ok (493 files)`・`check-doc-layout: ok`） |
| 4 規則の挙動 | 上の control-ts の試験 9 件と E2E 2 件 | 9b: worker_bug でも直ちに再試行しない・replan 1 回・待ち・次の版で起票・上限で `pc/attempts-exhausted`・stale／未承認／同じ候補／不明では起票しない。9a の cp の枝: 待ちから次の版で起票。戦略の無い root・CoS の root は不変（`goal_loop_strategy_root_pivot_roots_without_a_checkpoint_keep_their_9a_9b_decisions`・`_cos_root_unchanged`） |
| 4 新しい表・列・event が無い | `git diff --name-only $b HEAD -- crates/task-core/migrations crates/task-core/src/store crates/task-core/src/model/events.rs \| wc -l` | `0` |
| 4 本番への移行 | この file の『## 本番への移行』 | controller の判断の変化と人の確認の手順を書いた |

試験の対象の範囲: 提出時の HEAD の `bash scripts/dev/test-affected.sh` の基準は `$CELERIS_WU_BASE`（unit closeout は文書だけを変えた）。task 全体の code の差分
（task-core・task-ops・task-dispatch・control-ts）を対象にした test-affected は各 unit が自分の HEAD で走らせた（snapshot: `9067 tests run: 9067 passed`、
e2e-review: `4113 tests run: 4113 passed`。各 unit の記録）。unit closeout の後に code は変わっていない。上の targeted の試験は提出時の HEAD の結果。

### WorkUnit closeout の受け入れ条件
| 条件 | 証拠 |
|---|---|
| 0 pivot-rule.md と『## 本番への移行』 | この file |
| 1 受け入れ条件 0〜4 の証拠を提出時の HEAD で | 上の表 |
| 2 runbook・strategy-root.md・skill・architecture-map・ADR の結果の節 | [runbook.md](runbook.md) の『pivot の再試行』の実行前の確認 1、[strategy-root.md](strategy-root.md) の『提案』の 1 行目、`config/skills/cos-operator/strategy-review.md` の節『案件の controller から戦略の次の版の依頼（review 不合格・grader 未達）を受けたとき』、`docs/architecture-map.md` の Outcome の到達の行、ADR の付記 2026-12-09 の節『実装の結果』 |
| 3 文書の link・ADR の番号・進捗の索引の検査 | 上の表の条件 3 |
| 4 凍結の path の差分 0 | 上の表の条件 2 |

## 本番への移行
config の欄・DB の migration・本番の操作は無い。`SnapshotCheckpoint` の 3 欄は保存しない導出の欄で、起票時の版の正本は既存の `LaunchRootMeta.strategy`
（起票の冪等キーの行の `result_json`）にある。release の昇格の後、**戦略を持つ案件の controller の判断が変わる**:

- 対象: controller の mode が `off` でない案件で、戦略の参照を持つ controller の root（起票の判断の `launch_root` の `refs` が空でない root）が終端になったとき。
- 規則 9b（review 不合格）: 今の `pc/review-failed/retry`（`worker_bug` は直ちに、それ以外は brief か 24 時間の後に同じ版で次の試行）をやめる。
  `pc/review-failed/strategy-replan` で CoS に次の版を 1 回頼み、`pc/review-failed/strategy-replan/waiting`（人の待ち、note に理由と再開の条件）で待つ。
  人が承認した次の版（selected が別の候補）が出ると、試行の上限の内で `pc/review-failed/strategy-next` が次の root を起票する。待ちの時間（24 時間）が過ぎても
  同じ版では起票しない。
- 規則 9a の cp の枝（grader 未達）: `pc/grader-not-reached/replan/waiting` の待ちから、承認済みの次の版が出ると `pc/grader-not-reached/strategy-next` が起票する。
  待ちの note の文は `戦略の次の版（承認済みで selected が別の候補の版、新しい root か新しい判定）を待っている` に変わる（rule id・key は同じ）。
- 戦略の無い案件・戦略の無い root・CoS が起票した root・`infra`・`cancelled` の終端の判断は変わらない。
- mode `shadow`・`dry_run` の案件では判断の行（rule id・signal）が変わるだけで、効果（起票・CoS 入力）は今どおり適用されない。
- release の前に旧い 9b で `pc/review-failed` の replan（key `outcome:<o>:<n>`）を出した戦略を持つ root には、key が違うので release の後に
  `pc/review-failed/strategy-replan` の CoS 入力が 1 回だけ届く。
- 9b の経路で試行 2 を起票した後、規則 1b の `pc/no-progress`（key `no_progress:<epoch>:<k>`）が受信箱に 1 件出て、controller の phase が `blocked` になる
  ことがある（試行 1 の root が failed で進捗が進まず、効果つきの判断が `max_no_progress_decisions` 既定 5 に達するため。unit e2e-review の E2E）。
  人が答えるまで、その案件の controller は判断しない（起票済みの root は dispatcher で進む）。
- 評価の最終の記録は案件の wake を作らないので、評価の後の `pc/checkpoint/act` と起票は cron の reconcile の wake か次の timer まで遅れる。

人の確認の手順（人が実行する。この task は本番の DB・config に書き込まない）:
1. 昇格の前に、mode が `off` でない案件を挙げる: 案件ごとに `GET /api/v1/projects/{id}/controller` の `mode` を見る（行が無ければ `off`）。
2. 1 の案件ごとに `GET /api/v1/projects/{id}/controller/decisions?limit=50` を読み、最新の判断の rule が `pc/review-failed`・`pc/review-failed/waiting`・
   `pc/grader-not-reached/replan/waiting` で、その root を起票した判断の `proposal_json` の `launch_root` の `refs` が空でない案件を控える。
   該当が 0 件なら、昇格で判断が変わる案件は無い。
3. 昇格は GUI の「リリース」画面から人が行う（今の手順のまま）。
4. 昇格の後、2 で控えた案件に `POST /api/v1/projects/{id}/controller/wake` `{"external_ref":"pivot-rule-check","idempotency_key":"<毎回違う値>"}` を 1 件入れ、
   `GET /api/v1/projects/{id}/controller/decisions?limit=5` の最新の rule が `pc/review-failed/strategy-replan`・`…/strategy-replan/waiting`・
   `pc/grader-not-reached/replan/waiting`・`…/strategy-next` のどれかであること、`pc/review-failed/retry` が出ないことを確かめる。
   案件 thread に `理由: review_failed（規則 pc/review-failed/strategy-replan、…）` の CoS 入力が 1 件届く（mode `enabled` のとき）。
5. 戻すときは GUI の「リリース」画面で前の release に戻す。DB の形は変わっていないので移行の巻き戻しは無い。判断の行は追記専用で残る。

## 未解決
- **9b の経路の `pc/no-progress`**: 試行 1 の root が review 不合格の経路では、試行 2 の起票の後に規則 1b が人に 1 回聞き、phase が `blocked` になる
  （e2e-review の E2E が assert で固定）。pilot の driver（`scripts/dev/long-horizon-pilot/driver.py`）は `reach_record:` の問いだけに人の代役で答え、
  `no_progress:` の問いには答えない。実 LLM の C11 new の再試行で試行 1 が review 不合格になると、試行 2 の root の後の到達の記録の問いが出ず、
  試行が `achieved` に届かない見込み（pilot では未確認）。runbook の実行前の確認 1 に書いた。
- 付記 2026-12-09 (9) の parity の行 `strategy_next_version_may_relaunch`・`strategy_same_version_never_relaunches` は足していない（unit ts-rule の目的が
  `crates/` と `invariants.jsonl` の変更を禁じた）。Rust の snapshot と TS の判断の一致は、本物の TS bundle を通す E2E 2 件が確かめる。
  付記の『実装の結果』に書いた。
- 評価の最終の記録（`parent_evaluation::settle`）は案件の wake を作らない（`project_controller::wakes_for_event`）。評価の後の act と起票が cron の間隔だけ遅れる（e2e-grader）。
- 台本の CoS は chat の入力を読まないので、act の CoS 入力は E2E で `pending`（Busy の延期）のまま。CoS が 1 件目を読んだ後に 2 件目が届く経路は確かめていない。

## 提案
- 承認済みの次の版の起票（`pc/review-failed/strategy-next`・`pc/grader-not-reached/strategy-next`）と規則 1b の数え方を決める task を起こす（e2e-review の提案）。
  案: (a) 今のまま（failed の後の pivot で人に 1 回聞く。runbook と人手介入の見込みに書く）、(b) 人が承認した新しい版を進捗（`progress_epoch`）に数える
  （Rust の snapshot の導出の変更）、(c) 規則 1b の上限を戦略を持つ案件で上げる。変えるなら ADR の付記と control-ts の試験が要る。
  C11 の pivot の再試行の前に決めるなら、親 task real-llm-loop の計画で扱う。
- 評価の最終の記録を書いたとき（`parent_evaluation::settle`）に、その案件の wake を 1 件積むかを検討する（e2e-grader の提案）。
- parity の 2 行を足すかは、規則 1b の task と一緒に決める（足すなら `project_proposal_fixture.rs` と `invariants.jsonl` に行を足し、既存の 20 行は byte 一致を保つ）。
