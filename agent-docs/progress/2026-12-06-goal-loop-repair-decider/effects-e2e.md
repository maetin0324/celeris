---
title: goal-loop repair-decider effects-e2e（Rust の効果の単体と、worker の run の失敗で failed の root の E2E）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider effects-e2e（WorkUnit effects-e2e）

完了日: 2026-12-06

## 結論
- [ADR 2026-12-06-goal-loop-controller-holder の付記「決定器の契約の修復」](../../adr/2026-12-06-goal-loop-controller-holder.md) の R1 を、
  Rust の効果の単体 2 件と E2E 1 件で確かめた。どれも通る。
- E2E `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open` は、root を本物の worker の run の失敗の経路（`acquire_lease` の
  `Trigger::Dispatch` → `on_worker_finished` に worker の `error`・retryable）で 3 run 失敗させ、`max_retries` 2 を使い切って failed
  （理由 `worker_error`、snapshot の `failure_class` `infra`）にする。24 時間の仮想時刻と再起動 2 回の後、`pc/infra-wait` は 0 回、
  `root_failed:<root>` の escalate は 1 回、受信箱の行は 1 件（root・理由・再開条件）、重複 0、`pc/achieved` と Roadmap の reached は 0
  （Outcome は open）。人が答えると次の試行の root を 1 本起票した。
- Rust の効果に不具合は見つからなかった。production の code は変えていない（`failure_class` の導出も変えていない）。

## 実装前 brief
1. 根本原因: failed の root（retry を使い切った worker の失敗）で TS の決定器が来ない retry を `pc/infra-wait` で待ち、受信箱が 0 件になった。
   TS の分岐は unit ts-decider が消した。この unit は、Rust の効果と本物の tick の経路でその契約が守られることを確かめる。
2. 責務 owner: 決定は `control-ts/src/domains/project_controller.ts`、効果は `crates/task-dispatch/src/dispatcher/project_wake.rs`
   （`open_escalation`・`effect_in_place`）、再開は `project_resume.rs`、`failure_class` は `task-ops/src/project_snapshot.rs`。
3. 既存の再利用先: 効果の単体は `project_cos` の `Case`・`FakeTs`・`proposal` と `authority_ledger` の `human_grant`・`project_scope`、
   E2E は `Pilot`（`long_horizon_pilot.rs`）と e2e-b の `TraceLog`・`exp_b_group`・`assert_outcome_held`・`answer_and_watch`・`record_b`。
4. 選択肢: (i) worker の失敗を `set_status` で直接 failed にする（目的が禁じる）、(ii) dispatcher の full tick で FakeAdapter を走らせる
   （Pilot の並列度 0 と CoS 起動の設定を変える必要がある）、(iii) `acquire_lease` と `on_worker_finished` を呼ぶ。(iii) を採った。
   run の結果の解決（`run_settlement::settle`）と遷移（`WorkerError` の retry と failed）は本番と同じ code を通る。
5. 新しい状態・分岐・fallback・port: 無し。
6. 撤去対象: 無し（TS の待ちの分岐は unit ts-decider、旧い期待値は unit snapshot-shape が撤去した）。
7. 不変条件: 下の「足した試験」。

## 変更
- `crates/task-dispatch/src/dispatcher/tests/goal_loop_effects.rs`: 効果の単体 2 件と、TS の代わりの決定器 `root_failed_decider`・
  受信箱の行の読み出し `escalate_rows`・共通の準備 `failed_root_asked`。
- `crates/task-dispatch/src/dispatcher/tests/goal_loop_impl_e2e_worker_fail.rs`（新規、176 行）: E2E 1 件と `Pilot` の helper 2 件
  （`fail_by_worker_runs`・`snapshot_root`）。`goal_loop_impl_e2e.rs` は 1747 行で size の上限（2000 行）に近いので、同じ `#[path]` の
  仕組みで別 file にし、`goal_loop_impl_e2e.rs` には `mod worker_fail;` の 4 行だけを足した。
- `crates/task-dispatch/src/dispatcher/tests/authority_ledger.rs`: `human_grant`・`project_scope` を `pub(super)` にした（4 個目の許可の
  helper を書かずに再利用するため）。
- raw: `raw/effects-e2e/`（`run-e2e.sh` の raw_dir）。

## 足した試験（守る不変条件と、既存の試験で検出できない理由）
- `goal_loop_effects_root_failed_question_opens_one_row_then_next_attempt`（TS bundle を使わない）:
  - 不変条件: 本物の遷移（`acquire_lease` と `WorkerError{retryable:false}`）で failed の root は snapshot の `failure_class` が `infra`。
    決定器の `root_failed:<root>` は受信箱の行 1 件（source key `project_controller:escalate:<project>:<key>`、要約に root・failed・infra・
    key・再開の文）で phase を blocked にする。答える前の wake では決定器を呼ばず 2 件目を作らない。人が答えると再開の段が答えを kind
    `resume`・root_key = key で snapshot の履歴に載せ、次の試行の root（`pc/root-ended/answered`）を 1 本起票し、受信箱は 1 件のまま。
- `goal_loop_effects_root_failed_same_key_again_adds_no_row`:
  - 不変条件: 人が答えずに mode を置き直すと決定器は同じ key をもう一度出す。効果は記録済みの問いを見て `applied` にし（`effect_in_place`）、
    受信箱の 2 件目も root も作らない。
- 2 件が要る理由: blocked の間は wake で決定器を呼ばない（`reconcile_not_needed` と再開の段）。同じ key の 2 回目の提案は blocked を解いた
  後にしか起きないので、答えの経路（blocked のまま答える）と冪等の経路（mode の置き直し）を分けた。
- 既存の試験で検出できない理由: 既存の `goal_loop_effects_` は replan の key・no_progress の key・撤去した `mark_milestone` だけを見る。
  TS の `goal_loop_failed_root_asks_root_failed_once` は決定器の単体で、Rust の効果・受信箱・再開の段を通らない。
- `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open`（本物の TS bundle）:
  - 不変条件: 上の「結論」の 2 つ目の項目。加えて、retry の間（root が ready に戻っている間）は controller が問いを出さない。
  - 既存の試験で検出できない理由: `goal_loop_impl_e2e_b_root_failed_keeps_outcome_open` は review の不合格（`review_failed`）、
    `goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on` と `…_b_root_cancelled_…` は取消（`cancelled`）で、
    `failure_class` `infra` の failed の root を作らない。
  - 確かめ方（mutation）: `control-ts/src/domains/project_controller.ts` を unit ts-decider の前の版（commit「goal-loop repair-decider adr:
    WU の記録に提出時の HEAD の検査の結果を書く」の版）に一時的に戻して `run-e2e.sh` で走らせると、この試験は
    `["pc/outcome-open", "pc/infra-wait", "pc/infra-wait", …]` で落ちた（元の不具合の再現）。戻した後の `git status` で control-ts は差分 0。

## 観測（raw: `raw/effects-e2e/`、`bash scripts/dev/goal-loop-impl/run-e2e.sh <raw_dir> goal_loop_impl_e2e_`）
- nextest: 14 件 pass（e2e-a 7 件、e2e-b 7 件）。bundle の SKIP 0。trace 7 件はどれも `negative.py check-trace` が `goal_met=true`、
  `patterns.py judge` の違反 0/6。
- `e2e.jsonl` の `goal_loop_impl_e2e_b_root_run_failed_keeps_outcome_open` の行:
  - `worker_runs` 3、`root_attempts` 3、`root_end_reason` `worker_error`、`failure_class` `infra`。
  - 答える前の規則: `pc/outcome-open`、`pc/root-ended` の 2 件だけ（`pc/infra-wait` 0 件）。`escalate_keys` は `root_failed:<root>` の 1 件。
  - `inbox` 1 件、`inbox_all` 1 件。要約は「途中目標 c08 の root <id> が failed で終わった（分類 infra、試行 1/2）。Outcome c08 は未達のまま。
    再開の条件: 人がこの問いに答える（…）か、人が root <id> を reopen する。controller の phase は blocked です。人が問いに答える（許可・却下）
    か controller の mode を置き直すまで判断しません。問いの key: root_failed:<id>」。
  - `duplicates`: dup_root_keys・dup_escalate_keys・dup_inbox・dup_cos_inputs・controller_roadmap_reached が全部 0、roots 2。
    `roadmap_reached_human` 0、規則に `pc/achieved` 無し。
  - 答えの後の規則: `pc/resume/question` → `pc/root-ended/answered` → `pc/root-in-flight`（48 時間）。root は 2 本。`llm_calls` 0。

## 受け入れ条件ごとの証拠（提出時の HEAD で実行）
- 条件 0（E2E が本物の TS bundle で通り、受信箱 1 件・重複 0・Outcome open を raw で確かめた）:
  `bash scripts/dev/goal-loop-impl/run-e2e.sh agent-docs/progress/2026-12-06-goal-loop-repair-decider/raw/effects-e2e goal_loop_impl_e2e_`:
  exit 0、`run-e2e: 14 passed, 7 traces checked`。raw の値は上の「観測」。
- 条件 1（`goal_loop_effects_` が通る）: `cargo nextest run -p task-dispatch --lib -E 'test(/goal_loop_effects_/)'`: exit 0、5 件 pass。
- 条件 2（既存の e2e-a・e2e-b が全部通る）: 条件 0 の同じ run で 14 件 pass（既存 13 件と新しい 1 件）。
- 条件 3（全差分の test-affected・clippy・fmt）: 下の「検査」。check の 1 行（`CELERIS_WU_BASE= bash scripts/dev/test-affected.sh && cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`）が exit 0。

## 検査（提出時の HEAD で実行。全差分は `CELERIS_WU_BASE=`、基準は `git merge-base HEAD main`）
- check の 1 行 `CELERIS_WU_BASE= bash scripts/dev/test-affected.sh && cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`:
  exit 0。attempt 2 で 2 回実行した（18:44〜18:59 UTC と、この記録の commit の後の 19:00〜19:13 UTC）。2 回とも下の数で同じ。要点:
  - repo-health: verdict=pass、new 0・worsened 0。
  - web: typecheck 通過、unit 108 file・777 件 pass。
  - control-ts: typecheck 通過、test 6 file・167 件 pass。`test-ts-verify.sh` 20 passed, 0 failed。
  - cargo: 対象 14 crate で `cargo nextest run` 9026 件 pass・35 skipped、`cargo test --doc` 通過、script bundle の SKIP 0 件。
  - clippy・fmt: 通過。warning は `goal_loop_impl_e2e.rs` の `time::format_description::parse` の deprecated の 1 件（main に既にある行で、
    この unit の差分ではない）。
- 前回（attempt 1）の check の不合格: web の unit 試験の 5 file（`artifact-preview`・`confirm-dialog`・`drawer`・`gallery`・
  `task-integration`）が `browserType.launch: Executable doesn't exist at ~/.cache/ms-playwright/chromium_headless_shell-1243/…` で落ちた。
  host の `~/.cache/ms-playwright/` が 2026-12-06 17:29（host 時刻）に build 1248 だけに置き換わっていた（`.links` に残っていたのは
  `/tmp/opencode/lib/patchright` の 1 件だけ）。web の `@playwright/test` 1.63.0 は build 1243 が要る。この unit の差分は Rust の試験と
  raw だけで、web に触れていない。
- 環境の修復: [docs/ops/selfdeploy.md](../../../docs/ops/selfdeploy.md) の手順（`pnpm -C web exec playwright install chromium`）に
  従い、この worktree の `web/node_modules/.bin/playwright install chromium chromium-headless-shell` で build 1243
  （Chrome 153.0.8010.12）を `~/.cache/ms-playwright/` に入れ直した（exit 0）。build 1248 は消していない。repo の file は変えていない。
- 範囲: `sh "$CELERIS_WU_SCOPE_PATHS"` の変更 path は上の「変更」の試験 3 file・新規 1 file・raw とこの記録だけ。

## commit（件名）
- 「goal-loop repair-decider effects-e2e: failed の root の root_failed の問いを Rust の効果の単体と worker の run の失敗の E2E で確かめる」
- この記録の commit。

## 未解決
- host の Playwright の browser の置き場所: 入れ直した build 1243 を `.links` で参照しているのは、この WU の worktree の
  `web/node_modules/.pnpm/playwright-core@1.63.0` だけ。worktree が消えた後に別の `playwright install`（今回 1243 を消した patchright
  など）が走ると、Playwright の掃除が 1243 をまた消す。そうなると web の unit 試験と release gate の段 `web-e2e-chromium` が落ちる。
  担当は host を管理する人。消えない置き場所（main の checkout の web からの install、または `PLAYWRIGHT_BROWSERS_PATH` を分ける）に
  するかは未決。
- 未確認: 人が答えずに mode を置き直した後に `root_failed:<root>` に答えたとき、答えが TS に届くか。`reblock_guard` は `guard_` の問い
  だけを blocked に戻し、再開の段（`project_resume::resume_one`）は blocked の案件だけを見る。本物の TS は置き直しの後に同じ問いを出さず
  待つ（`escalateOnce`）ので、答えの行（kind `resume`）が書かれない可能性がある。この unit の範囲（効果の単体と E2E）では確かめていない。

## 提案
- 上の未確認の経路（mode の置き直し → 答え）を本物の TS bundle の E2E で確かめる task を、親の取りまとめ（CoS）が起票するか判断する。

## 後の訂正（unit repair-2）
- 上の e2e.jsonl の要約の再開の条件の後半「か、人が root <id> を reopen する」は repair-2 で消した。今の文は「人がこの問いに答える
  （許可・却下。答えの後、試行が残れば次の試行の root を起票、残らなければ試行の上限の問いに進む）」。理由は [repair-2.md](repair-2.md)。
  上の行は effects-e2e の unit の時点の記録のまま残した。
- この WU の raw（`raw/effects-e2e/`）の受信箱の文は直す前の文のまま。直した後の raw は `raw/repair-2/`。
