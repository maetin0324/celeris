---
task: 01M94RJWH9PB5WQJCKZ2NXWCDQ
unit: pilot-align
status: done
completed: 2026-12-06
---
# WU pilot-align: long_horizon の Pilot・bench・shadow の試験を新しい契約に合わせる

ADR [2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の D1・D5・D6 に、ts-decider の
記録で落ちた残りの 7 件（`long_horizon_pilot` の 4 件・`review_check::pilot_review_check_failed_check_blocks_root_and_achievement`・
`long_horizon_shadow_c01_stale_event`・`long_horizon_shadow_c06_auth_wait`）を合わせた。段 core の鎖の末尾なので、検査は main からの
全差分（`CELERIS_WU_BASE=` で基準を `git merge-base HEAD main`）で行った。検査は提出時の HEAD で実行した。

## 実装前 brief

1. 根本原因: (a) Pilot の台本の root は grader の判定を持たず、Roadmap の無い案件（依頼文の block）だったので、新しい TS は次の
   Outcome の root を起票せず、到達も人が記録できなかった（D5・D6 のとおり）。(b) 加えて、`pc/reach-record`（key
   `reach_record:<o>:<sha16>`）で blocked になった案件は、人が Roadmap に到達を記録しても再開しなかった。Rust の再開の判定
   `dispatcher/project_resume.rs` の `decide` は問いの key の許可・却下・`attempts_exhausted` の根拠・依頼文の変更しか解消と数えず、
   ADR D4 の表の「`no_grader`・`reach_record`: 人が到達を記録すれば下の規則へ」を Rust 側で実装していなかった（effects の範囲の不具合）。
   (c) shadow の C01・C06 で旧い TS が出した効果は `mark_milestone` 1 件だけで（D6 で撤去）、`suppressed > 0` の期待が成り立たない。
2. 責務 owner: (a)(c) は試験の harness（`long_horizon_pilot.rs`・`long_horizon_shadow.rs`）。(b) は blocked の再開の判定
   `task_dispatch::dispatcher::project_resume::decide`。
3. 既存の再利用先: 到達の記録は人の API の handler と同じ `task_ops::roadmap::check_status` → `record_status_tx` ＋ human_epoch の前進。
   Roadmap の承認は `roadmap_propose_tx`・`roadmap_decide_tx`。grader の結果の形は task-core の `pp::GOAL_GRADER_RESULT_SCHEMA`・
   `pp::GOAL_GRADER_DIR`・`pp::goal_grader_result_outcome`・`pp::GRADER_REACHED`。人の記録の読みは snapshot の
   `recorded_outcome_ids`（`task_ops::project_snapshot::recorded_outcome_times` の 1 か所。D1）。再開の判定の snapshot と人の記録は、
   既存の到達の読み口 `task_ops::project_controller_view::reach`（D6。controller の画面と親の途中評価が読むもの）から取る。
   `project_resume.rs` が自分で組み立てていた snapshot（`outcome_evidence` の `SnapshotContext`）は消した。
4. 選択肢: 試験は (i) `pc/no-grader` で止まる形を期待する、(ii) Pilot に grader の判定を置き人が記録してから進む、のうち
   objective の指定どおり (ii)。(i) では 3 日の進捗・再起動・予算の再開の不変条件を確かめられなくなる。(b) は (α) 試験が問いに
   答える（authority の grant）、(β) Rust の再開の判定に「人の到達の記録」を足す、のうち (β)。(α) では人が Roadmap に記録した後も
   受信箱で同じ問いに答えないと controller が止まったままで、D4 の表と違う。
5. 新しい状態・分岐・fallback・port: 再開の理由 `outcome_recorded`（既存の `BlockCause::Question` の解消の 1 つ。`attempts_exhausted`
   の解消と同じ関数 `outcome_resolved` で判定する。表・列・event・phase・migration は足していない）。
6. 撤去対象: `project_resume.rs` の `ATTEMPTS_EXHAUSTED_PREFIX`・`outcome_evidence`（snapshot の 2 つ目の組み立て）。試験の中の
   Roadmap の無い案件での到達の期待を、Roadmap の案件での人の記録に置き換えた。
7. 不変条件: 到達は人の記録の後だけ、grader の判定が reached の root ごとに人への記録の要求は 1 回、人の記録の後に依存の Outcome の
   root が 1 件だけ起票される、shadow は効果 0。試験は下の表。

## 変えた code

- `crates/task-dispatch/src/dispatcher/tests/long_horizon_pilot.rs`（Pilot の helper。e2e-a・e2e-b も使う）
  - `approve_roadmap(dropped)`: 依頼文の block の Outcome（`pp::parse_outcomes`。`checks` も写す）を Roadmap の版として提案・承認し
    human_epoch を上げる（API の `post_decide` と同じ tx）。`dropped` の Outcome はその版で取り下げる。
  - `grade(root, run, outcome, result)`: root の成果物 dir の `artifacts/goal-grader/<o>/result.json`（schema
    `pp::GOAL_GRADER_RESULT_SCHEMA`、name は `pp::GOAL_GRADER_DIR` から作り `pp::goal_grader_result_outcome` で往復を確かめる）を書き、
    同じ run id の `ReviewCommandChecked`（goal_grader の暗黙の条件。番号は acceptance の後）と `ArtifactProduced`（sha256 は本文の値）を足す。
  - `deliver(root, outcome)`: final review の run に reviewer の合格（`ReviewVerdict`）と grader の判定 reached を置き done にする。
  - `record_reach(outcome, root)`: 人の到達の記録（handler と同じ `check_status` → `record_status_tx` ＋ human_epoch、同じ tx）と wake 1 件。
  - `reach_record_asks()`: 判断の規則 `pc/reach-record` の数。`workspace_roots()`: 一時 dir の下の成果物 dir の基準（dispatcher の
    `config.workspace_roots` にも入れる。今までは `/nonexistent` で、snapshot が成果物を読めなかった）。
  - `escalations()`: 止まった原因の問いの受信箱の項目の数（raw の `escalations`）。到達の記録を求めた問い（feed の key
    `project_controller:escalate:<project>:reach_record:…`）は Outcome ごとの通常の手順なので数えず、`reach_record_feeds()`
    （受信箱の項目）と `reach_record_asks()`（判断の行）で別に数える。
- `crates/task-dispatch/src/dispatcher/project_resume.rs`: `BlockCause::Question` の key を `question_outcome` で読み、Outcome を名指す
  key なら `outcome_resolved` が到達の読み口 `task_ops::project_controller_view::reach` の snapshot と人の記録で解消を判定する。
  `reach_record:<o>:…`・`no_grader:<o>:…` は人の記録に `o` があれば再開（理由 `outcome_recorded`）、`attempts_exhausted:<o>` は
  今までどおり `o` を I3 で満たす root があれば再開（理由 `outcome_evidence`）。module の doc の表に同じ行を足した。

## 変えた試験と理由（規約 10）

| 試験 | 守る不変条件（変えた後） | 理由 |
|---|---|---|
| `long_horizon_pilot_three_days_progress_launches_next_roots` | 3 日で root が 1 件ずつ起票され（起票の時刻 0・20・44 時間は変わらない）、grader が reached の root ごとに `pc/reach-record` が 1 回、人の記録の前は次の root も達成も無い、全 Outcome の人の記録の後に achieved。止まった原因の問いは 0 件（`escalations` 0 のまま）、記録の要求は判断の行・受信箱とも 3 件 | 台本の root に grader の判定が無く、Roadmap も無かったので、新しい TS は次の root を起票しなかった（D5・D6） |
| `long_horizon_pilot_restart_and_clock_jump_keep_one_root` | 再起動と 24 時間の時計の飛びの後も起票は増えない。再起動の後の最初の評価は o1 の記録の要求（root は 1 件のまま）、人の記録の後に o2 の root が 1 件、記録の要求は Outcome ごとに 1 回（再起動をまたいで 2 回） | 同上 |
| `long_horizon_pilot_cost_cap_stops_until_human_resets` | 危険な超過で止まり（`pc/guard/budget`、問い 1 件、記録の要求 0 件）、日が変わっても人が mode を置き直すまで止まる。再開の後は o1 の記録の要求 → 人の記録 → o2 の root → 人の記録で achieved。最後に止まった原因の問いは予算の 1 件だけ、記録の要求は
判断の行・受信箱とも 2 件 | 同上。予算の止まりが記録の要求より先に掛かることも確かめる |
| `long_horizon_pilot_cancel_and_rewind` | 人が o2 の root を取り消し Roadmap の版で o2 を取り下げると o2 の root は作られず achieved。o2 を戻しても取り消した root は作り直さず問いは 1 件だけ増える（blocked）。人が自分で作った root（grader なし、`root_delivers`）を根拠に人が記録すると achieved。案件の取り消しの後は起票しない | 依頼文の巻き戻しは承認済みの Roadmap があると読まれない（A5）ので、巻き戻しを Roadmap の版（`dropped`）で表した。問いの数は記録の要求が加わったので差分で確かめる |
| `review_check::pilot_review_check_failed_check_blocks_root_and_achievement` | 検査の不合格は reviewer の合格に勝ち、試行を使い切るまで done にも達成にもならない（変えていない）。対照の root は同じ review の run（`run-ok`）の grader の判定 reached の後も、人の記録の前は達成しない（`pc/reach-record` 1 回）、記録の後に achieved | 同上。Roadmap に Outcome の `checks` を写し、検査が root に付くことは変わらない |
| `long_horizon_shadow_c01_stale_event`・`long_horizon_shadow_c06_auth_wait` | 効果 0（daemon の root・controller の問い・CoS 入力・効果のある判断が 0）と台本の一致は全課題で変えない。C01・C06 は TS の判断の規則の集合が raw で確かめた集合と一致し、抑えた効果は 0 件。ほかの 8 課題は今までどおり抑えた効果が 1 件以上 | 下の「shadow の raw」。旧い TS がこの 2 課題で出した効果は `mark_milestone` 1 件だけで D6 で撤去した。期待は推定でなく raw の規則の集合で書いた |

足した試験: `project_resume::tests::goal_loop_reach_question_outcome_reads_only_outcome_keys`（Outcome を名指す key だけから Outcome と
解ける条件を引く: `reach_record`・`no_grader` は人の記録、`attempts_exhausted` は I3 の root。`grader_not_reached`・`r1_stall` と
Outcome の id の無い key は対象にしない）。`attempts_exhausted` の再開は既存の `project_recovery` の試験が本物の tick で確かめる。再開そのものは上の Pilot の 4 件が本物の tick で
確かめる: 直す前は `three_days` が人の記録の後も `pc/reach-record` のまま止まり（規則の列は `pc/outcome-open`、`pc/root-in-flight` ×15、
`pc/reach-record` で終わり、次の root 0 件）、既存の試験（effects の `project_achievement` は嘘の TS が wait だけを返す・celeris の
`project_controller_e2e` は blocked の再開の経路を通らない）ではこの抜けを検出できなかった。

shadow の試験は raw（`LONG_HORIZON_BENCH_RAW_DIR`）を検査の前に書くようにした（落ちた時に判断の規則を読めるように。中身は変えていない）。

## shadow の raw（新しい TS で確かめた）

- base の記録 `agent-docs/progress/2026-11-27-strategy-v1/shadow-bench/raw/shadow/`: C01 は `pc/root-in-flight` 2・`pc/milestone-reached`
  （`mark_milestone`、suppressed）1・`pc/achieved` 1。C06 は `pc/root-in-flight` 121・`pc/human-wait` 3・`pc/milestone-reached`（suppressed）1・
  `pc/milestone-already-recorded` 1。
- この unit の HEAD（run の成果物 `raw-keep/shadow/C01.json`・`C06.json`）: C01 は `pc/root-in-flight` 49（全部 continue・effect none）。
  C06 は `pc/root-in-flight` 121・`pc/human-wait` 3（effect none）。台本の root o1:1 は done だが grader の判定が無いので
  `pc/reach-record` は出ず、strategy root が進行中なので規則 7（`pc/root-in-flight`）が規則 9a（`pc/no-grader`）より先に当たる。
  controller は到達を記録しないので、旧い TS の `pc/achieved` も出ない（D6）。

## raw の期待（`scripts/dev/test-long-horizon-pilot.sh`。変えていない）

- script の期待は変えていない。raw の `escalations` は止まった原因の問いの数なので、cost cap の `escalations == 1`（予算の止まりの
  問い 1 件）と same failure の `escalations == 1` は新しい契約でも同じ意味で成り立つ。記録の要求の数は raw の `reach_record_asks`
  に書き、Rust の試験が値を確かめる（script は読まない）。
- 2 回目の run で script を実行した（下の結果）。仮想時刻の段（dispatch 7・api 3・review_check 2 と raw の検査）は通った。
  その後の stub の LLM pilot の段は `scripts/dev/long-horizon-pilot/driver.py` の `PATCH /api/v1/projects/<id>`
  `{"auto_integrate": true}` が HTTP 422（project の `auto_integrate` は ADR 2026-11-14-repo-auto-integrate で撤去済み）で落ちる。
  この unit の変更と関係の無い既存の不具合で、test-affected はこの script を走らせない（未解決に書いた）。

## 前回の run の check の不合格と直し方（2 回目の run）

- 範囲の check: 前回は `scripts/dev/test-long-horizon-pilot.sh`（計画の範囲の外）の期待を書き換えていた。script を base に戻し、
  raw の `escalations` を「止まった原因の問い」に限った（上の「raw の期待」）。到達の記録の要求を数える欄は別にあるので、検出は弱めていない。
- repo-health の `size.responsibility-growth`（module `crates/task-dispatch/src/dispatcher` の本体の行が base の 32163 から 32188 に増えた）:
  前回は `project_resume.rs` に snapshot の組み立ての関数（`resume_snapshot`）と key の読みを足していた。再開の判定を既存の到達の
  読み口 `task_ops::project_controller_view::reach` に寄せ、`attempts_exhausted` と到達の記録の問いを 1 つの関数 `outcome_resolved` で
  判定するようにした。2 回目の run の `repo_health.py --base $CELERIS_WU_BASE` で 32160（base 32163 以下）、verdict pass。

## 結果（提出時の HEAD で実行）

- `cargo nextest run -p task-dispatch --lib --no-fail-fast -E 'test(/long_horizon|project_resume|project_recovery|attempts_exhausted|goal_loop|project_achievement/)'`
  （`CELERIS_SCRIPT_BUNDLE_DIR`＝control-ts の `buildBundle`、`CELERIS_SCRIPT_REQUIRE_BUNDLE=1`）→ 121 passed・0 failed
  （pilot 7・review_check 2・shadow 10・bench を含む）。
- `bash scripts/dev/test-long-horizon-pilot.sh --out <run の成果物 raw2>`（base の script）→ dispatch 7 passed・api 3 passed・
  review_check 2 passed・`virtual raw ok (7 scenarios, 7 gate rows)`。続く stub の LLM pilot の段で exit 1（上の既存の HTTP 422）。
- `python3 scripts/dev/repo-health/repo_health.py --repo scripts/dev --base $CELERIS_WU_BASE --head worktree --policy-version 1`
  → verdict pass（fail_grade 0、dispatcher の module の本体の行 32160、base 32163）。
- 範囲の check（計画の command をそのまま実行）→ 範囲の外の path 0 件。
- `CELERIS_WU_BASE= bash scripts/dev/test-affected.sh`（基準 `git merge-base HEAD main`）→ exit 0（2 回目の run、所要 859 秒）。nextest 8999 passed・
  35 skipped、script bundle SKIP 0 件、web の typecheck と unit（vitest 777 passed）、control-ts の unit（166 passed）、
  test-ts-verify 20 passed、repo-health verdict pass（new 0・worsened 0）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- 範囲（`sh "$CELERIS_WU_SCOPE_PATHS"`）→ `project_resume.rs`・`long_horizon_pilot.rs`・`long_horizon_pilot_review.rs`・
  `long_horizon_shadow.rs` とこの記録。`git diff --stat $(git merge-base HEAD main) HEAD --
  crates/task-core/migrations/ scripts/dev/goal-loop-eval/` → 0 行。

## 未解決

- grader-review の branch（統合の枝には入っている）は `review/goal_grader.rs` に `RESULT_SCHEMA`（`celeris.goal-grader-result/1`）と
  `grader_artifact_name` を自分で定義し、task-core の `pp::GOAL_GRADER_RESULT_SCHEMA`・`pp::GOAL_GRADER_DIR` と二重になる（この unit の
  作業ツリーには grader-review の変更が無い）。integrate-core か closeout で task-core の定数に寄せる（担当: integrate-core の後の unit）。
- Pilot の `record_reach` は effects の `project_achievement.rs` の `Case::human_record` と同じ owner の関数（`check_status`・
  `record_status_tx`）を呼ぶ試験の glue で、harness が別なので共有していない。
- TS の規則 7（`pc/root-in-flight`）が規則 9a（`pc/no-grader`）より先に当たるので、別の root（strategy root など）が進行中の間は grader の
  無い done の root について人に聞かない（shadow の C01・C06）。ADR D5 は順序を書いていない。e2e-b の checkpoint の経路で確かめる。
- `scripts/dev/test-long-horizon-pilot.sh` の stub の LLM pilot の段が落ちる（`long-horizon-pilot/driver.py` が撤去済みの project の
  `auto_integrate` を PATCH して HTTP 422）。この unit の前からある不具合で、test-affected は走らせない。直すなら driver.py で repo の
  `PATCH /api/v1/repos/{id}` に替える（担当: closeout で起票を判断）。
- script は記録の要求の数（raw の `reach_record_asks`）を読まない。script に足すなら計画の範囲に `scripts/dev/test-long-horizon-pilot.sh`
  を入れた unit で行う。
