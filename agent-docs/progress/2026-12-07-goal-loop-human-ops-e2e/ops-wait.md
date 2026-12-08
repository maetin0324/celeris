---
title: goal-loop human-ops-e2e ops-wait（試験 4: controller の問いへの人の回答で待ちが解け、再起動の後も重複起票 0）
tasks: [01M985PAAG1T5AJKKCJXK0KR4Y]
status: done
updated: 2026-12-08
---
# goal-loop human-ops-e2e ops-wait（WorkUnit ops-wait）

完了日: 2026-12-08

## 結論
- WorkUnit の受け入れ条件 0・1 を満たす。`goal_loop_human_ops_e2e_wait_release_survives_restart` を足し、
  `CELERIS_SCRIPT_REQUIRE_BUNDLE=1` で SKIP なしで通る。再起動の後の root の重複起票 0 と、同じ key の問いの再発 0 を
  assert している。`goal_loop_human_ops_e2e_` の試験は 4 本（試験 1〜4）で全部通る。
- 製品の不具合で試験が止まる所は無かった。製品のコードは変えていない（変更は試験 file と、この記録だけ）。
  `support/human_ops.rs` も変えていない（既存の `HumanOpsWorld` の `start`・`human`・`cos`・`get`・`tick`・`advance`・
  `restart`・`decisions`・`roots`・`launched_outcomes` で足りた）。

## 守る不変条件
- controller が人に聞いた問い `root_failed:<root>`（root が failed で終わった。`pc/root-ended`）は、人が Web と同じ
  authority の POST で答えると次の tick で解ける。
  - 許可: CoS が人の発言を引いて出した提案（`POST …/authority/proposals`、`launch_root`・案件の範囲・1 回、
    `question_key = root_failed:<root>`）を、人が Web の「許可」と同じ `POST …/authority/grants`（`proposal_id` つき）で
    受ける。次の tick で controller は `pc/resume/question`（根拠 `authority_answered`）で再開し、次の試行の root を
    1 本だけ起こす（`pc/root-ended/answered`）。phase は `blocked` でなくなる。
  - 却下: 人が同じ提案を Web の「却下」と同じ `POST …/authority/proposals/{p}/dismiss` で断る（human_epoch が 1 進む）。
    次の tick で controller は `pc/resume/question`（根拠 `question_dismissed`）で再開するが、起票の許可が無いので root を
    起こさない（`pc/authority-required`、別の問い `authority:launch_root:g2`）。
- どちらも同じ key（`root_failed:<root>`）の問いを再び出さない（`escalate` の判断の行は 1 件。受信箱の notice は source key
  `project_controller:escalate:<案件>:<key>` で記録され、同じ key では 2 件目を作らない）。答える前は tick を重ねても聞き直さず、
  root を起こさない。
- 再起動（`SqliteStore::open` と `build_dispatcher` の作り直し）を 2 回はさみ、仮想時刻を 12 時間（1 時間ずつ）進めて tick を
  重ねても、root の数（許可 2・却下 1）、起票の判断（`launch_root`）の並び、問いの key の並びが増えない。起票の判断の
  root key に重複が無い。

## 既存の試験で検出できない理由
- `goal_loop_impl_e2e_a_root_failed_then_attempts_exhausted_answers_move_on`・`goal_loop_impl_e2e_worker_fail.rs` の試験と
  `goal_loop_effects_root_failed_*`（どれも task-dispatch の `dispatcher/tests/`。task-dispatch は task-api に依存しないので
  HTTP を呼べない）は、人の答えを試験の helper で store に直接書く（`Pilot::answer` は `authority_grant_insert_tx` と
  `authority_unblock_tx` を同じ tx、`goal_loop_effects` は `authority_ledger::human_grant`）。人の token の検査（`require_admin`・
  `require_human`）、根拠の人の発言の確かめ（`source_problem` の `human_message`）、CoS の提案の受理（`proposal_id` から
  `question_key` を引き継ぐ）、却下の経路（`dismiss` と同じ tx の human_epoch の前進）と、本番の組み立て
  （`build_dispatcher`・config の `[project_controller]`）を通らない。却下の側はどの既存の試験も controller の tick まで
  通していない。
- `project_controller_core_s7_infra_failure_waits`（`project_controller_e2e.rs`）は `root_failed:<root>` を聞いて待つまでで、
  答えの後を見ない。
- task-api の `authority_ledger_*`（`authority_ledger_same_question_not_asked_twice`・
  `project_recovery_human_answers_write_wake_with_the_edit` など）は同じ HTTP を通すが、controller の tick と再開
  （`project_resume.rs`）を通らない。
- 検出力の確認: `project_resume.rs` の `authority_answered` の再開を一時的に無効にする（`.filter(|_| false)`）と、
  この試験は許可の側の `resumed_by(…, "authority_answered")` で落ちた（rules は `pc/outcome-open`・`pc/root-ended` だけ）。
  確認の後に `git checkout` で戻した（差分に残っていない）。

## 試験の手順（`crates/celeris/tests/goal_loop_human_ops_e2e.rs`）
- 世界（`with_root_failed_question`）: `HumanOpsWorld::start` で依頼文 `REQUEST`（Outcome `o1`）と Roadmap v1（`o1`）の案件を
  作り、人が `PUT …/controller` で `shadow` に下げ、`enabled`・`launch_grant_budget: 1` で上げ直す（起票の許可を 1 回に絞る。
  `goal_loop_impl_e2e.rs` の手順と同じく、試行の 2 本目は人の答えの許可で起こす形にする）。人は `POST /api/v1/chat/threads`
  と `POST …/messages` で案件の CoS thread に指示を書く（提案の根拠の人の発言）。
- 最初の tick が `o1` の root を起こす（`pc/outcome-open`、許可を使い切る）。試験がその root を `Dispatch` →
  `WorkerError { retryable: false }` で failed にする（worker の run の結果の代役。人の操作ではない。s7 と同じ遷移）。
  次の tick で controller は `root_failed:<root>` を 1 回聞き（`pc/root-ended`）、phase は `blocked`、受信箱の notice が 1 件。
  さらに 3 回 tick しても問いは 1 件、root は 1 本。
- 許可の側・却下の側は上の「守る不変条件」のとおり。最後に `assert_restart_adds_nothing`（再起動 → 12 回 `advance(3600)` と
  tick → 再起動 → tick）で数が増えないことを見る。
- 観察した規則の並び（試験の一時的な出力で確認）: 許可 `pc/outcome-open`・`pc/root-ended`・`pc/resume/question`・
  `pc/root-ended/answered`、却下 `pc/outcome-open`・`pc/root-ended`・`pc/resume/question`・`pc/authority-required`。
  再起動と 12 時間の後も並びは変わらなかった。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 cargo nextest run -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e`:
  exit 0、17 tests run: 17 passed, 0 skipped（`goal_loop_human_ops_e2e_` の 4 本と `project_controller_e2e` の 13 本。試験 4 は
  約 1.8 秒）。`--no-capture` の出力に script bundle の SKIP の行は無い。
- `cargo clippy -p celeris --test goal_loop_human_ops_e2e --test project_controller_e2e -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings`: exit 0。
- `cargo fmt --all -- --check`: exit 0。
- `CELERIS_SCRIPT_REQUIRE_BUNDLE=1 bash scripts/dev/test-affected.sh`（対象 crate は celeris・celerisctl）: exit 0、984 tests run:
  984 passed, 2 skipped（`#[ignore]` の `long_run_soak_lease_holder`・`prod_copy_tick_steps`）、script bundle の SKIP 0 件。
- 前提: `control-ts/node_modules` が無かったので `pnpm install --offline --frozen-lockfile`（control-ts）を先に流した（exit 0）。

## 未解決事項
- 無し。

## 提案
- 無し。
