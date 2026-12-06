---
title: goal-loop repair-decider repair-1（ADR の付記の試験の名前・置き場所・経緯・数を実装に合わせる）
tasks: [01M96295SEVE35Z63P2KTP70HS]
status: done
updated: 2026-12-06
---
# goal-loop repair-decider repair-1（WorkUnit repair-1）

完了日: 2026-12-06

## 結論
- final review（reviewer 01M96J5YDVZCEAR6VKHT9XBV3Y）は条件 0 を不合格にした。決定の中身（R1〜R3）は実装と一致するが、
  [ADR 2026-12-06-goal-loop-controller-holder](../../adr/2026-12-06-goal-loop-controller-holder.md) の付記「決定器の契約の修復」が挙げる
  試験の名前・置き場所・経緯・数が実装と食い違っていた。
- 付記を実装に合わせて直した。決定・理由・却下した案は変えていない。code と試験は変えていない。

## 直した箇所（付記の中）
| 指摘 | 直す前 | 直した後（実装で確かめた事実） |
|---|---|---|
| (a) R1「試験」の Rust の効果の単体 | 名前 `goal_loop_effects_failed_root_question_once`（1 件） | `goal_loop_effects_root_failed_question_opens_one_row_then_next_attempt` と `goal_loop_effects_root_failed_same_key_again_adds_no_row` の 2 件。確かめる内容（受信箱の行 1 件、答えの後の次の試行の root 1 本、同じ key の 2 回目で 2 件目なし）も試験の assert に合わせて書いた |
| (b) R1「試験」の E2E の置き場所 | `goal_loop_impl_e2e.rs` | `goal_loop_impl_e2e_worker_fail.rs`（`goal_loop_impl_e2e.rs` の `#[path = "goal_loop_impl_e2e_worker_fail.rs"] mod worker_fail;`） |
| (c) R1「撤去」の s7 の試験の経緯 | ts-decider が同じ変更で直す | snapshot-shape の commit が置き換えた。ts-decider の commit は `control-ts/` の 2 file だけで、範囲に `crates/celeris/tests/` が無いので申し送った。鎖は 1 回の merge（integrate wu/effects-e2e）で入るので、task branch の first-parent の履歴に s7 が落ちる時点は無い。名前の残り（waits）と改名を提案に残したことも書いた |
| (d) R3 の構築の数 | 10 か所（7 file） | 8 か所（7 file）。`project_proposal_fixture.rs` は helper `decision` の 1 か所、`goal_loop_effects.rs` は helper の 1 か所 |
| 関係の行 | snapshot-shape は R3 だけ | snapshot-shape は R3 と R1 の s7 の置き換え |

- 付記の訂正は付記の本文を直接直した（付記はこの task の branch にだけあり main に入っていない）。WU の記録
  [adr.md](adr.md) には「後の訂正」の節を足し、上の行は adr の unit の時点の記録のまま残した。
- task の進捗 [2026-12-06-goal-loop-repair-decider.md](../2026-12-06-goal-loop-repair-decider.md) の『未解決』から、この食い違いの項を消した。

## 確かめた事実（提出時の HEAD で実行）
- `git grep -n 'fn goal_loop_effects_root_failed\|mod worker_fail\|fn goal_loop_impl_e2e_b_root_run_failed' -- crates/`:
  `goal_loop_effects.rs:255`・`:295`、`goal_loop_impl_e2e.rs:1034`（`mod worker_fail;`）、`goal_loop_impl_e2e_worker_fail.rs:89`。
- `git show --stat` の ts-decider の commit（「…ts-decider: failed の root を root_failed の問いへ進め、規則 7 と 9a の順を試験で固定する」）:
  `control-ts/src/domains/project_controller{,.test}.ts` の 2 file だけ。snapshot-shape の commit（「…snapshot-shape: SnapshotDecision.outcome_id を
  型・構築・TS の型・fixture から撤去し、s7_infra の期待値を root_failed の問いに置き換える」）が `crates/celeris/tests/project_controller_e2e.rs` を変えた。
- 同じ snapshot-shape の commit の `^-.*outcome_id` の削除行: 構築は `project_decider_ts.rs` 2・`project_proposal_fixture.rs` 1・`goal_loop_effects.rs` 1・
  `parent_checkpoint_{shadow,pivot_chain,regression}.rs` 各 1・`project_controller_e2e.rs` 1 の 8 か所（7 file）。ほかは型の定義（Rust・TS）。
- `git log --first-parent`: 段 core の鎖は「integrate wu/effects-e2e (phase core)」の 1 回の merge で入った。
- `git grep -n 'goal_loop_effects_failed_root_question_once'`: 残りは WU の記録 adr.md の、adr の unit の時点の行と、この file だけ。

## 範囲外にしたもの
- reviewer の advisory（`project_controller_core_s7_infra_failure_waits` の名前に旧い挙動 waits が残る）: 名前を引く
  `scripts/dev/test-project-controller-e2e.sh` がこの WU の変更してよい範囲（`scripts/dev/` を含まない）の外なので改名しない。task の進捗の
  提案に残っている。

## 検査（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）
- `bash scripts/dev/test-affected.sh`: exit 0。repo-health verdict=pass（new 0・worsened 0、doc.links・adr.numbers・progress.index・
  human-text・source-size・policy.changed を含む）、repo_health_gate の試験は全て通過、「試験対象の変更なし（docs のみ等）」。
- `cargo clippy --workspace -- -D warnings`: exit 0（warning は vendor の `deno_core` の deprecated 1 件だけ）。
- `cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/check-doc-links.sh` / `check-adr-numbers.sh` / `progress-index.sh --check`: どれも exit 0。
- 範囲外差分の検査 6 件: 1（migrations・failure_class の導出・grader・eval が不変）と 2（`agent-docs/adr/` と進捗）は exit 0。
  3〜6 は exit 1（`agent-docs/adr/2026-12-06-goal-loop-controller-holder.md` を範囲外と出す）。3〜6 は closeout・ts-decider・
  snapshot-shape・effects-e2e の各 WU の範囲の検査で、`agent-docs/adr/` を含まない。review の指摘は ADR の付記の本文なので、
  付記を直すとこの 4 件は必ず落ちる。この WU の変更してよい範囲は `agent-docs/adr/` を含む。
