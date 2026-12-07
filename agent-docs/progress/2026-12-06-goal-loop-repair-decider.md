---
title: goal-loop repair-decider（controller の決定器の契約の修復: failed の root、規則 7 と 9a の順、SnapshotDecision.outcome_id の撤去）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider（決定器の契約の修復）

完了日: 2026-12-06

## 結論
- 子 8（01M94RJWH9PB5WQJCKZ2NXWCDQ）の進捗 [2026-12-06-goal-loop-impl](2026-12-06-goal-loop-impl.md) の『未解決』と『提案』のうち、
  決定器の契約の 3 件を直した。
  1. failed の root（retry を使い切った worker の run の失敗を含む）で controller が来ない retry を `pc/infra-wait` で待ち、受信箱が 0 件に
     なる件: 待ちの分岐を撤去し、取消と同じ `root_failed:<root>` の問い（規則 `pc/root-ended`）に進めた。
  2. 規則 7（`pc/root-in-flight`）が規則 9a（`pc/no-grader`）より先に当たる順: 今の順を契約として ADR の付記に書き、試験で固定した。
  3. 常に `None` の `SnapshotDecision.outcome_id`: task-core の型・Rust の構築・TS の型・fixture から撤去した。
- 決定は [ADR 2026-12-06-goal-loop-controller-holder の付記「決定器の契約の修復」](../adr/2026-12-06-goal-loop-controller-holder.md)
  の R1・R2・R3。新しい状態・phase の値・event の種類・表・列・migration・config の欄・flag・互換分岐は足していない。
  `failure_class` の導出（`crates/task-ops/src/project_snapshot.rs`）、評価器の prompt と rubric の合格線、本番 config は変えていない。
- 子 8 の進捗と親の進捗は書き換えていない。子 8 の未解決の解消の照合は親の closeout がする。

## WorkUnit の記録
段 core の鎖 adr → ts-decider → snapshot-shape → effects-e2e と、段 close の closeout（この file）。詳細は WU ごとの記録にある。
- [adr.md](2026-12-06-goal-loop-repair-decider/adr.md): ADR の付記 R1〜R3 と、ADR 2026-11-04-project-controller の末尾の付記 1 行。
- [ts-decider.md](2026-12-06-goal-loop-repair-decider/ts-decider.md): TS の決定器の R1・R2 と TS の試験 2 件。
- [snapshot-shape.md](2026-12-06-goal-loop-repair-decider/snapshot-shape.md): R3 の撤去と、Rust の s7 の試験の期待値の置き換え。
- [effects-e2e.md](2026-12-06-goal-loop-repair-decider/effects-e2e.md): Rust の効果の単体 2 件と E2E 1 件。raw は
  [raw/effects-e2e/](2026-12-06-goal-loop-repair-decider/raw/effects-e2e/e2e.jsonl)。
- [repair-1.md](2026-12-06-goal-loop-repair-decider/repair-1.md): final review の不合格（付記の試験の名前・置き場所・経緯・構築の数が
  実装と食い違う）を受けて、ADR の付記を実装に合わせて直した。
- [repair-2.md](2026-12-06-goal-loop-repair-decider/repair-2.md): final review の不合格（`root_failed` の問いの再開の条件に、効かない
  「root の reopen」が入っていた）を受けて、TS の文・TS の試験・ADR の付記 R1 から reopen を消した。raw は
  [raw/repair-2/](2026-12-06-goal-loop-repair-decider/raw/repair-2/e2e.jsonl)。

## commit（件名。基準は `git merge-base HEAD main`）
- goal-loop repair-decider adr: ADR の付記で failed の root を root_failed の問いへ、規則 7 と 9a の順、SnapshotDecision.outcome_id の撤去を決める
- goal-loop repair-decider adr: WU の記録に提出時の HEAD の検査の結果を書く
- goal-loop repair-decider ts-decider: failed の root を root_failed の問いへ進め、規則 7 と 9a の順を試験で固定する
- goal-loop repair-decider ts-decider: WU の記録に消した試験の理由・mutation の確認・申し送りを書く
- goal-loop repair-decider snapshot-shape: SnapshotDecision.outcome_id を型・構築・TS の型・fixture から撤去し、s7_infra の期待値を root_failed の問いに置き換える
- goal-loop repair-decider snapshot-shape: WU の記録に消した箇所・置き換えた試験・検査の結果を書く
- goal-loop repair-decider effects-e2e: failed の root の root_failed の問いを Rust の効果の単体と worker の run の失敗の E2E で確かめる
- goal-loop repair-decider effects-e2e: WU の記録に試験・観測・検査の結果を書く
- goal-loop repair-decider effects-e2e: WU の記録に check の再実行の結果と Playwright の browser の修復を書く
- goal-loop repair-decider effects-e2e: WU の記録に提出時の HEAD の check の再実行を書く
- integrate wu/effects-e2e (phase core)
- この file の commit（goal-loop repair-decider closeout: …）
- goal-loop repair-decider repair-1: ADR の付記の試験の名前・置き場所・s7 の置き換えの経緯・構築の数を実装に合わせる
- goal-loop repair-decider repair-1: WU の記録に提出時の HEAD の検査の結果を書く
- goal-loop repair-decider repair-2: root_failed の問いの再開の条件から root の reopen を消す
- goal-loop repair-decider repair-2: WU の記録に提出時の HEAD の検査の結果を書く
- `git merge-base HEAD main` からの log には、親の branch から来た「goal-loop 親 sync-main: …」2 件と「integrate wu/sync-main (phase sync)」も
  入る。これらは親の unit sync-main の commit で、この task の変更ではない。

## 受け入れ条件ごとの証拠

### 条件 0: ADR の付記に failed の root の扱いと規則 7・9a の順が書かれ、実装と試験がそれに一致する
- 付記の節:
  - R1「failed の root は取消と同じ `root_failed:<root>` の問いに進める（`pc/infra-wait` の撤去）」: 根拠（`Failed` は retry を使い切った後か
    自動 retry の無い終端で、dispatcher は再試行しない。`crates/task-core/src/transition.rs` の行）、決定、却下した案（`failure_class` に
    `retries_exhausted` を足す案、待ちに上限時間を足す案）、撤去、試験名。
  - R2「規則 7（`pc/root-in-flight`）は規則 9 の全分岐より先に当たる」: 決定、帰結、理由（1 tick に 1 つの問い、I15）、却下した案（9a だけを
    7 より前に置く）、試験名。
  - R3「`SnapshotDecision.outcome_id` を撤去する」: 事実、決定、理由、試験（新しい試験は足さず、既存の fixture の一致試験と grep で確かめる）。
  - 「この付記で変える他の文書」: ADR 2026-11-04-project-controller の末尾に、A2 の表の `s7_infra`（`wait`）を置き換える付記を 1 行足した。
- 実装と試験（TS）:
  - `control-ts/src/domains/project_controller.ts`: 規則 9 の `failure_class === "infra"` の待ちの分岐と `POLICY.infraBackoffSecs` を消した。
    review 不合格の controller の root 以外の failed の root は `root_failed:<root>` の `escalateOnce`（`pc/root-ended`）に進む。summary に
    root id・状態・分類・試行の数・再開の条件を書く。規則 7 の注釈に R2 の順を書いた（code の順は変えていない）。
  - TS `goal_loop_failed_root_asks_root_failed_once`: `failure_class` `infra` の failed の root で escalate を 1 回、聞いた後の tick は
    `pc/root-ended/waiting`、答えの後は次の試行の root か `pc/attempts-exhausted`。待ちの分岐を一時的に戻す mutation で、54 件のうちこの試験
    だけが落ちた（ts-decider.md）。
  - TS `goal_loop_root_in_flight_precedes_no_grader`: o1 の root が grader の行の無い done・合格・取り込み済み、o2 の root が running で
    `continue`（`pc/root-in-flight`）。o2 の root が取り込み済みになると `pc/no-grader`（key `no_grader:o1:R1`）。規則 7 を 9a より後にする
    mutation で、この試験だけが落ちた（ts-decider.md）。
- 実装と試験（Rust）:
  - Rust の効果の単体（接頭辞 `goal_loop_effects_`、`crates/task-dispatch/src/dispatcher/tests/goal_loop_effects.rs`）:
    `goal_loop_effects_root_failed_question_opens_one_row_then_next_attempt`（本物の遷移で failed にした root は `failure_class` `infra`、
    問いは受信箱の行 1 件と blocked、答えの後に次の試行の root を 1 本）と
    `goal_loop_effects_root_failed_same_key_again_adds_no_row`（mode を置き直して同じ key が来ても受信箱の 2 件目と root を作らない）。
  - `crates/celeris/tests/project_controller_e2e.rs` の `project_controller_core_s7_infra_failure_waits`: 期待値を `wait`（1800 秒）から
    `escalate`（`pc/root-ended`、`root_failed:<root>`）1 回と、続く `pc/root-ended/waiting` に置き換えた（snapshot-shape.md）。
- 実行したコマンドと出力の要点（各 WU の提出時の HEAD で実行。WU の記録に全文）:
  - `corepack pnpm@12.6.0 -C control-ts typecheck` と `... test`: exit 0、vitest 6 file・167 件 pass（ts-decider.md・snapshot-shape.md）。
  - `cargo nextest run -p task-dispatch --lib -E 'test(/goal_loop_effects_/)'`: exit 0、5 件 pass（effects-e2e.md）。
  - `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test project_controller_e2e`: exit 0、13 件 pass、SKIP 0（snapshot-shape.md）。
  - `cargo nextest run -p celeris-script --test script_host_runner`: exit 0、13 件 pass。fixture `infra_failed_never_launches`（allowed は
    wait・escalate・replan）は escalate で通る。
  - 撤去の grep（この closeout の HEAD で実行）: `grep -c 'infra-wait\|infraBackoffSecs' control-ts/src/domains/project_controller.ts` → 0。

### 条件 1: worker の run の失敗で failed になった root を含む goal-loop の E2E が通る（Outcome は open、受信箱に理由と再開条件の行が 1 件、重複 0）
- E2E `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open`（`crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_worker_fail.rs`、
  `goal_loop_impl_e2e.rs` から `#[path]` の `mod worker_fail;` で読む）:
  - root を本物の worker の run の失敗の経路（`acquire_lease` の `Trigger::Dispatch` → `on_worker_finished` に worker の `error`・retryable）で
    3 run 失敗させ、`max_retries` 2 を使い切って failed（理由 `worker_error`、snapshot の `failure_class` `infra`）にする。
  - 24 時間の仮想時刻と再起動 2 回の後、`pc/infra-wait` 0 回、`root_failed:<root>` の escalate 1 回、受信箱の行 1 件、`pc/achieved` 0、
    Roadmap の reached 0。人が答えると次の試行の root を 1 本起票した。
- 実行したコマンド: `bash scripts/dev/goal-loop-impl/run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-repair-decider/raw/effects-e2e goal_loop_impl_e2e_`
  → exit 0、`run-e2e: 14 passed, 7 traces checked`（e2e-a 7 件・e2e-b 7 件、bundle の SKIP 0、trace 7 件は `negative.py check-trace` が
  `goal_met=true`、`patterns.py judge` の違反 0/6）。
- raw（[e2e.jsonl](2026-12-06-goal-loop-repair-decider/raw/effects-e2e/e2e.jsonl) のこの試験の行）:
  - `worker_runs` 3、`root_attempts` 3、`root_end_reason` `worker_error`、`failure_class` `infra`。
  - 答える前の規則は `pc/outcome-open`・`pc/root-ended` の 2 件（`pc/infra-wait` 0 件）。`escalate_keys` は `root_failed:<root>` の 1 件。
  - `inbox` 1 件・`inbox_all` 1 件。要約は「途中目標 c08 の root <id> が failed で終わった（分類 infra、試行 1/2）。Outcome c08 は未達のまま。
    再開の条件: 人がこの問いに答える（許可・却下。答えの後、…）。…」（effects-e2e の raw の文には「か、人が root <id> を reopen する」が
    続いていた。repair-2 で消し、`run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-repair-decider/raw/repair-2 'goal_loop_impl_e2e_a_|goal_loop_impl_e2e_b_'`
    を再実行した: exit 0、14 passed、7 traces checked。[raw/repair-2/e2e.jsonl](2026-12-06-goal-loop-repair-decider/raw/repair-2/e2e.jsonl) の
    この試験と `goal_loop_impl_e2e_b_root_cancelled_keeps_outcome_open` の受信箱の行は各 1 件、文に reopen 無し、dup_* は全部 0）。
  - `duplicates`: dup_root_keys・dup_escalate_keys・dup_inbox・dup_cos_inputs・controller_roadmap_reached が全部 0。`roadmap_reached_human` 0。
  - 答えの後の規則: `pc/resume/question` → `pc/root-ended/answered` → `pc/root-in-flight`（48 時間）。root 2 本。`llm_calls` 0。
- 元の不具合の再現（mutation）: `project_controller.ts` を ts-decider の前の版に一時的に戻すと、この試験は
  `["pc/outcome-open", "pc/infra-wait", "pc/infra-wait", …]` で落ちた（effects-e2e.md）。
- 既存の試験で検出できなかった理由: 既存の e2e-b の failed の root は review 不合格（`review_failed`）、e2e-a・e2e-b の取消は `cancelled` で、
  `failure_class` `infra` の failed の root を作らない。

### 条件 2: repo の検査が通る
- 下の「検査（提出時の HEAD で実行）」。

## 撤去したもの
- `pc/infra-wait`（TS の規則 9 の `failure_class === "infra"` の `wait` の分岐）と `POLICY.infraBackoffSecs`
  （`control-ts/src/domains/project_controller.ts`）。unit ts-decider。
- TS の試験 `waits with backoff after an infrastructure failure`（`control-ts/src/domains/project_controller.test.ts`）。
  - 消した理由: 契約の廃止。付記 R1 で failed の root の基盤の失敗の待ちを廃止した。failed は retry を使い切った後か自動 retry の無い終端で、
    dispatcher は再試行しないので、待つ retry は来ない。
  - 代わりの試験: `goal_loop_failed_root_asks_root_failed_once` が同じ snapshot（`failure_class` `infra` の failed の controller の root）で
    新しい契約を確かめる。
- Rust の試験 `project_controller_core_s7_infra_failure_waits` の旧い期待値（`wait`・`next_wake_after_secs` 1800）。試験は消さず、期待値を
  `root_failed` の escalate に置き換えた。名前は raw を読む `scripts/dev/test-project-controller-e2e.sh` が引くので据え置いた（snapshot-shape.md）。
- `SnapshotDecision.outcome_id`: task-core の型（`crates/task-core/src/project_proposal.rs` の欄と doc comment）、Rust の構築 8 か所
  （`project_decider_ts.rs` 2 か所、`project_proposal_fixture.rs` の helper、`goal_loop_effects.rs` の helper、`parent_checkpoint_{regression,pivot_chain,shadow}.rs`、
  `project_controller_e2e.rs`）、TS の型（`project_controller.ts`）と試験の helper（`project_controller.test.ts`）、fixture
  （`control-ts/fixtures/project_controller/invariants.jsonl` の decision 2 件の `"outcome_id":null`）。unit snapshot-shape。
  - 消した試験: 無し。既存の `script_fixtures_project_controller_match_committed_fixture`（15 件 pass）が Rust の構築と fixture の一致を確かめる。
  - DB の列・migration は変えていない（`project_controller_decisions` に `outcome_id` の列は無い）。`deny_unknown_fields` は残し、欄を持つ旧い
    入力は読み込みで落ちる。`Outcome`・`SnapshotGrader`・grader の結果の `outcome_id`（別の型の欄）は残した。
  - 確かめた grep: `rg -n 'outcome_id: None' crates` → 0 件。

## 検査（提出時の HEAD で実行。基準は `git merge-base HEAD main`、全差分は `CELERIS_WU_BASE=`）
closeout の run が、この file の最初の commit（「goal-loop repair-decider closeout: task の進捗に受け入れ条件ごとの証拠・撤去・未解決を書く」）の
HEAD で 2026-12-06 20:15〜20:34 UTC に実行した。その後の commit はこの節の結果を書く文書の変更だけ。
- `CELERIS_WU_BASE= bash scripts/dev/test-affected.sh`: exit 0（約 17 分）。要点:
  - repo-health: `mode=full`、verdict=pass、new 0・worsened 0（doc.links・adr.numbers・progress.index・human-text・source-size・
    policy.changed・deps.cycle を含む全項目が pass）。
  - web: typecheck 通過、unit 108 file・777 件 pass。
  - control-ts: typecheck 通過、test 6 file・167 件 pass。`test-ts-verify.sh` 20 passed, 0 failed。
  - cargo: `cargo nextest run` 9026 件 pass・35 skipped（325 binary）。`cargo test --doc` 通過。script bundle の SKIP 0 件。
  - 出力の末尾の `rm: cannot remove '/local/celeris/data/scratch/tr-1001/.trash-…/own-eval': Permission denied` は scratch の掃除の
    警告で、exit code に影響しない。
- `cargo clippy --workspace -- -D warnings`: exit 0。warning は vendor の `deno_core` の deprecated（`set_linger`）1 件だけ。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check`: exit 0。
- test-affected の build に出る warning `time::format_description::parse` の deprecated（`goal_loop_impl_e2e.rs:1121`）は main に既にある行で、
  この task の差分ではない。

## 未解決
- 未確認（effects-e2e の未解決）: 人が答えずに controller の mode を置き直した後に `root_failed:<root>` に答えたとき、答えが TS に届くか。
  `reblock_guard` は `guard_` の問いだけを blocked に戻し、再開の段（`project_resume::resume_one`）は blocked の案件だけを見る。本物の TS は
  置き直しの後に同じ問いを出さずに待つ（`escalateOnce`）ので、答えの行（kind `resume`）が書かれない可能性がある。担当: 親の取りまとめ（CoS）が
  起票を判断する。
- host の Playwright の browser（effects-e2e の未解決）: build 1243 を `.links` で参照するのは effects-e2e の WU の worktree だけ。worktree が
  消えた後に別の `playwright install` が走ると 1243 が消え、web の unit 試験と release gate の段 `web-e2e-chromium` が落ちる。担当: host を管理する人。
- 子 8 の進捗の『未解決』の 3 件（infra の failed root の待ち、規則 7 と 9a の順、`SnapshotDecision.outcome_id`）はこの task で直した。子 8 の
  進捗は書き換えていない。解消の照合は親の closeout がする。

## 提案
- Rust の s7 の試験の名前（`project_controller_core_s7_infra_failure_waits`）を挙動（問いを出して答えを待つ）に合わせて変えるなら、
  `scripts/dev/test-project-controller-e2e.sh` の 110 行の名前と同じ変更で変える。
- 上の未確認の経路（mode の置き直し → 答え）を本物の TS bundle の E2E で確かめる task を、親の取りまとめ（CoS）が起票するか判断する。
