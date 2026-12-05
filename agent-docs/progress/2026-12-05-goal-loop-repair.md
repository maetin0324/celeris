---
title: goal-loop 子 2 既知の不具合の修復（R1 の待ち解除・決定の記録からの承認・dispatcher の fail-closed・R1 の ADR 付記・重複の除去）
tasks: [01M9297Q6DFJ8AMHNJ404ZJTH4]
status: done
updated: 2026-12-05
completed: 2026-12-05
---
# goal-loop 子 2 既知の不具合の修復

完了日: 2026-12-05

親 01M9297Q5X48W0KRTP7Q02MFMS（戦略実行基盤の実用化）の子 2。WorkUnit closeout がまとめた。closeout は code を変えていない。
各 unit の詳細は `agent-docs/progress/2026-12-05-goal-loop-repair/` の `r1-answer.md`・`strategy-dedupe.md`・`dispatch-skip.md`・
`driver-dedupe.md`・`doc-sync.md` にある。基準は「起票時の main の head」（`git merge-base HEAD main` と同じ commit）。

## 結論

| 項目 | 起票時に残っていたか | 扱い |
|---|---|---|
| (a) R1 の答えの後の待ち | 残っていた（試験で再現） | 直した（unit r1-answer、子 task 01M929K53MDY503P2V924EMPS1） |
| (b) envelope R10 の自己申告の承認 | 既に直っていた（R10 は拒否していた） | 試験 2 件を足して確かめた。照合の重複 2＋手書き 2 を 1 か所に寄せた（unit strategy-dedupe） |
| (c) D5.3 の fail-closed で tick 全体が Err | 残っていた（試験で再現） | 直した（unit dispatch-skip、子 task 01M929K5321Z84YKKXJH3Y7JYR） |
| (d) r1-ts の条件が ADR に未記載 | 残っていた | ADR 2026-11-27-r1-stall-shadow に付記した（unit r1-answer） |
| (e) ParentCheckpointCriterion の重複 | 既に無かった（0 件） | 変更なし |
| (e) driver の写し | 残っていた | `pilot_daemon.py` に寄せた（unit driver-dedupe） |
| (e) is_internal の写し | 残っていた（3 か所） | 1 か所にした（unit strategy-dedupe） |
| (e) R1 の規則が Python と Rust の 2 か所 | 残っていた（ADR が承認した残し方） | ADR の決定（Python は凍結の実験記録、controller の経路では使わない）を確かめ、変えずに付記した |

段 fix の後に古いまま残った説明（ADR 2 件と `SnapshotDecision.kind` の doc）は unit doc-sync が直した。
新しい状態・型・レイヤーは足していない。承認ゲートと安全の境界は弱めていない（下の「新しい状態・型・レイヤーと安全の境界の確認」）。
本番の config・controller の mode・release は変えていない。LLM の評価 run は起動していない。

## (a)〜(e) の前後の証拠

### (a) R1 の問いへの人の答えで待ちが解けない（unit r1-answer）

- 原因: 人が答えると再開の行（`pc/resume/question`）は書かれるが、`project_decider_ts::snapshot_decision` は A3 の記録だけを snapshot の
  decisions に載せていた。TS の `escalateOnce` は同じ key の escalate を見て `pc/r1-stall/waiting` を返し続けた。
- 直す前（試験を先に足し、production の code を直す前に実行）:
  - `corepack pnpm@12.6.0 -C control-ts exec vitest run src/domains/project_controller.test.ts -t "r1 stall answer"` → exit 1（2 failed・1 passed）
    ```
    FAIL … project_controller_r1_stall_answer_clears_the_wait_and_does_not_ask_again
    AssertionError: expected 'pc/r1-stall/waiting' to be 'pc/root-in-flight'
    FAIL … project_controller_r1_stall_answer_is_per_key_and_a_new_terminal_child_asks_again
    AssertionError: expected false to be 'r1_stall:B:4'
    ```
  - `cargo nextest run -p task-dispatch -E 'test(project_recovery_r1_stall_answer)'` → exit 100
    （`project_recovery_r1_stall_answer_reaches_the_snapshot_decisions` が `the answer is in the snapshot decisions` で panic）
- 直した後（unit の提出時）: 同じ vitest → exit 0（3 passed）、同じ nextest → exit 0（1 passed）、`compare project_controller` → 15/15 matched。
- closeout の HEAD で再実行: 同じ vitest → exit 0（`Tests  3 passed | 38 skipped (41)`）。nextest は下の (b)(c) と同じ 1 回の実行で
  `project_recovery_r1_stall_answer_reaches_the_snapshot_decisions` が PASS。
- 試験が確かめること: enabled の案件で人が R1 の問いに答えると待ちが解け、同じ key を聞き直さない（判断の履歴の 64 件の窓の外に出ても）。
  子がさらに終端になると新しい key で 1 回聞く。答えの行は no-progress の連続に数えない。

### (b) envelope R10 と承認の照合（unit strategy-dedupe）

- R10 は直す前から自己申告の承認を拒否していた（既に直っていた）。試験 `strategy_r10_approval_field_only_is_not_approval` と
  `strategy_r10_human_decision_record_approves` を足し、production の code を base のまま流して pass した:
  `cargo nextest run -p task-core strategy_r10_ external_exchange_import_injection_stays_discussion external_exchange_propose_is_mcp_draft external_exchange_envelope_`
  → `14 tests run: 14 passed`。`approval` の欄だけの文書は R10 で拒否、`human:` の決定の記録を渡すと受理、`mcp:`・`cos:`・`operator:` の回答は受理しない。
- 重複の前後（`git grep`）: 照合の本体が `envelope::human_approved` と `Input::human_approval` の 2 か所、手書きの照合が CoS の strategy の門
  （`human_approvals`）と案件の概要（`strategy_series`）の 2 か所 → `task_core::strategy::human_approval(&DecisionRecord)` の 1 か所。
  `approving_human` は 0 件。照合の条件（問いが name と sha256 を 1 回ずつ、key が `strategy-approve-v<n>`、answered、最後の回答が
  `human:<名前>` の approve、sha256 が内容と同じ）は変えていない。
- 直した後（unit の提出時）: 同じ command → 14 passed。`cargo nextest run -p task-core strategy parent_checkpoint discussion_exchange` → 106 passed。
- closeout の HEAD で再実行: 下の 1 回の nextest で `strategy_r10_*` 2 件・`external_exchange_envelope_*` 11 件・`strategy_contract_approval_*` 2 件が PASS。

### (c) 行の無い案件を指す task 1 件で tick 全体が Err（unit dispatch-skip）

- 直す前（試験を先に足して実行）: `cargo nextest run -p task-dispatch --lib -E 'test(dispatch_project_row_missing_)'` → exit 100
  ```
  dispatch_project_row_missing_skips_only_that_task panicked …:
  one task with a missing project row must not fail the tick: Store(Invalid("project … of task … is not in the store; the run's Project.request cannot be read"))
  ```
  final review・設計 review・親の途中評価の起動口の 3 件も同じ `Store(Invalid(...))` で落ちた（gate-paths の 1 回目、8 件中 3 件 failed）。
- 直した後: 行の無い案件の task は admit の案件の行の gate（`AdmissionStop::ProjectRowMissing`）で ready のまま見送り、同じ tick の普通の task は
  dispatch される。store の I/O の失敗は今までどおり tick の `Err`。final review は target の同期の前に見送り、設計 review は待ちのまま、
  親の途中評価は試行を数えない。同じ command → exit 0（8 passed）。
- closeout の HEAD で再実行（(a)(b)(c) をまとめた 1 回）:
  `cargo nextest run -p task-dispatch -p task-core --lib --status-level pass -E 'test(project_recovery_r1_stall_answer) | test(dispatch_project_row_missing_) | test(strategy_r10_) | test(external_exchange_envelope_) | test(strategy_contract_approval)'`
  → exit 0、`23 tests run: 23 passed, 3507 skipped`（`dispatch_project_row_missing_*` 8 件を含む）。

### (d) r1-ts の条件の ADR 付記（unit r1-answer）

- 直す前: ADR 2026-11-27-r1-stall-shadow に 2026-12-05 の付記が無く、r1-ts が足した条件（到達を記録していない Outcome がある間は出さない、
  未到達の Outcome が無いときは出さない、mode を TS で見ない、規則の順）は書かれていなかった。
- 直した後: 84 行目に「## 付記（2026-12-05、R1 の答えの扱いと r1-ts の条件）」。
  `grep -qE '^## 付記.*2026-12-05' agent-docs/adr/2026-11-27-r1-stall-shadow.md && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/check-doc-links.sh` → exit 0。

### (e) 重複の除去

- ParentCheckpointCriterion: `git grep -c ParentCheckpointCriterion -- crates web scripts docs` → 直す前も後も出力なし（0 件。子 8 で消えていた）。
- is_internal: `git grep -n "fn is_internal(" -- crates/task-core crates/task-ops crates/task-api` → 直す前 3 件（`parent_checkpoint.rs`・
  `strategy/mod.rs`・`project_overview.rs`）、直した後 1 件（`strategy/mod.rs` の `pub fn is_internal`）。
- driver の写し: 写しの印（`urllib.request.Request(`・`send_signal(signal.SIGTERM)`・`"--release"`・`UPDATE script_domain_modes` など 8 種）の行数が
  `long-horizon-pilot/driver.py` 8→0、`parent-eval-blind/driver.py` 8→0、新しい `pilot_daemon.py` 0→8。直す前の既存の試験
  （`test_driver_usage.py` 15 件・`test_driver.py` 19 件）は pass で、start・stop・api・deploy_ts の試験は無かった。直した後:
  `test_pilot_daemon.py` 11 件・`test_driver_usage.py` 18 件・`test_driver.py` 21 件が OK。closeout の HEAD で 3 本とも再実行して OK。
- R1 の Python と Rust: ADR 2026-11-27-r1-stall-shadow の「## 撤去」は「無し。R1 の Python は識別実験の記録として残し、controller の経路では
  使わない」。r1-answer が `git grep -nE 'r1_rule|r1_bench'` で、`crates/`・`control-ts/`・`scripts/`・`web/`・`config/` に import・実行の経路が
  無いことを確かめた。決定は変えず、確かめた結果を同じ付記の「R1 の Python の扱い」に書いた。

## 段 fix の 1 回目の統合の失敗と check の置き換え

- 1 回目の integrate-fix は 9 本の検査のうち 1 本だけが落ちた（task の events `integration_check_finished`、DB の読み取りで確認）:
  `git diff --quiet $(git merge-base HEAD main) -- crates/ && bash scripts/dev/test-affected.sh` → exit 1（167 ms）。
- 理由: この check は driver-dedupe の受け入れ「`crates/` を変えない」を統合の後の HEAD で見ていた。同じ段の r1-answer・strategy-dedupe・
  dispatch-skip が `crates/` を変えるので、統合の後は必ず差分があり、成り立たない。driver-dedupe 自身は `crates/` を変えていない
  （unit の範囲の check で確認済み）。
- ほかの 8 本（`test_pilot_daemon.py` 等の unittest、`strategy_r10_` の nextest、is_internal・ParentCheckpointCriterion の grep、
  fmt＋clippy＋test-affected、test-affected、clippy、fmt、`celeris:repo-health/1`）は exit 0 だった。
- 自動 replan（`auto_replan_requested`、計画 v2）で、その check を「両方の driver.py が `pilot_daemon` の 4 関数を呼ぶ」ことを見る check に替えた:
  `for f in scripts/dev/parent-eval-blind/driver.py scripts/dev/long-horizon-pilot/driver.py; do for fn in start stop api deploy_ts; do grep -q "pilot_daemon\.$fn(" "$f" || { echo "missing pilot_daemon.$fn( in $f"; exit 1; }; done; done`
  同時に段 sync（doc-sync）を足した。2 回目の integrate-fix は 9 本すべて exit 0 で段が統合された（`phase_integrated`）。
  段 sync の integrate-sync も 7 本すべて exit 0。
- 学び: 同じ段に `crates/` を変える unit があるとき、「X を変えない」は unit の範囲の check（`CELERIS_WU_BASE`）だけで見て、統合で流れる check は
  成果そのもの（grep・試験）にする。

## LoC（基準は起票時の main の head。script と分類規則は基準の commit から取り出して基準と HEAD の両方に当てた）

測定:
```
git show <base>:scripts/dev/source-size-report.py   > $TMPDIR/loc/source-size-report.py
git show <base>:scripts/dev/source-size-report.toml > $TMPDIR/loc/source-size-report.toml
python3 -I $TMPDIR/loc/source-size-report.py --config $TMPDIR/loc/source-size-report.toml --exclusive-classes --rev <base|HEAD> --format json
```
（`<base>` は `git merge-base HEAD main`。両方 exit 0、totals の consistent は true。`--files` で file ごとの class も出した。）

| 区分 | 基準 | HEAD | 差 |
|---|---:|---:|---:|
| production（全言語、view product_only） | 395,067 | 395,163 | +96 |
| production Rust | 347,763 | 347,850 | +87 |
| production TypeScript | 36,161 | 36,170 | +9 |
| 試験 external_test（全言語） | 498,749 | 499,456 | +707（Rust +580・TS +86・Python +41） |
| evaluation_infra（Python。long-horizon-pilot の dir） | 145,341 | 145,740 | +399 |
| tooling（Python。parent-eval-blind/driver.py） | 28,162 | 28,117 | −45 |
| own_total_with_tests | 1,092,521 | 1,093,678 | +1,157（Rust +667） |

production Rust の +87 の内訳（file ごとの production 行の差）:
- r1-answer +66: `project_decider_ts.rs` +63（`decision_history`＝64 件の窓と窓より古い答えの行、答えの行の progress_epoch の写し、
  `answer_decision`＝再開の行の読み方）、定数 2 個の移動（`project_controller.rs` +6・`project_resume.rs` −3）。
- dispatch-skip +48: `dispatch_admission.rs` +16（案件の行の gate）、`prompt_ancestors.rs` +16（`chain_project`・`task_lineage`・`lineage_fact`）、
  `review_spawn.rs` +7、`dispatch_run.rs` +5、`design_gate.rs` +3、`run_context.rs` +1。unit の記録では +48 のうち注釈が +34、code が +14。
- doc-sync +2: `project_proposal.rs` の `SnapshotDecision.kind` の doc comment。
- strategy-dedupe −29: `parent_checkpoint.rs` −8、`envelope.rs` −8、`project_overview.rs` −7、`strategy_gate.rs` −4、`strategy/mod.rs` −2。

production TypeScript の +9: `control-ts/src/domains/project_controller.ts`（規則 1c の答えた key の判定と型の説明）。

試験の増加の理由: (a)(b)(c) の直す前に落ちる試験と回帰の試験。Rust +580 は `dispatch_project_row_missing.rs` +289（新規）、
`project_recovery.rs` +97（r1-answer）、`dispatch_admission/tests.rs` +70、`envelope/tests.rs` +60、`tests/mod.rs` +24
（`run_extras_reading_lineage`）、`run_extras`・`review_human_inputs` の引数の変更に合わせた呼び出しの置き換え 8 file +40
（`conversation_cos.rs` +24 ほか 7 file +16。rustfmt の折り返しで行が増えた）。TS +86 は vitest の R1 の答えの 3 件。Python は driver-dedupe の
`test_pilot_daemon.py` +296（新規。一時 daemon の手順を初めて単体で試す）・`test_driver_usage.py` +52・`test_driver.py` +41。

script（production の view の外）: driver-dedupe は evaluation_infra の `driver.py` −59・`pilot_daemon.py` +110、tooling の
`parent-eval-blind/driver.py` −45 で、試験を除く script は +6。増えた分は helper の docstring と引数の行。

## 重複の差分（repo health の dup の欄、基準と HEAD）

`python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base <base> --head <base>` と `--head worktree`（HEAD と同じ、dirty false）の
report の `dup.*` の finding を比べた（両方 exit 0、verdict pass、new 0・worsened 0）。

| rule | finding の数（基準 → HEAD） | 値の合計（基準 → HEAD） |
|---|---|---|
| dup.contract | 231 → 231 | 538 → 538 |
| dup.state | 24 → 24 | 63 → 61 |
| dup.public-surface | 95 → 95 | 235 → 235 |
| dup.test-fixture | 27 → 27 | 0 → 0 |

- dup.state の −2 は driver-dedupe による: 表 `script_domain_modes` の書き手 3 → 2、表 `script_generations` の書き手 4 → 3
  （2 つの driver の UPDATE が `pilot_daemon.py` の 1 か所になった）。基準だけ・HEAD だけにある dup の finding は無い。
- repo health の dup の rule は関数単位の写しを数えないので、(b)(e) の減少は `git grep` で数えた: 承認の照合 4 か所 → 1、`is_internal` 3 → 1、
  driver の一時 daemon の手順（約 60 行）2 → 1。新しい重複は足していない（案件の行の読み取りは `chain_lineage` の 1 か所、再開の規則名と
  schema は書く側と読む側で 1 つの定数）。

## 新しい状態・型・レイヤーと安全の境界の確認

差分の path で確かめた（`git diff --name-only $(git merge-base HEAD main) HEAD`）:
- `crates/task-core/migrations/`・`crates/task-core/src/store/`・`crates/task-core/src/model/events.rs`・`config/`・`web/` の変更は 0 件。
  表・列・event の種類・config の欄・API の欄・画面は足していない。
- `git diff -U0 <base> HEAD -- crates control-ts/src` で、足した行に `struct`・`enum`・`trait`・`type` の宣言と TS の `export interface/type/class` は
  0 件（grep の数 0）。足したのは既存の enum の variant 2 つ（`AdmissionFact::ProjectRow`・`AdmissionStop::ProjectRowMissing`）、既存の
  `AdmissionInput` の欄 1 つ、snapshot の既存の文字列の欄 `kind` の値 `resume`。新しいファイルは試験 2 つと `pilot_daemon.py`（2 つの driver の
  写しを移した helper で、新しい層ではない）と進捗。
- 高 risk の path class に当たる変更は 2 file だけ:
  - `crates/task-dispatch/src/dispatch_admission.rs`（class budget、+19 −3）: 足したのは run を起こさない側の止め（案件の行が無ければ見送り）で、
    eligible の後・disk の critical の前に置いた。既存の gate（予算・quota を含む）は消しても順を変えてもいない。予算の不明な費用で止める条件
    （budget-unknown-cost-stops）は変わらない。
  - `crates/task-dispatch/src/health_review/design_gate.rs`（class review-gate、+9 −6）: `start_side_review` の「task の dir が無い」の let-else に
    「案件の行が無い」を足し、`Err` を `Ok(None)`（run を起こさない）に替えただけ。設計 review の判定・`design_review_hold`・`design_verdict` は
    触れていない。判定が無いまま計画を採用する経路は無い（試験 `dispatch_project_row_missing_design_gate_waits_and_retries`）。
  - credential・sandbox・store・events・lease・selfdeploy・authz・transaction・event-apply・browser・worker-finish の path は 0 件。
- 承認ゲート: 人の承認は決定の記録（最後の回答が `human:` の approve）だけから導き、envelope の `approval` の欄は承認にも外へ出す許可にも
  ならない（`strategy_r10_*`・`external_exchange_envelope_*`・`strategy_contract_approval_*` が HEAD で pass）。照合の条件は変えていない。
- 安全の境界 (c): 行の無い案件の task は今までどおり run を起こさない。変えたのは tick 全体の `Err` → その task だけの見送り。store の I/O の
  失敗は今までどおり `Err`（`dispatch_project_row_missing_store_failure_fails_the_tick`）。境界を変える必要は無かったので、人への決定は出していない。
- (a) は controller が enabled の案件だけに効く。本番の controller の mode（shadow 以下、人の決定 2026-11-27 after-r1 b）は変えていない。
  shadow では escalate の効果が抑えられ、答えの行も生まれない。

## 配送の修復（release の準備の script-bundle-tests）

2026-12-05 の delivery-repair のコメントで差し戻された。WorkUnit epoch-retry が直した（詳細は
`agent-docs/progress/2026-12-05-goal-loop-repair/epoch-retry.md`）。

- 失敗: release の準備の段 script-bundle-tests が `72 tests run: 71 passed, 1 failed`。
  `crates/celeris/tests/script_compare_lane_rules.rs:172` の `assert_eq!(record.isolate_epoch, 1);` が `left: 2 right: 1` で落ちた
  （試験 `script_compare_dispatch_match_rollback_and_replay`）。
- 原因: 試験の support は dispatcher の 50 ms の deadline の `timeout` を環境の遅さとしてやり直す。JS の実行中に deadline を過ぎると
  `script-runtime` の watchdog が isolate を作り直すので、やり直した compare に答えた isolate の epoch は 2 になる。epoch を 1 に固定した
  試験の期待の誤りで、production の不具合ではない。
- この task の差分が原因でない: task の差分（`git diff e756fba6...d6497253`）は script-runtime・daemon の script 層・`script_policy.rs`・
  script_compare の試験と support・`lane_rules` 等の TS の判定に触れていない（該当 path の `--name-only` が 0 行）。main 側の release
  e756fba6c812 の gate では同じ段が `72 passed` だった。
- 直し方: `support/script_compare.rs` に `assert_isolate_epoch` を 1 つ置き（`restarts == watchdog_terminations` と
  `isolate_epoch == restarts + 1`）、3 file（lane_rules・route_priority・cos_digest）の固定の期待を置き換えた。timeout が無ければ期待は 1 のまま。
  production code・dispatcher の deadline・script-runtime・scripts/selfdeploy は変えていない。
- 再現（負荷なし、一時の試験。commit していない）: compare の前に `handle.restart()` で作り直すと、直す前の期待が `left: 2 right: 1` で落ちる。
  `Atomics.wait` で止まる領域を bundle に足して deadline 50 ms で呼び、watchdog に作り直させても同じく `left: 2 right: 1`。新しい期待は
  watchdog の後（epoch 2）と作り直しなし（epoch 1）で通り、watchdog でない restart は落とす。`5 tests run: 2 passed, 3 failed`（3 件の失敗は意図どおり）。
- 試験 LoC（base の source-size-report を base と HEAD に当てた）: external_test +24（Rust）、production 0、own_total_with_tests +24。
- 検査（提出時の HEAD）: `bash scripts/dev/test-affected.sh` → exit 0、`979 tests run: 979 passed`、`script bundle SKIP: 0 件`。
  script_compare の 3 file → `25 tests run: 25 passed`。`cargo clippy --workspace -- -D warnings`・`cargo fmt --all -- --check` → exit 0。
- 本番への反映は人の手順: `scripts/selfdeploy/release.sh` → `scripts/selfdeploy/verify.sh` → GUI の「リリース」画面から昇格。この修復は実行していない。

## 変更（commit の件名）

段 fix:
- `driver-dedupe: 一時 daemon の手順を pilot_daemon.py に寄せ、2 つの driver の写しを消す`
- `driver-dedupe: test-affected.sh の変更を戻し、試験の一覧への追加を進捗の提案に書く`
- `driver-dedupe: 進捗に提出時の HEAD の検査の結果を書く`
- `goal-loop 2 r1-answer: R1 の問いへの人の答えを snapshot の decisions に載せ、答えた key の R1 は待たずに進む。ADR に付記する`
- `goal-loop 2 r1-answer: 進捗に提出時の HEAD の検査の結果と LoC を書き、status を done にする`
- `dispatch-skip-core: 行の無い案件を指す task だけを admit の案件の行の gate で見送り、tick 全体を Err にしない`
- `dispatch-skip-core: 進捗に直す前の失敗と直した後の検査の結果を書く`
- `dispatch-skip-core: ADR の付記の関数名と warn の位置を実装に合わせる`
- `goal-loop strategy-dedupe: 人の承認の照合を strategy::human_approval 1 つに寄せ、is_internal の写しを消す`
- `goal-loop strategy-dedupe: ADR の付記を範囲の外として取り消し、文面を進捗の提案に移す`
- `goal-loop strategy-dedupe: 進捗に差し戻しの後の検査の結果を書く`
- `gate-paths: final review・設計 review・親の途中評価の起動口でも行の無い案件の task だけを見送り、review_lineage を消す`
- `gate-paths: dispatch_one・spawn_review・dispatcher module の行を base 以下に戻す（admit の fact は lineage_fact のまま、reviewer の選択と lineage を 1 つの分岐に、side review は dir と lineage を 1 つの let-else に）`
- `gate-paths: 進捗に final review・設計 review・親の途中評価の経路の直す前と直した後、design_gate.rs の設計の判断を書き、ADR の付記を足す`
- `gate-paths: 進捗に提出時の HEAD の検査の結果を書く`
- `close-dispatch-skip: 統合後の HEAD の検査の結果と行数の差分を進捗に書き、status を done にする`
- 統合: `integrate wu/dispatch-skip-core (phase dispatch)`・`integrate wu/gate-paths (phase gates)`・`integrate wu/close-dispatch-skip (phase close)`・
  `integrate wu/dispatch-skip (phase fix)`・`integrate wu/driver-dedupe (phase fix)`・`integrate wu/r1-answer (phase fix)`・`integrate wu/strategy-dedupe (phase fix)`

段 sync:
- `goal-loop doc-sync: 承認の照合の一本化と R1 の答えの kind resume を ADR 2 件の付記と SnapshotDecision の doc に書く`
- `goal-loop doc-sync: 進捗に提出時の HEAD の test-affected の結果を書き、status を done にする`
- `integrate wu/doc-sync (phase sync)`

段 close:
- `goal-loop closeout: task の進捗に (a)〜(e) の前後の証拠・LoC・重複の差分・統合の失敗・未解決をまとめる`
- `goal-loop closeout: 進捗に提出時の HEAD の検査の結果を書く`

配送の修復（段 gatefix）:
- `goal-loop 2 epoch-retry: script_compare の isolate_epoch の期待を、timeout のやり直しでの watchdog の作り直しの回数 + 1 にする`
- `goal-loop 2 epoch-retry: 進捗に配送の修復の原因・再現・検査の結果を書く`

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

closeout は code を変えていない（変えた path はこの進捗 1 file）。
- `cargo nextest run -p task-dispatch -p task-core --lib --status-level pass -E 'test(project_recovery_r1_stall_answer) | test(dispatch_project_row_missing_) | test(strategy_r10_) | test(external_exchange_envelope_) | test(strategy_contract_approval)'`
  → exit 0、`23 tests run: 23 passed, 3507 skipped`
- `corepack pnpm@12.6.0 -C control-ts exec vitest run src/domains/project_controller.test.ts -t "r1 stall answer"` → exit 0、`Tests  3 passed | 38 skipped (41)`
  （作業ツリーに node_modules が無かったので先に `corepack pnpm@12.6.0 -C control-ts install --offline --frozen-lockfile` → exit 0）
- `python3 -I -W ignore::ResourceWarning scripts/dev/long-horizon-pilot/test_pilot_daemon.py`・`… test_driver_usage.py`・
  `python3 -I scripts/dev/parent-eval-blind/test_driver.py` → 3 本とも OK
- LoC・dup の測定は上の節（両方 exit 0）
- `bash scripts/dev/test-affected.sh` → exit 0（`test-affected: 試験対象の変更なし（docs のみ等）`。repo health の検査器の試験 126 件 OK、
  `repo_health_gate: all checks passed`、`repo-health: verdict=pass exit=0 … fail_grade=0 new=0 worsened=0`。基準は git merge-base HEAD main）
- `cargo clippy --workspace -- -D warnings` → exit 0
- `cargo fmt --all -- --check` → exit 0
- `sh scripts/dev/progress-index.sh --check` → exit 0（ok）、`sh scripts/dev/check-doc-links.sh` → exit 0（ok）
- 範囲の check `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0、出力はこの進捗の path 1 件だけ

## 本番への移行

- config の変更は無い（欄を足していない・消していない）。DB の migration も無い。
- 反映は人が行う: `scripts/selfdeploy/release.sh` で release を作り、`scripts/selfdeploy/verify.sh` で本番のデータに対して検証し、
  GUI の「リリース」画面から昇格する（手順は `docs/ops/selfdeploy.md`）。この task は release を作らず、昇格もしない。
- 反映後に変わるのは (c)（行の無い案件の task だけを見送る）と (b) の照合の実装の場所。(a) は controller が enabled の案件でだけ効くので、
  本番の controller の mode（shadow 以下）のままでは挙動に出ない。

## 未解決

| 事項 | 担当 | 再開の条件 |
|---|---|---|
| R1 以外の問いの key（`no_progress:`・`root_failed:`・`attempts_exhausted:`）に人が答えた後も、TS の `escalateOnce` が同じ key の escalate を見て待ちを返すかは未確認（r1-answer がコードを読んだ範囲では同じ形の待ちが残る） | 親 01M9297Q5X48W0KRTP7Q02MFMS の取りまとめ（CoS）。子 1 01M9297Q66MS329DFNS1R0QBN4 の監査の結果で、key ごとに「答えた後に何をするか」を決める task を起票する | 子 1 の監査が出たとき、または親の手順 5 の E2E（承認の応答で待ちが解けること）を起票する前 |
| 行の無い案件の task の見送りの記録は `tracing::warn!` だけで、TickReport・event には出ない。行の無い task が残ると毎 tick warn が出る | 親の取りまとめ（CoS） | 本番の log にこの warn が出たとき、または親の手順 4（画面で blocked の理由を辿れる）で見送りを人に見せる必要が出たとき |
| 親の途中評価の tick の段の試験は起動口の直接の呼び出しまで（行の無い root を `launch_all` で回す試験は無い） | 親の取りまとめ（CoS） | 親の途中評価の経路を次に変える task |
| `sh scripts/dev/long-horizon-pilot/test-git-seed.sh` が `FAIL: out/o1.txt is not on main` で exit 1（起票時の main の head でも同じ。落ちるのは `stub_harness.py` の commit の検査）。直していない | 子 3（評価の土台）か、long-horizon-pilot の道具を次に使う task | 親の手順 5 で long-horizon-pilot の E2E を使う子を起票する前に直す |
| `scripts/dev/test-affected.sh` の long-horizon-pilot の一覧に `test_pilot_daemon.py` と `parent-eval-blind/test_driver.py` が入っていない（入れるまでは手で走らせる） | 親の取りまとめ（CoS）が小さい task で起票する | 次に `scripts/dev/test-affected.sh` を変える task、または 2 つの driver か `pilot_daemon.py` を次に変える task |

解消済み: r1-answer の未解決の 1 件目（`SnapshotDecision.kind` の doc に `resume` が無い）と strategy-dedupe の提案（ADR 2026-11-22 の D5.4 付記・
ADR 2026-11-23 の付記）は unit doc-sync が直した。

## 提案

- 上の未解決の 1 件目（R1 以外の問いの答えの後の待ち）は、親の E2E の「承認の応答で待ちが解ける」と同じ不具合の形なので、子 3 か E2E の
  task の前に key ごとの扱いを決める。
