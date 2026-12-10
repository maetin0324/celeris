---
task: 01M9E8CT4T25MBRKH0XPH7MZWT
unit: fix-credential
status: done
completed: 2026-12-10
---
# WU fix-credential: credential_resume::requeue_work_unit を判定つきの書き込みに替える

基準は `$CELERIS_WU_BASE`（この WU の base）。ADR-0079 付記（2026-12-10）の 2.・3. の表の 2・5. の credential に従う。
変えた file は `crates/task-dispatch/src/credential_resume.rs` とこの進捗だけ（試験の file・`hold.rs`・`credential_gate.rs`・store は変えていない）。

## 実装前 brief

1. 根本原因: `requeue_work_unit` は決定を読まずに、`work_unit_transition` で unit を `blocked` → `ready`・`needs_continuation` に書いていた。
   他の unit の open の決定に指された unit が、credential の再開の commit の直後に `ready` で DB・GUI に見え、dispatch の前の止め直し
   （`hold::rehold_ready`）だけが止めていた。credential の thread は tick と別なので、読みと書きの間に (W)・(P) の決定が入りうる。
2. 責務 owner: 再開の書き込みの owner は `credential_resume::requeue_work_unit`。待ちの規則の owner は `task_ops::decision::hold::judge_hold`、
   transaction の中で決定・events を読んで口に渡すのは store の `work_units_apply_judged_tx`（fix-port）。
3. 既存の再利用先: `SqliteStore::write_tx`（IMMEDIATE transaction）、`task_core::store::work_units_apply_judged_tx`、`judge_hold`。
   試験は repro-writers の `needed_before_hold_credential_resume` と repro-delivery の `needed_before_hold_race_credential_resume`。
4. 選択肢: (a) `write_tx` の中で `work_units_apply_judged_tx` に `judge_hold` を渡す（採用。付記 2. の A。規則は `hold` の 1 か所、
   読みは store の 1 か所で、fix-port の `recover_work_unit` と同じ形）。(b) 書く前に `hold::held_unit_ids` で外から読んで止める
   （不採用。transaction の外で読んだ決定で判定するので競合が残る）。(c) store に credential の再開専用の writer を足す（不採用。
   この WU では store を変えない。既存の公開の書き込みで足りる）。
5. 新しい状態・分岐・fallback・port: 無し。書く event は既存の `WorkUnitTransitioned`（理由 `credential_resumed` と `decision`）だけ。
6. 撤去対象: `requeue_work_unit` の `store.work_unit_transition` の呼び出し（判定の無い書き込み）。止め直し（`rehold_ready`・`ready_holds`）の撤去は remove-rehold。
7. 不変条件: 他の unit の open の決定に指された unit は、再開の commit の直後に `blocked(decision)` で、再開の遷移の後に止めの遷移
   （`from` は戻した状態）が同じ commit で並ぶ。答えるとその `from` に戻り、replay は DB と同じ状態を出す（上の 2 つの試験）。
   秘密の値・`credential_wait_claim_resume` の claim・失敗の時の `credential_wait_release_claim` は変えない（credential の既存の試験）。

## 直し方と理由

- `requeue_work_unit` は、unit を読んで戻す行と遷移（`blocked` → `ready`・`needs_continuation`、理由 `credential_resumed`）を組むところまでは
  基準と同じ。書き込みを `store.write_tx(|tx| work_units_apply_judged_tx(tx, w.task_id, Vec::new(), vec![row], vec![event], &judge_hold))` に替えた。
  store が同じ IMMEDIATE transaction で節点の決定・events を読み、`judge_hold` が待ちを見つけたら止めの遷移（`hold_row`。`from` は戻した
  状態、理由 `decision`）を積み、行は `blocked(decision)` で commit される。transaction の外では決定を読まない。
- repro-delivery の `#[cfg(test)]` の hook（`BEFORE_REQUEUE_WRITE`）は、unit を読んだ後・`write_tx` を開く前に残した。hook の中の決定の
  commit は store の lock を持たずに走り、その後に開く書き込みの transaction がその決定を読む。hook の doc を「書き込みの transaction を
  開く前」に直した。
- credential の broker・秘密の扱い・claim と claim の返却（`claim_and_requeue`）は変えていない。`requeue_work_unit` が `Err` を返したときの
  claim の返却も同じ（`write_tx` は `Err` で rollback する）。
- module doc と関数 doc に、同じ書き込みで止めることを書いた。

## 直す前の失敗の出力（基準の HEAD。repro-writers・repro-delivery の記録から写した）

- `needed_before_hold_credential_resume` → exit 100:
  ```
  FAIL [   0.277s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_writers::needed_before_hold_credential_resume
  assertion `left == right` failed: y: the writer's transition is followed by the hold in the same write (no tick in between): [(Blocked, Ready, "credential_resumed")]
  left: [(Blocked, Ready, "credential_resumed")]
  right: [(Blocked, Ready, "credential_resumed"), (Ready, Blocked, "decision")]
  ```
- `needed_before_hold_race_credential_resume` → exit 100:
  ```
  FAIL [   0.281s] (1/1) task-dispatch dispatcher::tests::tree_decisions::needed_before_hold_race::needed_before_hold_race_credential_resume
  assertion `left == right` failed: y: the decision committed between the requeue's read and its write holds y in the same write: [(Blocked, Ready, "credential_resumed")]
    left: [(Blocked, Ready, "credential_resumed")]
   right: [(Blocked, Ready, "credential_resumed"), (Ready, Blocked, "decision")]
  ```
- fix-port の記録でも、fix-port の HEAD でこの 2 件は落ちていた（fix-credential が直す試験として）。

## 直した後の通過の出力（作業ツリー、この run で実行）

- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(needed_before_hold_credential_resume) | test(needed_before_hold_race_credential_resume)'`
  → 2 tests run: 2 passed（exit 0）。試験の本文は変えていない（`git diff $CELERIS_WU_BASE -- crates/task-dispatch/src/dispatcher/tests/` に
  この WU の差分は無い）。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(/^credential_resume::/) | test(/credential_gate::/) | test(/credential_e2e::/)'`
  → 27 tests run: 27 passed（exit 0。`credential_resume_tests.rs`・`credential_gate`・`credential_e2e`）。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(credential)'` → 45 tests run: 45 passed（exit 0）。
- `cargo nextest run -p task-dispatch --no-fail-fast -E 'test(credential) | test(needed_before_hold_) | test(wu_continuation_checkpoint) | test(mlsys_mock_e2e)'`
  → 78 tests run: 76 passed, 2 failed（exit 100）。落ちたのは fix-repair が直す `needed_before_hold_review_repair`・
  `needed_before_hold_integration_repair` だけ（`[(Pending, Ready, "review_repair")]` など、止めが積まれない直す前の形）。
- `cargo clippy --workspace -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/check-health.sh --base "$CELERIS_WU_BASE"` → report の verdict pass（new 0・worsened 0。exit 0）。

## 未解決・注意

- `bash scripts/dev/test-affected.sh` は流していない。fix-repair の 2 件と celeris crate の `needed_before_hold_delivery_repair` は fix-repair が
  直すまで落ちる。統合（integrate-writers）で同じ段に取り込む。
- unit の行は今も書き込みの transaction の外で読み、その行（状態だけ替えた行）を書く。付記 1. の原則は unit の行も transaction の中で読むと
  しているが、store に unit の行を transaction の中で読む公開の関数が無い（`select_work_unit` は `pub(in crate::store)`）。この WU は store を
  変えない約束なので、ここでは決定・events を中で読むところまでにした。読みと書きの間に API の replan が unit を書き換えると古い行で
  書き戻しうる点は、基準の commit と同じで、この変更で悪くしていない。

## 提案

- store に、`work_units_apply_judged_tx` と同じ transaction で unit の行を読み直す口（例: `work_units_apply_judged_tx` の `updated` を id で
  受け、store が transaction の中で読んだ行に writer の変更を当てる形）を足し、`requeue_work_unit` が外で読んだ行を候補選びにだけ使う形に
  する（付記 1. の原則に合わせる）。store の class の変更なので、closeout か後続の task で設計 review を通して扱う。
