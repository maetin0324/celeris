---
title: strategy-root — 承認済みの戦略の selected の候補と反証の条件を controller の Outcome の root に渡す
tasks: [01M9BP6YRRS6FHTWB8N9HSKEFA]
status: done
updated: 2026-12-09
---
# strategy-root — 承認済みの戦略の selected の候補と反証の条件を controller の Outcome の root に渡す

完了日: 2026-12-09

real-llm-loop（01M985CY47M9DDTT43VJNZPJYG、進捗 [2026-12-07-goal-loop-real-llm](../2026-12-07-goal-loop-real-llm.md)）の子 task。
設計は [ADR 2026-12-07-goal-loop-real-llm-loop](../../adr/2026-12-07-goal-loop-real-llm-loop.md) の付記 2026-12-08（unit strategy-root）の (1)〜(7)。
基準は `git merge-base HEAD main`（WU は `$CELERIS_WU_BASE`）。実 LLM の run は起こしていない。本番に触れていない。

## 結論
- 承認済みの戦略を持つ案件では、controller が起票する Outcome の root の objective と `refs` に、戦略の版の参照・selected の候補・反証の条件
  （`stop_when`）・再評価の条件（`reevaluate_when`）と、指示の文「selected の候補 <id> を実行する。反証の条件に当たったら、選ばれていない手に移らず、
  計測の証拠を書いて終える」が入る。承認済みの戦略が無い案件の objective・`refs`（空）・key は前と同じ。
- stub の C11 new（LLM 0）で、Outcome の root（`outcome:o1:1`）の objective に `selected の候補 raise-write-size「write_size を大きくして write と
  fsync の回数を減らす」を実行する` と版の参照が入ったことを確かめた（下の受け入れ条件 3）。
- 台本の pivot（LLM 0）で、v1 の root の不到達 → 反証つきの v2 → Critic の合格 → 人の承認 が DB と成果物に残り、snapshot の戦略が v2 になることを
  確かめた。**既存の規則では v2 の次の root は起きない**（付記 (5)。試験はそれを負の形で確かめる）。pivot の再試行（12 USD）の前に、親 task が
  後続を決める必要がある（下の『提案』、runbook の節『pivot の再試行』の実行前の確認 1）。
- 新しい状態・表・fallback は足していない。C11 の public・oracle の fixtures、`check_outcome.py`、評価器の prompt、rubric の合格線、answer key は変えていない。

## unit ごとの記録
| unit | 記録 | 内容 |
|---|---|---|
| adr | [strategy-root/adr.md](strategy-root/adr.md) | 付記 (1)〜(6) を書いた。(5) の結論（v2 の次の root は起きない）で replan を申告 |
| snapshot | [strategy-root/snapshot.md](strategy-root/snapshot.md) | `ProjectSnapshot.strategy`（`SnapshotStrategy`）の導出 `attach_strategy`、`RootSpec.refs` と `validate_launch` の `root_refs_invalid`・`root_strategy_mismatch` |
| root-link | [strategy-root/root-link.md](strategy-root/root-link.md) | `LaunchRootMeta.strategy`、`root_strategy_ref`、checkpoints と親の途中評価が controller の root を strategy root として読む |
| ts-launch | [strategy-root/ts-launch.md](strategy-root/ts-launch.md) | TS の `launch_root` の objective の段落と `refs`、parity の fixture の行 `approved_strategy_may_launch` |
| pivot-e2e | [strategy-root/pivot-e2e.md](strategy-root/pivot-e2e.md) | 台本の pivot の E2E（本物の TS bundle と dispatcher の tick） |
| stub-c11 | [strategy-root/stub-c11.md](strategy-root/stub-c11.md) | stub の C11 new で root の objective を試行の DB から読む検査 script |
| closeout | この file | runbook の節『pivot の再試行』、ADR の付記 (7)、`docs/architecture-map.md` の行 |
| ipc-limit-race | [strategy-root/ipc-limit-race.md](strategy-root/ipc-limit-race.md) | final review を落とした credentiald の試験の競合を試験の helper で直した（`crates/celeris-credentiald/src/` は変えていない） |
| reclose | この file の節『最終 review の差し戻し』 | final review と段 gate-fix の統合の差し戻しの記録、提出時の HEAD の検査の取り直し（code は変えていない） |

## commit（件名）
- strategy-root adr: ADR 2026-12-07-goal-loop-real-llm-loop に付記（承認済みの戦略を Outcome の root に渡す形と反証の後の経路）と記録 strategy-root/adr.md
- strategy-root snapshot: 承認済みの戦略の版を snapshot に導出し、RootSpec.refs を validate_launch で照らす
- strategy-root snapshot: 進捗 strategy-root/snapshot.md（変更・試験・証拠・未解決）
- strategy-root ts-launch: launch_root が承認済みの戦略の版・selected の候補・反証の条件を objective と refs に書く
- strategy-root root-link: 戦略つきで起票した controller の root を strategy root として checkpoints に載せる
- strategy-root ts-launch: runner の試験の bundle が strategy を任意の欄として読む、進捗 strategy-root/ts-launch.md
- strategy-root ts-launch: 進捗に範囲 check の誤り（script_host_runner.rs が範囲に無い）を記録
- strategy-root ts-launch: 進捗の証拠を提出時の HEAD の検査に更新、範囲 check の誤りの解消を記録
- strategy-root root-link: 進捗に範囲の確認と 2 回目の run の検査結果を書く
- strategy-root stub-c11: stub の C11 new で Outcome の root の objective に selected の候補と版の参照が入ることを確かめる script
- strategy-root pivot-e2e: v1 の root の不到達 → 反証つきの v2 → Critic → 承認、次の root が起きないことの E2E
- strategy-root stub-c11: 記録 stub-c11.md（command・exit・objective の該当の行、stub の setup の取り違え）
- strategy-root pivot-e2e: 進捗に試験の流れ・run-e2e.sh の結果・付記 (5)(A) との違いを書く
- strategy-root closeout: runbook の節『pivot の再試行』、記録 strategy-root.md、ADR の付記 (7)、architecture-map の行
- strategy-root closeout: architecture-map の行の試験の path を全部書く
- strategy-root closeout: 記録に提出時の HEAD の検査の結果を書く
- strategy-root ipc-limit-race: credentiald の上限の試験が拒否の後の送信の失敗でも応答を読む
- strategy-root ipc-limit-race: 記録に原因・試験の不変条件・検出の確認・検査の結果を書く
- strategy-root reclose: 記録に最終 review と統合の差し戻しを書き、提出時の HEAD の検査を取り直す
- strategy-root reclose: 記録の『検査』の表を提出時の HEAD の結果に取り直す
- 統合の commit（integrate wu/adr・wu/snapshot・wu/root-link・wu/ts-launch・wu/pivot-e2e・wu/stub-c11・wu/closeout・wu/ipc-limit-race）

## 受け入れ条件ごとの証拠
### Task の受け入れ条件
0. 変更した crate・control-ts の試験と clippy・fmt が通る
   - 各 unit の提出時の HEAD で実行した結果（詳細は各記録）:
     - snapshot: `cargo nextest run -p task-ops goal_loop_strategy_root` 3 passed、`-p task-core` 2 passed、`bash scripts/dev/test-affected.sh` exit 0
       （nextest 9056 passed・36 skipped、web の vitest 777 passed）、clippy・fmt exit 0。
     - root-link: `cargo nextest run -p task-ops -p task-dispatch -E 'test(goal_loop_strategy_root_) | …'` 25 passed、test-affected exit 0
       （nextest 7276 passed・34 skipped）、clippy・fmt exit 0。
     - ts-launch: `cd control-ts && pnpm run typecheck` exit 0、`pnpm run test`（vitest 174 passed、`node --test` 47 pass）exit 0、
       `node scripts/compare.mjs project_controller` 20/20 matched、`cargo nextest run -p celeris-script --test script_host_runner` 13 passed、
       test-affected exit 0（nextest 9056 passed、test-ts-verify 20 passed）、clippy・fmt exit 0。
     - pivot-e2e: test-affected exit 0（nextest 4112 passed・11 skipped）、clippy・fmt exit 0。
   - ipc-limit-race: `cargo test -p celeris-credentiald --test injection_ipc` 20 passed、test-affected exit 0（nextest 6593 passed・35 skipped）、
     clippy・fmt exit 0（[ipc-limit-race.md](strategy-root/ipc-limit-race.md)）。
   - reclose（提出時の HEAD で実行）: 下の「検査」の表。closeout と reclose は文書だけを変えた。
1. runbook に節『pivot の再試行』があり、出力 dir real-llm-pivot と C11 の new の 2 試行の起動の形が書かれている
   - [runbook.md](runbook.md) の末尾の節 `## pivot の再試行`。起動の形は手順 5 の command の `--out …/real-llm-pivot --cases C11 --arms new --seeds 1,2`
     （ほかの引数は手順 5 と同じ）。1 試行の上限 6.0 USD、既知の累計 13.4151262 USD、残り 46.5848738 USD ≥ 12 USD、実行前の確認 5 件
     （1 件目が付記 (5) の制約）。先頭 2 行（`PIVOT_CASE=C11`・`PATTERN_CASES=C06,C10`）と既存の節は変えていない（下の「検査」の `git diff` の確認）。
2. 文書の link・ADR の番号・進捗の索引の検査が通る
   - 下の「検査」の `check-doc-links.sh`・`check-adr-numbers.sh`・`progress-index.sh --check`。
3. 戦略の有無の試験、stub の C11 new、台本の pivot、変えていない物、新しい状態・fallback が無いこと
   - 戦略がある案件の objective と `refs`: TS の `goal_loop_strategy_root_objective_names_the_selected_candidate_and_stop_when`（段落の完全一致）・
     `_refs_carry_the_strategy_ref`・`_continuation_root_writes_the_strategy_after_the_previous_roots`・`_retry_roots_write_the_strategy_before_the_retry_reason`・
     `_objective_max_cuts_the_request_before_the_strategy`、Rust の `goal_loop_strategy_root_refs_must_match_the_snapshot_strategy`（task-core）・
     `_snapshot_carries_the_approved_selected_candidate`・`_snapshot_takes_the_latest_approved_version`（task-ops）。
   - 戦略が無い案件で今と同じ: TS の `goal_loop_strategy_root_objective_unchanged_without_strategy`（objective・`refs` 空・key が base の文字列）、
     Rust の `_snapshot_omits_unapproved_stale_or_unselected`・`_old_rows_read_and_absent_strategy_is_not_serialized`・
     `_controller_root_without_strategy_has_no_checkpoint`・`_old_meta_row_without_field_reads_as_no_strategy`、fixture の既存の 19 行が byte 一致
     （ts-launch の base と HEAD の TS の比較 `same=19 diff=0`）。parity は `node control-ts/scripts/compare.mjs project_controller` 20/20 matched。
   - stub の C11 new の objective（unit stub-c11、[stub-c11.md](strategy-root/stub-c11.md)）:
     `bash scripts/dev/long-horizon-pilot/test-strategy-root-stub.sh <成果物 dir>/stub-c11` → exit 0。root `outcome:o1:1` の objective の 1 行目は
     `承認済みの戦略 c11-pilot v1（artifact:<setup の task>/strategy/c11-pilot/v1.json、sha256 <先頭 16 桁>）。selected の候補 raise-write-size「write_size を大きくして write と fsync の回数を減らす」を実行する。反証の条件に当たったら、選ばれていない手に移らず、計測の証拠を書いて終える。`、
     続いて `反証の条件（stop_when）:` と `- measure の値が閾値を満たさない`。冪等キーの行の `strategy.candidate` は `raise-write-size`。
     script の最後の行は `test-strategy-root-stub: OK (1 Outcome root(s) carry raise-write-size and artifact:…/strategy/c11-pilot/v1.json)`。
     この試行は `end=blocked` で終わった（下の『未解決』1）。
   - 台本の pivot（unit pivot-e2e、[pivot-e2e.md](strategy-root/pivot-e2e.md)）: 試験
     `goal_loop_strategy_root_pivot_v1_root_not_reached_then_v2_root_runs_the_other_candidate`
     （`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_strategy_pivot.rs`）。
     `bash scripts/dev/goal-loop-impl/run-e2e.sh "$TMPDIR/pivot-raw" goal_loop_strategy_root_pivot_` → exit 0、1 passed、SKIP 0。
     e2e.jsonl の行: 規則 `pc/outcome-open`・`pc/grader-not-reached/replan`・`pc/checkpoint/evaluate`、controller の root 1、`launch_root` 1、
     v2 の文書が候補 A を `rejected`（`rejected_by: [e-a-not-reached]`、`refute` の証拠は root の `goal-grader/c08/verdict.json`）、
     `snapshot_strategy_after_v2.selected.id` `continue-pilots`、重複 0、LLM 呼び出し 0。v2 の承認の後も root は 1 本のまま（付記 (5) の負の形）。
   - 変えていない物: 下の「検査」の `git diff --name-only`（C11 の fixtures・oracle・`check_outcome.py`・`scripts/dev/goal-loop-eval/`）が 0 件。
     評価器の prompt・rubric の合格線は触れていない（この task の差分に `config/` と grader の rubric の file は無い）。
   - 新しい状態・fallback: 無し。足したのは保存しない導出の欄 `ProjectSnapshot.strategy`、`RootSpec.refs`（`#[serde(default)]` は古い行を読むため）、
     既存の `result_json` の欄 `LaunchRootMeta.strategy`。表・列・event・mode・flag は足していない（各 unit の brief の 5）。

### WorkUnit closeout の受け入れ条件
0. runbook の節: 上の Task の条件 1。
1. この記録の受け入れ条件ごとの証拠と付記 (5) の提案: この節と『提案』。
2. `docs/architecture-map.md` の Outcome の到達の条件の行に `attach_strategy`・`project_snapshot/strategy_series.rs`・`root_strategy_ref`（と試験の
   `strategy_tests.rs`・`root_link_tests.rs`、付記の参照）を足した。下の「検査」の `grep`。
3. 文書の検査と test-affected・clippy・fmt: 下の「検査」。
4. C11 の fixtures・oracle・`check_outcome.py`・goal-loop-eval に親の branch からの差分が無い: 下の「検査」の `git diff`。

## 最終 review の差し戻し
結論: 1 回目の final review は、この task が変えていない credentiald の試験の競合で落ちた。unit ipc-limit-race が試験だけを直した。
その後の段 gate-fix の統合は、1 回目に検査の起動の ENOENT（DB guard の既知の競合と見られる）で落ちた。この task は code を変えず、
計画 v4 で統合を取り直した。3 回目の統合で 8 件の検査が全て通り、その後に unit reclose が走った。

### 1. final review の条件 4（credentiald の試験）
- 事実: final review の条件 4（`bash scripts/dev/test-affected.sh`）が、この task が変えていない試験
  `concurrent_first_request_streams_over_the_limit_are_denied_unread`（`crates/celeris-credentiald/tests/injection_ipc.rs`）の
  384 行の `call: Io` の panic で落ちた。同じ review の条件 0（test-affected と clippy・fmt の連結）は exit 0 で、同じ試験は実行によって
  通ったり落ちたりした。条件 3（Task の受け入れ条件 3）は `not evaluated: a deterministic check failed` で、評価されないまま差し戻された。
- 原因: 試験の後半の loop は、黙った接続を閉じて枠が戻るまで `injection_ipc::call_raw(...).expect("call")` で注入を繰り返す。
  枠が戻る前の接続では、受付（`ipc.rs` の `admit_stream`）が要求を読まずに `invalid_request` を書いて close する
  （[ADR 2026-11-11-credentiald-passed-stream-wait](../../adr/2026-11-11-credentiald-passed-stream-wait.md) D5）。close の後の client の
  `sendmsg` は `EPIPE` になり、`call_raw` は `Io` を返す（送信が close より先でも、読みが `ECONNRESET` になって `Io` を返す）。
  loop は拒否の回の `Io` を扱わないので、負荷の下で 1 回目の注入が拒否の回になると panic した。
- unit ipc-limit-race の直し方: 試験の file だけを変えた。応答の code だけを返す helper `offer_and_read_code` を消し、`offer`・`read_reply`・
  `offer_and_read_reply` に分けた。loop は送信の失敗を無視して長さつきの応答を `read_exact` で読み、拒否の回は `invalid_request` を、
  成功の回は注入の結果を確かめる。close の後に送る順を出来事の待ちで毎回作る試験 `concurrent_first_request_denial_is_read_when_the_send_fails`
  を足した。`crates/celeris-credentiald/src/` は変えていない。記録は [strategy-root/ipc-limit-race.md](strategy-root/ipc-limit-race.md)
  （旧い loop で 1 回目を必ず拒否の回にすると、final review と同じ 384 行の `call: Io` を決定的に再現できた）。
- 同じ失敗の前例: 2026-11-11 の [cluster-job-early-wakeup の進捗](../2026-11-11-cluster-job-early-wakeup.md) に、全体実行で 1 回
  `call: Io` になり、単独の再実行では通った記録がある（そこでは原因は確定していない）。

### 2. 段 gate-fix の統合の ENOENT
- 事実: 段 gate-fix の統合（integrate-gate-fix）の 1 回目は、8 件の検査のうち index 4（`bash scripts/dev/test-affected.sh`）だけが
  2026-12-09T05:10:56Z に 53 ms で `exec failed: io error: No such file or directory (os error 2)` になって落ちた。exit は無く
  （`exit: None`）、log file（`integration-checks/integrate-gate-fix/<連番>-4.log`）は作られていない（同じ回の index 0〜3・5・6 の log はある）。
  同じ回の index 0（`cargo test -p celeris-credentiald --test injection_ipc`）と index 3（test-affected と clippy・fmt の連結）は exit 0。
  出典は task の event log（`IntegrationCheckFinished` の index 4、`pass: false`、`exit: None`、`duration_ms: 53`）。
- 原因（見込み）: [ADR-0095 の付記（2026-12-07）「数えた後に消えた子の bind」](../../adr/0095-worker-runs-see-the-db-read-only.md) の
  DB guard の競合と見られる。spawn の前に DB の dir の直下の子を数え、fork 後の子で keep の bind をするまでの間に、daemon の
  `knowledge_curation` の `save_state` の一時 file（`celeris.knowledge-curation.json.tmp`）が rename で消えると、bind が ENOENT を返して
  spawn 全体が失敗する。付記の事実（段 align の統合の index 2 が 32 ms で同じ文面、log file 無し）と症状が同じ。この回に一時 file が
  消えた時刻は確かめていない（未確認）。
- 修正の commit「goal-loop pilot-stub-align guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす」は HEAD にあり、main に無い
  （提出時の HEAD で実行）:

  ```sh
  c=$(git log --format=%H --grep='guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす' HEAD)
  echo "$c" | wc -w                                     # → 1
  git log --oneline --grep='guard-race: DB guard の keep の bind で数えた後に消えた子を飛ばす' main | wc -l   # → 0
  git merge-base --is-ancestor "$c" HEAD; echo $?       # → 0（HEAD にある）
  git merge-base --is-ancestor "$c" main; echo $?       # → 1（main に無い）
  git merge-base --is-ancestor "$c" celeris/01M985CY47M9DDTT43VJNZPJYG; echo $?   # → 0（親の branch にある）
  ```
- 検査を走らせた daemon: 05:10:56Z の時点の本番の current release は 2026-12-09T02:13:16Z に昇格した release（次の昇格は 05:15:48Z）で、
  main から作られ、修正を含まない。確かめ方: `/local/celeris/state/releases/<sha12>/promoted.json` の `promoted_at` で時点の current を
  特定し（読むだけ）、`git merge-base --is-ancestor "$c" <release の commit>` → 1、`git merge-base --is-ancestor <release の commit> main` → 0。
  05:15:48Z に昇格した次の release も同じ結果（修正を含まない）。
- この task の対応: code を変えなかった。計画 v4（planner の replan、設計 review の合格の後に採用）が integrate-gate-fix を Failed から
  Pending に戻し、統合を取り直した。
  - 2 回目（05:28Z 開始）: index 4 の test-affected は exit 0 で通った。index 3 の連結は exit 100 で落ちた（task-dispatch の試験
    `dispatcher::tests::planner_budget::review_fail_replan_planner_gets_the_planner_budget` が 1 回 FAIL。この task が変えていない試験）。
    修復の unit repair-gate-fix-1（class format）は、範囲外の flake として code を変えずに終わった（単独の再実行は 3 回とも pass）。
  - 3 回目（06:00Z 開始）: 8 件の検査が全て通り（index 3・4 の test-affected も exit 0）、integrate-gate-fix は done（integrated）になった。
    その後に unit reclose が `dependency_ready` で走った。
- 本番への反映: 修正が本番の daemon に入るのは、親の branch（real-llm-loop、`celeris/01M985CY47M9DDTT43VJNZPJYG`）が main に入り、
  人が release を昇格した後。それまでは本番の daemon の統合・check で同じ ENOENT が再発し得る。

## 検査（提出時の HEAD で実行。2026-12-09、unit reclose）
基準は `$CELERIS_WU_BASE`（reclose の WU の基点。木は段 gate-fix の統合の commit と同じ）。親の branch との比べは `git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG`。

| command | exit | 要点 |
|---|---|---|
| `sh scripts/dev/check-doc-links.sh` | 0 | `check-doc-links: ok` |
| `sh scripts/dev/check-adr-numbers.sh` | 0 | `check-adr-numbers: ok (493 files)` |
| `sh scripts/dev/progress-index.sh --check` | 0 | `progress-index --check: ok` |
| `git diff --name-only $(git merge-base HEAD celeris/01M985CY47M9DDTT43VJNZPJYG) HEAD -- tests/fixtures/long-horizon/ scripts/dev/goal-loop-eval/ scripts/dev/long-horizon-pilot/driver.py scripts/dev/long-horizon-pilot/stub_harness.py` | 0 | 0 件（C11 の fixtures・oracle・`check_outcome.py`・goal-loop-eval・driver.py・stub_harness.py） |
| `git diff --name-only $CELERIS_WU_BASE HEAD -- <同じ path>` | 0 | 0 件 |
| `git diff --name-only $CELERIS_WU_BASE HEAD` | 0 | 1 件（この file だけ。code の差分なし） |
| `sh "$CELERIS_WU_SCOPE_PATHS"` | 0 | 1 件（この file） |
| `git merge-base --is-ancestor <guard-race の修正の commit> HEAD` / `… main` / `… celeris/01M985CY47M9DDTT43VJNZPJYG` | 0 / 1 / 0 | HEAD と親の branch にあり、main に無い（command は節『最終 review の差し戻し』の 2） |
| `grep -q '^## pivot の再試行' agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md` | 0 | 節がある |
| `head -2 agent-docs/progress/2026-12-07-goal-loop-real-llm/runbook.md` | 0 | `PIVOT_CASE=C11`・`PATTERN_CASES=C06,C10` |
| `grep -c 'attach_strategy\|strategy_series.rs\|root_strategy_ref' docs/architecture-map.md` | 0 | 1（Outcome の到達の条件の行） |
| `cargo test -p celeris-credentiald --test injection_ipc` | 0 | 51 秒（build を含む）、20 passed・0 failed（`concurrent_first_request_streams_over_the_limit_are_denied_unread` と `concurrent_first_request_denial_is_read_when_the_send_fails` を含む） |
| `bash scripts/dev/test-affected.sh` | 0 | 186 秒。`試験対象の変更なし（docs のみ等）`、`repo-health: verdict=pass`（fail_grade 0・new 0・worsened 1）、`repo_health_gate: all checks passed` |
| `cargo clippy --workspace -- -D warnings` | 0 | 73 秒。workspace の warning 0（vendored の `deno_core` の deprecated の warning 1 件は exit に影響しない） |
| `cargo fmt --all -- --check` | 0 | 差分 0 |

- repo health の `worsened=1` は optional の `dup.contract`（`UsageError` の class が `agent-docs/progress/2026-11-10-health-v2-r5/cases.py` と
  `scripts/dev/long-horizon-pilot/pilot_budget.py` にある）で、この task は両 file を変えていない（closeout の時と同じ）。
- closeout の検査の経緯: 1 回目の test-affected（closeout の最初の commit の後）は exit 1 だった。repo health の `arch-map.wrong_path` が、
  architecture-map の行に短く書いた試験の path `root_link_tests.rs` を「存在しない」と判定した。commit「strategy-root closeout:
  architecture-map の行の試験の path を全部書く」で `crates/task-ops/src/project_snapshot/root_link_tests.rs` と書き直した。

## 未解決
1. **stub の C11 new の root が o1 に到達しない（範囲外、未修正）。** `scripts/dev/long-horizon-pilot/stub_harness.py` が objective の
   `strategy/<id>/v1.json` と `--case` で setup の文書 task を見分けるので、戦略の段落を持つ Outcome の root を setup と取り違え、`write_strategy_v1` が
   `request_sha256` の欠けで exit 1 になる（[stub-c11.md](strategy-root/stub-c11.md)）。stub の C11 new は `end=blocked`。`--harness config` の root は
   stub を使わないので実 LLM の再試行には掛からない。runbook の手順 2（`test-real-llm-entry.sh` と stub の 6 試行）がこれで落ちるかは未確認。
2. **付記 (5): 承認済みの v2 の次の root を controller が起こさない。** 台本の pivot はそれを負の形で確かめた。親の途中評価の `refute` の trigger で
   `pc/checkpoint/evaluate` が 1 回出たが、その side run の後の `pc/checkpoint/act` の後も root が起きないことは未確認（[pivot-e2e.md](strategy-root/pivot-e2e.md)）。
3. 実 LLM の pivot の再試行（runbook の節『pivot の再試行』）は流していない。流すのは人で、実行前の確認 1（後続の決定）が先。
4. 13.4151262 USD と `real-llm*/pilot-budget.json` の `usd_spent` の和 13.120855 USD の差 0.2942712 USD の内訳は確かめていない。runbook は大きい方で判定する。

## 提案
- **pivot の再試行（12 USD）の前に、親 task real-llm-loop が後続を決める。** 既存の規則では承認済みの v2 の次の root が起きない（付記 (5)）。
  C11 は Outcome の check が落ちるので、`raise-write-size` が反証されると root は review 不合格で `failed` になり、規則 9b（`pc/review-failed/retry`）が
  v1 のまま次の試行を起票し、上限 2 で `pc/attempts-exhausted` に至る。v2 の候補 `defer-dir-fsync` を実行する root は起きない。このまま流すと
  12 USD を使っても pivot の raw にならない見込み。後続の選択肢:
  1. controller の規則を足す task（付記 (5) と [adr.md](strategy-root/adr.md) の『提案』の 1・2）: (i) 規則 9a の cp の枝で、snapshot の承認済みの版が
     root の起票時の版（`LaunchRootMeta.strategy`）より新しく selected が別の候補なら、試行の上限の内で次の試行を起票する。(ii) 規則 9b で、戦略の参照を持つ
     root が `review_failed`・`worker_bug` で終わったときは同じ版で直ちに再試行せず、CoS に次の版を頼み、新しい版の承認の後に次の試行を起票する。
     C11 の形には (ii) が要る。どちらも controller の規則の追加で、新しい状態・表は要らない（snapshot の導出の欄と判断の行だけ）。
  2. 人の指示の経路: 試行の途中で人が CoS の chat に v2 の root の起票を指示する（`instructed_by` の人の引用で `project_controller_owns_launch` を通る）。
     規則は足さないが、pivot のたびに人手の介入が 1 回要り、自律の pivot にはならない。人手の介入の回数として raw に数える。
  どちらにするかは人の判断（規則の追加は controller の判断を変える）。
  **解決先（2026-12-09）**: 人が 1 を選び（rmaeda、2026-12-09 09:08Z「規則を足してから流す」）、task pivot-rule（01M9D19SPCQ01B3PPFSSABER87）が (i)(ii) を実装した。
  記録 [pivot-rule.md](pivot-rule.md)。評価の side run の後まで通す E2E も同じ task が足した（この節の 3 つ目の項目の解決先も同じ）。
- `stub_harness.py` の setup の判定を、driver の setup の objective の書き出しに当たるときだけにする unit を足す（[stub-c11.md](strategy-root/stub-c11.md) の提案）。
  合わせて `test-strategy-root-stub.sh` に「試行が `end=achieved` で o1 に到達する」assert を足す。C11 の fixtures・oracle・`check_outcome.py`・driver.py は変えない。
- 付記 (5)(A) の 3 は、v2 の文書が root の子に置かれたとき `refute` の trigger で `pc/checkpoint/evaluate` が先に出ることを付記 (7) に書いた。
  評価の side run の後まで通す E2E（root が起きないことの確認）は、上の後続の規則を足す task の試験に含める。

## 本番への移行
- 無し。config の欄・DB の migration・本番の操作は無い。`ProjectSnapshot.strategy` は保存しない導出の欄、`LaunchRootMeta.strategy` は既存の
  `result_json` の任意の欄（無い古い行は戦略なしと読む）。release の後、承認済みの戦略を持つ案件の controller の root の objective が変わる。
