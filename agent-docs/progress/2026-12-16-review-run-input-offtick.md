---
title: tick の外へ (f) — review 材料と run の文書一覧
tasks: [01M9XWG8JJZ4YST6MR6MB9K6BM]
status: done
updated: 2026-12-16
---
# tick の外へ (f)

完了（2026-12-16）。表の #16（5 行。policy は tick の外の呼び出しと tick の 2 行に分けて 3 行で書いた）・#18・#9a の git を、全て tick の thread から外した（#16 policy の tick の外の呼び出しと target_base は元から tick の外で、target_base には上限を付けた）。決定は ADR tick-git-nfs-stall §28（main が §26・§27 を先に使ったので close-out で付け替えた）と付記「survey16」「review-repair」「phase-health」「design-policy」「close-out」にある。
基準は `git merge-base HEAD main`。close-out で `git rebase main`（main の先頭は件名 `repair-rollback-offtick record: 提出時の HEAD の検査の結果を書く`）を行い、衝突は main の側を残して解いた（下の「close-out」）。

## 対象の表

位置は survey16 の時点の main の行（関数の定義か呼び出しの行。直す前の code）。path は `crates/task-dispatch/src/` 相対。「tick 上か」は全呼び出し元を列挙した結果（直す前）。close-out の取り込みの後の main に当てて、関数名と呼び出しの関係を `git grep` で確かめ直した。main の側で動いたのは `worker_finish.rs`（main の repair-rollback-offtick の変更で `on_worker_finished` は :169、planner の分岐は :249）と `review_spawn.rs` の `review_target_ref`（:1159）だけで、下の表はその値に直した。他の関数と呼び出しの関係は変わっていない。

| 対象 | 位置・呼び出し | tick 上か | 上限 | 今回の扱い |
|---|---|---|---|---|
| #16 policy（tick の外の呼び出し） | `health_review/policy.rs:219`（rev-parse）・`:260`（archive）・`:289`（`git_stdout`）。`with_base_checker` :210、`load_review_policy` :60。呼び出し元 (1) `worker_profile.rs:54` `RunWorkspace::into_context`、(2) `gate.rs:758` `with_checker` ← `run_health_check` ← `health_gate`（← `check_item.rs:221` `evaluate_at`、`review_item.rs:126` `HealthInputJob::attach`）と `gate.rs` の `git_stdout` :690・:895・:1065・:1100 | いいえ。(1) は run の起動の非同期部分の spawn_blocking、(2) は `run_item` :447 の spawn_blocking と review の非同期 task | `REVIEW_POLICY_TIMEOUT` 20 s（rev-parse・archive・tar・python の合計。各 git は残り時間）。health_gate は `HEALTH_INPUT_TIMEOUT` 600 s を `test_timeout::cap` で切った deadline | 残す。既に tick の外で上限がある。場所も上限も変えない |
| #16 policy（planner の完了） | `design_gate.rs:139` `base_review_policy` ← `plan_review_policies` :131 ← `design_brief_gate` :146 ← `planner_flow.rs:121` `on_planner_finished` ← `worker_finish.rs:249` `on_worker_finished` :169 ← `drain_completions`。`repo_review_base` :85 → `review_target_ref`（`review_spawn.rs:1159`） | はい（完了の tick） | 方針は repo ごとに 20 s。`review_target_ref` は repo の行に `default_branch` が無く木の子でないときだけ `resolve_default_branch`（`changes::git` 30 s） | 移した（design-policy unit、決定 5、§28 付記 design-policy）。`on_worker_finished` の入口（run を手元から外す前）で `planner_policy_wait` が base（`PolicyBase`。DB と作業場所だけ）を決め、§22 の完了の送り直し（`RepairFinishRuns` の `RunEnd` の段）の仕事 `FinishJob::Policies` として worker が target の解決と方針を読む。答えが無い tick は何も書かずに返り、送り直した完了で `design_brief_gate` が答えを取り出して今までと同じ判定をする。読むのは作業場所の全 repo（計画の repo は入口で決まらない）で、判定は計画の repo の分だけを使う |
| #16 policy（設計 review の起動） | `input.rs:930` `base_review_policy`・`:968` `show_at` ← `requested_policy` :924 ← `design_gate.rs:257` `design_review_hold` :214 ← `dispatch_run.rs:191`（`dispatch_one` の admission）。`repo_review_base` → `review_target_ref` | はい（dispatch の tick） | 方針 20 s + owner 地図の `git show` 20 s。`review_target_ref` は上と同じ条件で 30 s | 移した（design-policy unit、決定 6、§28 付記 design-policy）。`start_side_review` の文脈を閉包にし、`run_side_reviewer` が adapter の前に spawn_blocking で組む。設計 review の閉包は tick が決めた base（DB だけ）・write path・`policy_sha256`・risk・brief・要約を持ち、target の解決・方針・owner 地図の `git show` を読む |
| #16 check_item | `health_review/check_item.rs:533` `head_commit` ← `phase_target` :512 ← `phase_health` :609 ← `dispatcher/phase_integration.rs:645` `start_integration`。同じ `phase_health` と `work_units.rs:96` `work_unit_health` :551 の `health_review_target` :581 → `review_target_ref`。`HealthTarget` の消費は統合の非同期 task（:726 `at_head` → `run_integration_checks` → `run_item` の spawn_blocking）と WU の検査の非同期 task（`work_units.rs:124`）だけ | はい（統合の開始と WU の検査の開始の tick） | `head_commit` は無し（`Command::output`）。`review_target_ref` は `default_branch` 未設定の repo だけ 30 s | 移した（phase-health unit、決定 2、§28 付記 phase-health）。tick は DB だけの入力を組む: review target は `TargetSpec`（`target_spec` の親 branch・既定 branch の設定・source の path）、段の統合の base は `PhaseHealth`（段の基点。無ければ HEAD を読む印）。HEAD の rev-parse（`changes::git` 30 s）は統合の spawn_blocking の先頭で `integrate` の前に `PhaseHealth::before_merge` が読み、target の解決（`review_target`）は WU の検査と段の統合の両方で `evaluate`（`run_item` の spawn_blocking）が行う |
| #16 target_base | `health_review/target_base.rs:40` `git`（merge-base --all・merge-tree --write-tree・show・commit-tree）← `commit_of`・`is_ancestor`・`resolve`・`commit_merge` ← `health_base` :99 ← `check_item.rs:195` `evaluate` ← `run_item` :447 `spawn_blocking` ← `run_integration_checks`（`phase_integration.rs:206`）← 統合の非同期 task :730 と WU の検査の非同期 task `work_units.rs:124`。呼び出し元はこの 1 つ | いいえ（両経路とも spawn_blocking） | 無し（`Command::output`） | 場所は残し、上限を付けた（phase-health unit、決定 3）。`changes::git_with_env` に替え、読み（rev-parse・merge-base・show）は `GIT_TIMEOUT` 30 s、object を書く merge-tree・commit-tree は `GIT_WRITE_TIMEOUT` 300 s。許す exit code の集合は同じ。起動失敗・打ち切り・それ以外の code は `Err` で、今までの「読めない」（Unavailable → Error。合格にしない）と同じ |
| #16 checkpoint / review | `checkpoint.rs:43` `resolve_default_branch`・`:48` `changes` ← `gather_repo_facts` :24 ← `dispatcher/review_verdict.rs:598` `try_review_repair` :537 ← `on_review_finished` :442 ← `drain_completions`（`dispatcher.rs:1725`） | はい（完了の tick。`WorkerFinished`・quota の精算・supervisor の取り外しの後） | `changes::git` の各 30 s（status・rev-parse・diff・log の各 1 回） | 移した（review-repair unit、決定 1、§28 付記 review-repair）。review の非同期 task が `review_task` の戻りの後・ADR-0118 の snapshot 照合の前に、修復を試みうる review（修復できる種類の task で、不合格か reviewer 未判定）だけ `spawn_blocking` で読み、`ReviewOutcome::repair_diff_stat` で届ける。`try_review_repair` は git を起こさない。照合に落ちた判定は `target_stale` で材料ごと捨てる |
| #16 checkpoint / integration | `checkpoint.rs:43`・`:48` ← `gather_repo_facts` ← `dispatcher/phase_integration.rs:1171` `schedule_integration_check_repair` :1097 ← `on_integration_finished` :822 ← `drain_completions` | はい（統合の完了の tick） | `changes::git` の各 30 s | 移した（phase-health unit、決定 4、§28 付記 phase-health）。統合の非同期 task が検査の後、不合格があれば `RepairFactsSite::of_first_git_repo`（以前と同じ先頭の git の repo の作業ツリーと branch）で読み、`IntegrationRun::repair_diff_stat` で届ける。`schedule_integration_check_repair` は git を起こさない。task・WU が running でない結果は既存の規則で捨てる |
| #18 docs | `dispatcher/run_context.rs:830` の `repo_doc_items`（:750 から）← `mounted_knowledge` :719 ← `run_extras` :29（:339）← `dispatch_one` | はい（直す前。dispatch の tick） | resolve_default_branch・docs::list 各 30 s | 移した。`run_prepare::KnowledgeInput::read`（tick の外の worker、`OffTickAnswers`）。lease の前で待ち、mount の順序と索引の中身は同じ（§28） |
| #9a start HEAD | `dispatcher/write_set_record.rs:66` の `run_start_head` ← `run_write_bases` :56 ← `dispatch_run.rs:971` | はい（直す前。dispatch の tick） | 各 30 s | 移した。`run_prepare::run_write_bases`。#18 と同じ worker が worker を起こす前（lease の前）に開始 HEAD を固定する（ADR-0130 D2 を守る。§28） |

`review_target_ref` の他の呼び出し元（取り込みの後の main で `review_spawn.rs:1190` `review_sync_targets`・`:1203` `target_commit_time`・`policy.rs:341` `review_policy_target`）は表の #10b・#11（review の起動の同期）の行で、この task の対象外。本番の repos 行の `default_branch` が全件設定されているかは未確認（設定されていれば `review_target_ref` は git を起こさない）。

## 変更

- commit 件名: `phase 1: run の文書一覧と開始 HEAD を tick 外で用意する`（#18・#9a）。
- commit 件名: `phase 1: Git を読まない run の起動を同じ tick に保つ` — Git の採取場所も repo mount も無い入力は同じ組み立て関数を即時実行する。
- commit 件名: `phase 1: 起動前の読みの owner を構造検査の期待値に加える`。
- commit 件名: `phase 1: 文書一覧の試験 fixture のパスをリンク検査に合わせる`。
- commit 件名: `phase 1: 統合の衝突で ADR の節を §26 にしたので参照を揃える`。
- commit 件名: `phase 1: #16 の 5 行の呼び出し元・上限・移し先を確かめ、決定と 3 unit の brief を ADR と進捗に書く`（survey16。crates/ は変えていない）。
- commit 件名: `review-repair: 最終 review の修復の材料（diff_stat）を review の非同期 task で読み、判定の適用の tick は git を起こさない`（review-repair）。
- commit 件名: `review-repair record: 試験の結果と直す前の再現を ADR と進捗に書く`（review-repair）。
- commit 件名: `review-repair fix: 巨大関数の行を増やさないよう、材料の読みと snapshot の照合を ReviewOutcome::settle にまとめる`（review-repair）。
- commit 件名: `review-repair record: 健全性・clippy・fmt の結果を進捗に書く`、`review-repair record: test-affected の結果を進捗に書く`（review-repair。進捗だけ）。

- commit 件名: `phase-health: 段の統合の health の入力（merge の前の HEAD・review target の解決）と統合の修復の材料（diff_stat）を統合の非同期 task で読み、target_base の git に上限を付ける`（phase-health）。
- commit 件名: `phase-health fix: dispatcher.rs の本体の行を増やさないよう、統合の結果の型 IntegrationRun を統合の owner の phase_integration.rs へ移す`（phase-health）。
- commit 件名: `phase-health record: 決定・試験の結果・直す前の再現を ADR と進捗に書く`、`phase-health record: test-affected の結果を進捗に書く`（phase-health。文書だけ）。
- commit 件名: `design-policy: planner の完了の review 方針を完了の送り直しの worker で読み、設計 review の起動の方針と owner 地図を side review の run の非同期部分で読む`（design-policy）。
- commit 件名: `design-policy fix: dispatcher の module の本体の行を増やさないよう、review 方針の base（PolicyBase・repo_review_base）を方針の owner の policy.rs へ移す`（design-policy）。
- commit 件名: `design-policy record: 決定・変えた行・試験の結果・直す前の再現を ADR と進捗と owner 地図に書く`、`design-policy record: test-affected の結果を進捗に書く`（design-policy。文書だけ）。
- commit 件名: `close-out: main の ADR §26・§27 と番号が重なったので、この task の節と参照を §28 にし、取り込みで決めたことを付記する`（close-out）。
- commit 件名: `close-out fix: main の §27 で RepairFacts が大きくなり large_enum_variant で clippy が落ちるので、完了の答え FinishFacts の作業ツリーの事実を箱に入れる`（close-out）。
- commit 件名: `close-out record: 進捗を完了の形にし、提出時の HEAD の検査の結果を書く`（close-out。文書だけ）。

- `run_prepare.rs`: 入力と結果。既存 OffTickAnswers を使い、task と WU ごとに高々1本。入力が変わった答えは使わない。
- `dispatcher/run_context.rs`: SQLite から入力を導き、run_extras は用意済みの knowledge を受ける。
- `dispatcher/dispatch_run.rs`: lease 前に用意を求め、答え待ちは起動を見送る。
- `execution_coordination.rs`: 起動前の読みの表。開始 HEAD の型は読みの owner に移した。
- `offtick_answers.rs`: 未消費の完了を一度だけ pending と報告する。
- review-repair（#16 checkpoint / review）:
  - `checkpoint.rs`: `RepairFactsSite`（読む作業ツリーと branch。`of` は以前の `try_review_repair` と同じ選び方、`read` は `spawn_blocking` で `gather_repo_facts` を読み diff_stat を返す）。
  - `review.rs`: `ReviewOutcome::repair_diff_stat`、`may_need_repair`（修復できる種類で、不合格か `provider_failure`）、`settle`（材料の読みと、`spawn_review` から中身を変えずに移した snapshot の照合。読み → 照合の順を 1 か所で守る）、`SnapshotGuard`（照合の組の型名）。`ReviewOutcome` に `Default` を derive し、`review_task` の literal は `..Default::default()` で `target_stale`・`repair_diff_stat` を `None` にする。
  - `review_decision.rs`: `repairable_kind`（`review_repair_class` の種類の判定を共有）。
  - `dispatcher/review_spawn.rs`: `spawn_review` が `RepairFactsSite` を決め、非同期 task は `outcome.settle(…)` を呼ぶ。
  - `dispatcher/review_verdict.rs`: `try_review_repair` は `&ReviewOutcome` を受け、`repair_diff_stat` を使う。`gather_repo_facts` と `task_workspaces_for` の呼び出しを消した。
  - 巨大関数（`review_task`・`spawn_review`・`on_review_finished`。どれも閾値 200 行を既に超えている）の行を増やさないために、上の `settle`・`Default`・`&ReviewOutcome` の形にした。最初の形では check-health が 3 関数の行の増加（242・722・498 行）を worsened にした。
  - 既存の試験の変更は、`ReviewOutcome` の literal に `repair_diff_stat: None` を足したこと（`boundary_cases.rs`・`tests/review.rs`・`review_check_wins.rs`・`policy_review/tests.rs`・`policy_review/unknown_tests.rs`）と、`try_review_repair` を直接呼ぶ 2 件の引数の形（`policy_review/no_reviewer_tests.rs` は手元の `outcome` を渡す、`tree_decisions/needed_before_hold_writers.rs` は同じ verdict の `ReviewOutcome { verdicts, ..Default::default() }` を渡す）だけ。assert は変えていない。どちらも以前は材料の読みが git repo でない場所で `None` になっていた試験で、渡す材料は同じ `None`。
- phase-health（#16 check_item・target_base・checkpoint / integration）:
  - `health_review/check_item.rs`: `TargetSpec`（review target の DB だけの入力。`resolve` は `pre_review_sync::review_target`）、`PhaseHealth`（段の統合の tick の入力。`before_merge` が段の基点か merge の前の HEAD を start にした `HealthTarget` を返す）。`HealthTarget.target` は `Result<Option<TargetSpec>, String>` にし、`evaluate` が解決する。`health_review_target`（tick で `review_target_ref` の git）を `health_target_spec`（DB だけ）に置き換えた。`head_commit` は `changes::git`。
  - `health_review/target_base.rs`: `git` を `changes::git_with_env` の上限つき起動にし、呼び出しごとに上限を渡す。
  - `dispatcher/phase_integration.rs`: `start_integration` の merge の loop を free function `merge_phase` へ中身を変えずに移し、統合の spawn_blocking の先頭で `before_merge`、検査の後に不合格があれば `RepairFactsSite::read`。`schedule_integration_check_repair` は `run.repair_diff_stat` を使い、`task_workspaces_for`・`gather_repo_facts` の呼び出しを消した。`IntegrationRun`（`repair_diff_stat` を足した）を `dispatcher.rs` から移した。
  - `checkpoint.rs`: `RepairFactsSite::of_first_git_repo`。
  - 既存の試験の変更は `health_review/target_base_tests.rs` の入力の組み立てだけ（`health()` と段の統合の 2 か所。解決済みの target `refs/heads/<b>` を同じ ref に解決される `TargetSpec`〈親 branch `<b>`、git を読まない〉にする `spec()` を足し、段の統合は `phase_target(…)` の直後〈merge の前〉に `before_merge()` を呼ぶ）。評価と assert は変えていない。
- ADR tick-git-nfs-stall §28（作った時は §26。close-out で付け替えた）: #18・#9a の決定と再起動の扱い。付記「survey16」に #16 の 5 行の呼び出し元・決定（移し方 1〜7）・対象が進んだときの規則・再起動と handoff の扱い・試験の接頭辞。

## 後の 3 unit の実装前 brief

共通: git は `task_ops::changes` の上限つき起動。試験用の切替は `TestHooks::git_off_tick`（`git_wait_here(self)`）だけを使い、写しを増やさない。review の判定の条件・health の検査・捨てた判定の指摘の引き継ぎ・reviewer 未判定の扱いの既存の試験は変えない。高 risk の path class には当たらない見込み（`worker_finish.rs` は `worker-finish` class なので、design-policy unit が触れれば設計 review の対象）。

### review-repair（試験の接頭辞 `review_input_offtick_`）

1. 根本原因: `try_review_repair` が完了の tick で `gather_repo_facts`（resolve_default_branch・changes の git）を起こす。症状は review の完了処理で tick が返らないこと。
2. 責務 owner: review の非同期 task（`dispatcher/review_spawn.rs` の `review_task` の後）と `review.rs` の `ReviewOutcome`。`review_verdict.rs` は欄を使うだけ。
3. 既存の再利用先: `checkpoint::gather_repo_facts`（そのまま非同期 task で呼ぶ）、ADR-0118 の snapshot 照合（`target_stale`）、`GitGate`、`dispatcher/tests/run_prepare.rs` の止めた git の試験の形。
4. 選択肢: (a) 非同期 task で読み便に載せる（採用。表が増えず、照合で古い材料を捨てられる）。(b) `OffTickAnswers` で見送る（完了処理が `WorkerFinished`・quota・supervisor の後なので、完了を保留して送り直す入口が要る。不採用）。
5. 新しい状態・分岐・fallback・port: `ReviewOutcome` に材料の欄を 1 つ足す。不合格が無い判定では読まない（今も読まない）。fallback・切替は無し。
6. 撤去対象: `review_verdict.rs:598` の `gather_repo_facts` の呼び出し。
7. 不変条件: objective の diff_stat は今と同じ内容（照合を通った判定の head で読む）。試験 `review_input_offtick_tick_returns_while_facts_read_blocks`（止めた git の間も tick が返り、判定を適用せず、開けた後に今までと同じ repair WU）と `review_input_offtick_target_advance_discards_verdict_and_facts`・`review_input_offtick_head_advance_discards_verdict_and_facts`（待つ間に target か HEAD が進めば `target_stale` で判定と材料を捨て、repair を作らない。実装で 2 件に分けた）。直す前の code では前者が tick の待ちの assert で落ちる。

### phase-health（試験の接頭辞 `phase_input_offtick_`）

1. 根本原因: `start_integration` が `phase_health`（`head_commit` の rev-parse と `review_target_ref` の既定 branch の解決）を tick で起こす。`work_unit_health` も同じ `review_target_ref` を tick で起こす。`on_integration_finished` の repair の材料（`gather_repo_facts`）も tick。`target_base` の git は tick の外だが上限が無い。
2. 責務 owner: `health_review/check_item.rs`（`HealthTarget` の入力を DB だけの spec にし、解決を `evaluate` と統合の spawn_blocking へ）、`dispatcher/phase_integration.rs`（統合の非同期 task で HEAD の読みと失敗時の材料の読み。`IntegrationRun` の欄）、`health_review/target_base.rs`（上限つき起動）。
3. 既存の再利用先: `pre_review_sync::target_spec`（DB だけ）と `review_target`（git）、`changes::git`・`GIT_TIMEOUT`・`GIT_WRITE_TIMEOUT`、`checkpoint::gather_repo_facts`、`GitGate`。
4. 選択肢: (a) 既存の非同期 task の中で読む（採用。`HealthTarget` は非同期 task でしか使わない）。(b) `OffTickAnswers` で統合の開始を見送る（統合の開始は見送れるが、WU の検査の開始は完了処理の中なので送り直しが要る。不採用）。
5. 新しい状態・分岐・fallback・port: `HealthTarget` の target と start を未解決の spec で持つ（解決の結果の型は今の `Result<…, String>` のまま）。`IntegrationRun` に材料の欄を 1 つ足す。fallback・切替は無し。
6. 撤去対象: `check_item.rs:533` `head_commit` の tick からの呼び出し、`health_review_target` の tick での git、`phase_integration.rs:1171` の `gather_repo_facts`、`target_base.rs:34` の自前の `Command`。
7. 不変条件: 「merge の前の HEAD」は `integrate` の前に読む。health の base の決め方（ADR 2026-11-13-health-base-merged-target）と Unavailable → Error（合格にしない）は不変（`target_base_tests.rs`・`entry_tests.rs` を変えない）。試験 `phase_input_offtick_integration_starts_while_head_read_blocks`（止めた rev-parse の間も tick が返り、統合の結果は届かず、開けた後に今までと同じ health の base・head で検査する）、`phase_input_offtick_wu_checks_target_read_off_tick`、`phase_input_offtick_repair_facts_read_in_the_integration_task`（検査の失敗の後の diff_stat の読みが止まっても tick が返り、開けた後に今までと同じ repair WU の objective）、`phase_input_offtick_target_base_git_is_cut_off`（上限に達した merge-base は Error で合格にしない）。

### design-policy（試験の接頭辞 `policy_input_offtick_`）

1. 根本原因: planner の完了の tick（`design_brief_gate`）と設計 review の起動の tick（`design_review_hold` → `requested_policy`）が、base の検査器の取り出し（rev-parse・archive）・`--print-review-policy`・owner 地図の `git show`・既定 branch の解決を起こす。
2. 責務 owner: `health_review/design_gate.rs`（両方の入口）、`repair_finish.rs` の `RepairFinishRuns`（完了の送り直し。planner の方針の読みを job の種類として足す）、`health_review/input.rs` の `requested_policy`（非同期部分から呼ぶ形に）。
3. 既存の再利用先: §22 の `RepairFinishRuns`（`RunEnd` の段、`needs_wait`・送り直し・`holds_run`・`in_flight`）、`worker_profile::RunWorkspace::into_context`（run の非同期部分で方針を読む形）、`policy::base_review_policy`・`load_review_policy`、`GitGate`、`tick_git_stall_repair_finish` の試験の形。
4. 選択肢: planner の完了は (b) 送り直し（採用。計画が書く repo は完了の tick で plan の file から決まるので先読みできない。孤児の回収の `result.json` からの確定も同じ入口を通る）。設計 review の起動は (a) run の非同期部分で読む（採用。`worker_profile` と同じ場所。再起動では run ごと起こし直す）。
5. 新しい状態・分岐・fallback・port: `RepairFinishRuns` の job の種類（方針の読み）と答えの型を 1 つ足す。side review の run の入力（DB だけの値）の型を 1 つ足す。fallback・切替は無し。
6. 撤去対象: `design_gate.rs:139` `plan_review_policies` の tick での読み、`design_gate.rs:257` の `requested_policy` の tick での呼び出し、`repo_review_base` の tick での `review_target_ref`。
7. 不変条件: brief の要否・risk の判定・`DesignReviewRequested` の内容・`policy_sha256` の照合は不変（`design_gate`・`design_verdict`・`policy_review` の既存の試験を変えない）。試験 `policy_input_offtick_planner_finish_waits_for_the_policy_read`（止めた git の間も tick が返り、`WorkerFinished`・計画の採用・`DesignReviewRequested` を書かず、run は手元にあり、開けた後の tick が今までと同じ判定をする）と `policy_input_offtick_design_review_reads_policy_in_the_run`（起動の tick は git を起こさず、run の非同期部分が読んだ方針で `DesignReviewRequest` を組む。読めなければ policy 無し）。

## 検証

`run_prepare_repo_docs_wait_off_tick`・`run_prepare_start_head_wait_off_tick` は GitGate の停止の印を待つ。
守る条件は「待つ間に tick が返り、run を起こさず、解除後に元の内容で起動する」。既存試験は git を止めないので追加した。
変更前の HEAD に追加試験2件だけを載せた `cargo nextest run -p task-dispatch -E 'test(run_prepare_)'` は exit 100。2件とも `!tick_waited_for_git` の assert で失敗した（`run-prepare-before.log`）。編集内容は自動復元済み。
変更後の関係試験8件は exit 0（`run-prepare-tests.log`）。その後の健全性検査の指摘2件（巨大関数の増加・owner の method 数）は文脈の組み立てを run_context に、読みの表を ProcessTable に寄せて直した。KB 索引の更新は tick 側に保ち、並行書き込みを増やさない。最新の修正後の clippy（workspace・all-targets）と fmt は exit 0。最初の test-affected は健全性合格後、sandbox の host check slot への書き込み制限で exit 2。以後は権限つきで再実行した。

### 影響範囲試験で見つけた不備

権限つき test-affected の Rust 試験で、Git を使わない run にも追加の tick 待ちを入れたため routing の試験12件が失敗した（long_run_soak、tick_scale_baseline、script_compare_lane_rules、script_compare_route_priority）。Git の無い入力だけ同じ関数で即時に組み、既存試験は変えない。さらに owner の構造検査1件が、新しい `run_prepare` field をまだ期待しておらず失敗した。期待する field の一覧にその1件だけを足した。private・owner・循環の検査と、一覧との完全一致は維持する。再検査の doc.links が試験内の仮パスを参照として検出したため、fixture の文書名を既存文書と同じ README にした（試験の条件は不変）。修正版の `bash scripts/dev/test-affected.sh` は exit 0（`affected-submitted.log`）。nextest は4256件すべて合格、11件 skipped、632.216秒。doc test も合格、script bundle SKIP は0件。健全性検査は合格（新規・悪化0件）。最終同期後の `cargo clippy --workspace --all-targets -- -D warnings` は exit 0（`clippy-exit.log`）、`cargo fmt --all -- --check` も exit 0（`fmt-latest.log`）。

### 継続用の提出時点（#18・#9a）

最終同期後のコードで上記検査を実行した。検査後の変更はこの進捗の結果記録だけで、コードは同一。基準は `git merge-base HEAD main`。タスク全体の受け入れ条件は 3 unit の実装後に提出時の HEAD で必須検査を再実行する（close-out）。

- 条件0: `bash scripts/dev/test-affected.sh` — exit 0、4256件合格。
- 条件1: `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check` — いずれも exit 0。
- 条件2: 上の表に現在位置・tick・上限・扱いを記録。#16 は survey16 で確かめ、3 unit が移す。
- 条件3: #18・#9a の停止試験2件は変更前に失敗、変更後に合格。#16 の試験は 3 unit が足す（名前は上の brief）。
- 条件4: review 対象が進んだときの試験は review-repair unit（実装した名前は `review_input_offtick_target_advance_discards_verdict_and_facts`・`review_input_offtick_head_advance_discards_verdict_and_facts`）。既存の review 判定の条件は変更していない。
- 条件5: ADR §28（当時は §26）は #18・#9a の決定と、付記 survey16 に #16 の決定・再起動と handoff の扱い・対象が進んだときの規則を記録。
- `sh scripts/dev/progress-index.sh --check`、`git diff --check` — exit 0。
- 記録 commit 件名: `phase 1: run 入力の検査結果と残る review 材料を記録する`。

### review-repair（#16 checkpoint / review）

試験 `crates/task-dispatch/src/dispatcher/tests/review_input_offtick.rs`（3 件）。守る条件: (1) 修復の材料の git が止まっている間も tick は返り、判定を適用しない（reviewing のまま、repair WU・`review_repair` の遷移・`ReviewVerdict` が無い）。開けた後の tick は今までと同じ repair WU を作る（objective の `## git diff --stat` が `gather_repo_facts` の今の値 `1 files changed, 1 insertions(+), 1 deletions(-)` と一致、attempts 不変）。(2) 止まっている間に target の `main`（`..._target_advance_...`）か task の branch の head（`..._head_advance_...`）が進むと、判定と材料を使わず `ReviewTargetAdvanced` に format の不合格の指摘を残し、attempts を使わず reviewing のまま。やり直した review が読み直し、repair WU は 1 つだけで、objective の diff_stat は今の作業ツリーの値。既存の review の修復の試験は git repo でない作業場所で材料が空になり git を止めないので、(1) を検出できない。stale の試験は reviewer run を止めて対象を進め、修復の材料の読みを通らないので、(2) を検出できない。止める git は `git diff --numstat --no-renames <分岐点>`（修復の材料の読みだけに当たる型）。

- 直す前の再現: 変更前の code（review-repair の commit の親の `crates/task-dispatch` の 12 file）に新しい試験 file と `tests/mod.rs` の登録だけを載せ、`cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(review_input_offtick_)'` は exit 100。3 件とも `review_input_offtick.rs:124` の `the tick waited for the review repair facts git`（判定の適用の tick が材料の git を待った）で落ちた（`artifacts/review-repair-before.log`）。再現の後に `git checkout HEAD -- crates/task-dispatch` で戻し、作業ツリーは clean。`settle` にまとめた後（commit 件名 `review-repair fix: 巨大関数の行を増やさないよう、…`）の試験 file で同じ再現をやり直し、同じく exit 100・3 件とも同じ assert で落ちた（log は上書き）。
- 直した後: 同じ command は 3 件 pass（exit 0）。関係する既存の試験 `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(review_input_offtick_) | test(/dispatcher::tests::review::/) | test(reviewer_not_judged) | test(stale_review_findings) | test(review_check_wins) | test(policy_review) | test(boundary_case) | test(needed_before_hold) | test(cex_review) | test(target_sync) | test(health_limits_review) | test(review_decision) | test(/checkpoint::/) | test(/review::tests/) | test(review_item)'` は 265 件 pass・exit 0（`settle` にまとめた後に再実行、`artifacts/review-repair-tests.log`）。`stale_review_findings`・`reviewer_not_judged` の試験は変えていない。
- この unit では main を取り込んでいない（取り込みは close-out）。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"`: verdict=pass、new=0・worsened=0（`artifacts/review-repair-health.log`）。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/test-affected.sh --list` の対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。
- `bash scripts/dev/test-affected.sh`（commit 件名 `review-repair record: 健全性・clippy・fmt の結果を進捗に書く` の HEAD で実行。その後の差分はこの進捗の記録だけ）: exit 0。nextest 4269 件 pass・11 件 skipped（707 s）、repo-health は verdict=pass・new=0・worsened=0、全体 2399 s（`artifacts/review-repair-affected.log`）。

### phase-health（#16 check_item・target_base・checkpoint / integration）

試験 `crates/task-dispatch/src/dispatcher/tests/phase_input_offtick.rs`（3 件）。守る条件: (1) 統合の開始で review target の解決の git（`symbolic-ref --quiet --short refs/remotes/origin/HEAD`）が止まっている間も tick は返り、統合の結果は届かない（統合 WU は running、task は Running、`PhaseIntegrated`・`RepairScheduled`・repair WU が無い）。開けた後は今までと同じ health の証跡（Pass、base = 段の最初の unit の `base_commit`、head = `PhaseIntegrated.head`。`health_enforce_phase_integration_records_evidence` と同じ値）で統合を終える。(2) 統合後の health の不合格の修復の材料の git（`diff --numstat --no-renames <分岐点>`）が止まっている間も tick は返り、repair WU を作らない。開けた後は今までと同じ repair WU（objective の `## git diff --stat` が `2 files changed, 2 insertions(+), 0 deletions(-)`、`RepairScheduled` の class `health:deps.violation` が 1 件）を作り、修復の後に統合を終える。(3) 材料を待つ間に統合の HEAD が進んだ（作業ツリーに c.txt の commit）ら、objective の diff_stat は読んだ時点の HEAD の値（`3 files changed, 3 insertions(+), 0 deletions(-)`）で、検査の時点の値（2 files）を使わない。gate は `before_integration_start` の hook で入れる（葉の WU の git は止めない）。既存の段の統合の health の試験と `target_base_tests.rs` は git を止めないので、tick が git を待っても通る。

- 直す前の再現: 修正の commit の親の 6 file（`checkpoint.rs`・`dispatcher.rs`・`phase_integration.rs`・`check_item.rs`・`target_base.rs`・`target_base_tests.rs`）を `git checkout HEAD~1 -- …` で戻し、新しい試験 file と `tests/mod.rs` の登録だけを載せた。`cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(phase_input_offtick_)'` は exit 100。3 件とも `phase_input_offtick.rs:70` の `the tick waited for …`（統合の開始の tick が target の解決を、統合の完了の tick が修復の材料を待った）で落ちた（`artifacts/phase-health-before.log`）。再現の後に `git checkout HEAD -- crates/task-dispatch` で戻した。
- 直した後: 同じ command は 3 件 pass（exit 0、2.7 s）。関係する既存の試験 `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(phase_input_offtick_) | test(health_base_) | test(/health_review::check_item/) | test(health_enforce) | test(health_limits) | test(integration_check) | test(/dispatcher::tests::work_units::/) | test(stage_reopen) | test(stalled_replan) | test(tree_branches) | test(integration_ready_race) | test(drain_hand_off) | test(review_input_offtick_) | test(/checkpoint::/) | test(target_sync) | test(scope_checks)'` は 244 件 pass・exit 0（`artifacts/phase-health-related.log`）。`target_base_tests.rs`（health_base_ の 9 件）・`health_enforce`・`health_limits_integration` の assert は変えていない。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"`: 最初の形は dispatcher.rs の本体の行（2035 > 許容 2032）で exit 1。`IntegrationRun` を `phase_integration.rs` へ移した後は verdict=pass、new=0・worsened=0、exit 0（`artifacts/phase-health-health.log`）。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（`artifacts/phase-health-clippy.log`）。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/test-affected.sh`（commit 件名 `phase-health record: 決定・試験の結果・直す前の再現を ADR と進捗に書く` の HEAD で実行。その後の差分はこの進捗の記録だけ）: 対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。exit 0。nextest 4272 件 pass・11 件 skipped（811 s）、repo-health は verdict=pass・new=0・worsened=0、script bundle SKIP 0 件、全体 1252 s（`artifacts/phase-health-affected.log`）。
- この unit では main を取り込んでいない（取り込みは close-out）。

### design-policy（#16 policy の tick の 2 行）

brief の見直し（実装の前）: survey16 の brief（上の「design-policy」節）のとおりに進め、次の 3 点を足した。(a) `RepairFinishRuns` に足す仕事は読みの閉包にした（repair_finish から health_review::policy を使うと、既存の循環 dispatcher ↔ health_review::policy に repair_finish が入り deps.cycle が fail になる）。(b) 読む repo は作業場所の全 repo にした（計画の file の検証は run を手元から外した後にあり、入口では計画の repo が決まらない。判定は計画の repo の分だけを使うので同じ）。(c) side review の文脈の閉包は共通の起動口の引数の型だけを変え、設計 review だけの分岐を共通口に足さない（親の途中評価は組み済みの文脈を返す閉包を渡す）。新しい状態は `FinishJob::Policies` と答えの型（`PlanPolicies`）だけで、fallback・切替は無い。撤去したのは `design_gate.rs` の `plan_review_policies` の tick での読みと `design_review_hold` の tick での `requested_policy`・`review_target_ref` の呼び出し。

変えた行（commit 件名 `design-policy: planner の完了の review 方針を…`・`design-policy fix: dispatcher の module の本体の行を増やさないよう…`）:
- `repair_finish.rs`: `FinishJob`（`Repair`・`Policies`）・`FinishFacts`・`PlanPolicies`・`take_policies` を足し、`start` は `impl Into<FinishJob>` を受ける。log に `kind` を足した（close-out で main の §27 と合わせた形は下の「close-out」）。
- `dispatcher/worker_finish.rs`（高 risk の class worker-finish）: `on_worker_finished` の入口で、repair の WU の run は `repair_wait`、計画の無い task の run は `planner_policy_wait` が仕事を返し、同じ送り直しで返る。`repair_wait` の戻りの型を `FinishJob` にした。planner の振り分けは `started_as_planner`（`planner_flow.rs` に移した同じ判定）を使う。
- `health_review/design_gate.rs`（高 risk の class review-gate）: `planner_policy_wait` を足し、`design_brief_gate` は答えを取り出して `plan_review_policies` に渡す。`design_review_hold` は base（DB だけ）を集めて閉包を作る。`start_side_review`・`run_side_reviewer` は文脈の閉包を受け、adapter の前に spawn_blocking で組む。
- `health_review/policy.rs`: `PolicyBase`（`resolve`・`read`）と `Dispatcher::repo_review_base`（DB と作業場所だけ）を design_gate.rs から移した。
- `review/parent_evaluation.rs`: 組み済みの文脈を閉包で渡す。試験 `dispatch_project_row_missing.rs` の 2 か所も同じ（assert は変えない）。`health_review_design_gate.rs` の `OWNER_ROW` を `pub(super)` にした（新しい試験が同じ値を比べる）。

試験 `crates/task-dispatch/src/dispatcher/tests/policy_input_offtick.rs`（4 件）。守る条件: (1) planner の完了の方針の読み（`rev-parse --verify --quiet refs/heads/main^{commit}` を planner の run の後に止める）の間も tick は返り、planner の `WorkerFinished`・`ExecutionPlanned`・`DesignReviewRequested`・brief の不備の再試行を書かず、planner は 1 回だけ起き、run は手元にある（`in_flight` > 0）。開けた後の tick は今までと同じ `DesignReviewRequested`（risk high、理由 `path_class:store:<path>`・`declared:new_state`、`policy_sha256` = stub の sha）を書く（`..._planner_finish_waits_for_the_policy_read`）。(2) 設計 review の起動の owner 地図の読み（`show refs/heads/main:OWNERS.md`）の間も tick は返り、reviewer の adapter に設計 review の文脈が渡らず `DesignReviewed` も無い。開けた後の reviewer は今までと同じ方針の sha と owner 地図の行を受ける（`..._design_review_reads_policy_in_the_run`）。(3) planner の読みの間に `main` が `[review]` 節の無い版へ進むと、判定は進んだ版の方針で決まり（設計 review を求めず採用へ進む）、待つ前の版の方針を使わない（`..._planner_target_advance_uses_the_new_policy`）。(4) 設計 review の起動の読みの間に `main` が別の sha の方針の版へ進むと、reviewer に方針も owner 地図の行も渡さない（`..._design_review_target_advance_drops_the_old_policy`）。既存の設計 review の試験（`health_review_design_gate.rs`・`health_review_design_verdict.rs`）は速い local の git を使い git を止めない。task の repo の参照を持たない作業場所なので target は worktree の base の commit に固定され、`main` が進む場合を通らない。

- 直す前の再現: 修正の commit の親の 6 file（`repair_finish.rs`・`worker_finish.rs`・`planner_flow.rs`・`design_gate.rs`・`parent_evaluation.rs`・`dispatch_project_row_missing.rs`）を `git checkout <親> -- …` で戻し、新しい試験 file・`tests/mod.rs` の登録・`OWNER_ROW` の公開だけを載せた。`cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(policy_input_offtick_)'` は exit 100。4 件とも `policy_input_offtick.rs:142` の `the tick waited for the review policy git`（完了か起動の tick が方針の git を待った）で落ちた（`artifacts/design-policy-before.log`）。再現の後に `git checkout HEAD -- crates/task-dispatch` で戻した。
- 直した後: 同じ command は 4 件 pass（exit 0）。関係する既存の試験 `cargo nextest run -p task-dispatch --lib -E 'test(policy_input_offtick_) | test(health_review) | test(design) | test(side_review) | test(side_run) | test(parent_evaluation) | test(parent_checkpoint) | test(repair_finish) | test(tick_git_stall) | test(planner) | test(planning) | test(project_row_missing) | test(review_policy) | test(worker_profile) | test(policy) | test(input_offtick) | test(plan_)'` は 352 件 pass・exit 0（policy.rs へ移した後に再実行、`artifacts/design-policy-tests.log`）。設計 review・brief の判定・review 方針の既存の試験の assert は変えていない。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"`: 最初の形は dispatcher の module の本体の行（31550 > 基準 31504）で exit 1。`PolicyBase`・`repo_review_base` を policy.rs へ移した後は verdict=pass、new=0・worsened=0、exit 0（`artifacts/design-policy-health.log`）。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（`artifacts/design-policy-clippy.log`。最初の形は collapsible_if 1 件で落ち、直した）。`cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/test-affected.sh`（commit 件名 `design-policy record: 決定・変えた行・…` の HEAD で実行。その後の差分はこの進捗の記録だけ）: 対象は celeris・celeris-campaign・celerisctl・llm-proxy・task-dispatch。exit 0。nextest 4276 件 pass・11 件 skipped（731 s）、repo-health は verdict=pass・new=0・worsened=0、script bundle SKIP 0 件、全体 3485 s（host の検査の枠の待ちを含む。`artifacts/design-policy-affected.log`）。
- この unit では main を取り込んでいない（取り込みは close-out）。

### survey16 の提出時点

code は変えていない（この unit の差分は `agent-docs/` だけ）。`sh scripts/dev/progress-index.sh --check`・`git diff --check` は exit 0。`git rebase main` は衝突なし。

### close-out（main の取り込みと提出時の HEAD の検査）

取り込み: `git rebase main`（21 commit）。衝突と解き方（どれも main の側の変更を残した）:
- ADR tick-git-nfs-stall: main が §26（eval-prep-mark）と §27（repair-rollback-offtick）を先に使っていた。main の file をそのまま取り、この task の節（`run-input-offtick` から末尾まで）を §28 にして末尾に足した。既存の節の本文は変えていない（`git diff main HEAD -- agent-docs/adr/2026-12-13-tick-git-nfs-stall.md` の削除行は 0）。code の注釈・試験の doc・`docs/architecture-map.md`・この進捗の「§26 付記 …」「§26」（この task の節を指すもの）を §28 に揃えた。main の §26・§27 を指す注釈は変えていない。
- `execution_coordination.rs` の構造検査の doc: main の文（`awaiting_human` を `review_holds` に広げた D4）を残し、この task の `run_prepare` を足した。件数（main の「31 件」）は field の一覧と既に合っていなかったので数を書かず、一覧と完全に一致することを書いた。一覧そのものは main の一覧に `run_prepare` を 1 件足しただけ。
- `repair_finish.rs`・`dispatcher/worker_finish.rs`: main の §27（巻き戻し待ちの印 `mark_pending`・巻き戻しの worker `start_rollback`・`restarted`）と、この task の付記 design-policy（`FinishJob::Policies`）が同じ表 `RepairFinishRuns` を変えていた。§27 の起動口 `launch` を 1 つのまま使い、答えの型を `FinishFacts`（作業ツリーの事実か巻き戻しの結果 / repo ごとの方針）にした。入口は、印を見る `needs_wait`（統合の repair の WU の run）と印の無い仕事の `needs_read`（planner の方針。`needs_wait` の残りも通る）に分けた。planner の `planner_policy_wait` は `needs_read` を呼ぶ。決定は ADR §28 付記 close-out。
- clippy: main の §27 で `RepairFacts` に checkpoint が入り、`FinishFacts` が `large_enum_variant` で落ちた。作業ツリーの事実を `Box` に入れた（commit 件名 `close-out fix: …`）。

検査（提出時の HEAD で実行。基準は `git merge-base HEAD main`）:
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0（`artifacts/close-out-clippy.log`）。
- `cargo fmt --all -- --check`: exit 0。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"`: verdict=pass、new=0・worsened=0、exit 0（`artifacts/close-out-health.log`）。
- 関係する試験 `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(input_offtick) | test(run_prepare) | test(repair_finish) | test(tick_git_stall) | test(structure_guard) | test(health_review) | test(design) | test(planner) | test(reviewer_backoff) | test(reviewer_not_judged) | test(stale_review_findings) | test(review_check_wins) | test(target_sync) | test(eval_trial) | test(health_base_) | test(health_enforce) | test(health_limits) | test(integration_check) | test(offtick_answers) | test(needed_before_hold) | test(parent_evaluation)'`: 448 件のうち 447 件 pass、1 件 fail（exit 100、`artifacts/close-out-tests.log`）。落ちたのは main から入った `eval_trial_dispatch::prep_handoff::eval_trial_waits_for_another_instance_preparing_the_same_trial`（`git pid in the mark`）。この試験は止めた git が gate に着いた（`blocked`）直後に印を読むが、用意の worker は git を起こした後に `git_reporting_pid` の callback で pid を印に書くので、その間に読むと pid が無い（試験の待ちの競合。この task の変更は eval の用意の経路に触れていない）。`--stress-count 15 -E 'test(prep_handoff)'` は 15 回とも pass。この task の試験（`review_input_offtick_` 3・`phase_input_offtick_` 3・`policy_input_offtick_` 4・`run_prepare_` 2）と §27 の `tick_git_stall_repair_finish` の試験は全て pass。
- `bash scripts/dev/test-affected.sh`・`sh scripts/dev/progress-index.sh --check`・`git diff --check`: 下の「提出時の HEAD の検査」。

## 受け入れ条件と証拠（task 全体。提出時の HEAD。基準は git merge-base HEAD main）

- 条件 0・1（test-affected・clippy・fmt）: 下の「提出時の HEAD の検査」。
- 条件 2（表）: 上の「対象の表」に #16 の 6 行（policy を tick の外の呼び出し・planner の完了・設計 review の起動に分けた）・#18・#9a の位置・tick 上か・上限・扱いがある。全ての行で「移した」か「残した理由」を書いた。
- 条件 3（止まった git の試験。直す前に落ちる）: #18・#9a は `run_prepare_repo_docs_wait_off_tick`・`run_prepare_start_head_wait_off_tick`（直す前 exit 100）。#16 checkpoint / review は `review_input_offtick_*` 3 件、check_item・checkpoint / integration は `phase_input_offtick_*` 3 件、policy の tick の 2 行は `policy_input_offtick_*` 4 件（どれも直す前 exit 100）。target_base（元から tick の外）と policy の tick の外の呼び出しは移していないので、tick の試験は無い。どの試験も `GitGate` の止まった印で待ち、実時間の sleep に頼らない。
- 条件 4（対象が進んだとき）: `review_input_offtick_target_advance_discards_verdict_and_facts`・`review_input_offtick_head_advance_discards_verdict_and_facts`（判定と材料を捨て `ReviewTargetAdvanced`）、`phase_input_offtick_*`（読んだ時点の HEAD の材料）、`policy_input_offtick_planner_target_advance_uses_the_new_policy`・`policy_input_offtick_design_review_target_advance_drops_the_old_policy`。review の判定の条件・health の検査・捨てた判定の指摘の引き継ぎ（`stale_review_findings`）・reviewer 未判定（`reviewer_not_judged`）の既存の試験の assert は変えていない（変えた既存の試験は literal の欄の追加と入力の組み立てだけ。上の各 unit の節）。
- 条件 5（ADR と進捗）: ADR tick-git-nfs-stall §28 と付記に決定・再起動と handoff の扱いがある。この進捗に変えた行・試験の結果・本番への移行・未解決事項・提出時の HEAD の検査がある。

## 提出時の HEAD の検査（基準は git merge-base HEAD main）

- `bash scripts/dev/test-affected.sh`（WorkUnit の基準 `$CELERIS_WU_BASE` は取り込みの前の base なので、対象は main の側の変更の crate まで広がった: 14 crate・web・ts-verify・runner-tmp・test-affected-list・selfdeploy の試験）: exit 0。nextest 9369 件 pass・35 件 skipped（953 s。上の「close-out」で 1 回落ちた `prep_handoff` の試験もこの run では pass）、doc test は合格、script bundle SKIP 0 件、web の static・typecheck・unit は合格、repo-health は verdict=pass・new=0・worsened=0、全体 2210 s（`artifacts/close-out-affected.log`）。commit 件名 `close-out record: 進捗を完了の形にし、提出時の HEAD の検査の結果を書く` の HEAD で実行した。その後の差分はこの行の記録だけ。
- `cargo clippy --workspace --all-targets -- -D warnings`・`cargo fmt --all -- --check`: exit 0（上の「close-out」。code はその後変えていない）。
- `bash scripts/dev/check-health.sh --base "$(git merge-base HEAD main)"`: verdict=pass、new=0・worsened=0。
- `sh scripts/dev/progress-index.sh --check`: ok（exit 0）。`git diff --check`: exit 0。
- `git merge-base --is-ancestor main HEAD`: exit 0（提出の直前に main は進んでいない）。

## 本番への移行

設定・DB migration は無い。昇格は人が行う。昇格後は run の開始前に `started off the tick`（what=run-input）、停止中は `off-tick git still running` が出ること、同時刻の heartbeat が進むことをログの読み取りで確認する。run が始まったら従来の文書索引と write-set の開始 SHA が記録されることを確認する。本番で停止を注入しない。#16 の review の修復の材料（review-repair）は新しいログを足さない。昇格後に review の不合格から修復が起きたら、task 詳細の repair WU の objective に `## git diff --stat` の行が今までどおりあることを読むだけで確かめる。phase-health も新しいログを足さない。昇格後に段の統合が走ったら、task 詳細の統合の検査の `IntegrationCheckFinished` の health の証跡（base・head）が今までどおりあること、統合後の検査の不合格から修復が起きたら repair WU の objective に `## git diff --stat` の行があることを読むだけで確かめる。design-policy は完了の送り直しの log に `kind=planner-policy` が付く。昇格後に高 risk の class の path を書く計画が出たら、task 詳細の `DesignReviewRequested`（risk・理由・`policy_sha256`）と設計 review の run の文脈の方針・owner 地図の行が今までどおりあること、planner の完了の時刻のログに `kind=planner-policy` の `started off the tick` があることを読むだけで確かめる。close-out の取り込みで、完了の送り直しの log の `kind` に `integration-repair-rollback`（main の §27 の巻き戻しの worker）が加わった。昇格後に統合の repair の打ち切りが起きたら、`integration repair finish read started off the tick` の行の `kind` を読むだけで確かめる。

## 未解決事項

- phase-health の未試験の 2 点: merge の前の HEAD の読み（段の基点が無い段だけで走る）を止める試験と、target_base の打ち切りの試験は足していない（前者は段の基点の無い段を作る試験の土台が無い。後者は本番の上限 30 s を実時間で待つことになる）。
- 本番の repos 行の `default_branch` の設定状況は未確認（設定されていれば `review_target_ref` は git を起こさない）。
- main から入った試験 `eval_trial_waits_for_another_instance_preparing_the_same_trial` が負荷の下で 1 回落ちた（上の「close-out」。この task の変更とは関係しない）。

## 提案

- `phase_integration.rs:1753` `phase_diff_stat`（`finish_phase_integration` :1651 → `build_phase_report`。tick、上限なしの `git diff --stat`）は #16 の表に無い行。段の統合の (g) の task で同じ原則で扱う。
- `eval_trial_dispatch::prep_handoff::eval_trial_waits_for_another_instance_preparing_the_same_trial` は、gate に着いた後に印の `git.pid` が書かれるまで待つ（出来事待ち）形に直す。直さないと release gate と各 task の test-affected が、負荷の下でまれに落ちる。eval-prep-mark の owner の task で扱う。
