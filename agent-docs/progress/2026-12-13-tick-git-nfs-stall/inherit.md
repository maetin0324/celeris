---
title: tick-git-stall offtick 引継ぎとD5範囲記録
tasks: [01M9RN5S1F6MTQVJC0ST06BZV8]
status: complete
updated: 2026-12-14
---
# offtick 引継ぎ

## 目的と不変条件
旧leaf `offtick` は superseded として扱い、既存の配送 worker / handoff gate / repo probe 実装を現在 branch に移入した。この単位では fixture を修復しない。保持する不変条件は、配送判定の 0/1 と不明の区別、handoff 中の単一書込 gate、probe が未完了なら誤った base で dispatch しないこと、marker の base 正本、SQLite の状態正本、events の追記専用である。既存試験は初回 probe が非同期になった後の continuation dispatch の出来事順序を確認しておらず、失敗を検出できないため、指定試験を先に実行した。

## 履歴の照合と移入
`git log --all` と各 `git show --stat` で以下の件名を照合した。3件とも開始時点の現在 branch の祖先ではなかったので、順序どおり cherry-pick した。旧leafの repro・claim は引き継ぎ対象外の別完了差分で、既存の記録・red commit件名・exit 100 の記録を変更していない。

- `tick-git-stall offtick: checkpoint delivery worker and handoff write gate`
- `tick-git-stall offtick: implement repo probes and record remaining fixture failures`
- `tick-git-stall offtick: report D5 scope check mismatch`

## 最初の診断
引継ぎ後、fixture変更・cherry-pickより先に指定コマンドを実行した。

- `cargo nextest run -p task-dispatch -E 'test(wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint)'` — exit 0、1 passed、2133 skipped。`worker started: Elapsed(())` 症状は今回の現 HEAD では再現しなかった。これは当該試験の今回の成功であり、過去の失敗を成功扱いに変更するものではない。
- 失敗分類: 今回は失敗なし。継続時に全 fixture 群や遅延条件を網羅したとは確認していない。

## D5 scope と ADR 記録
ADR の D5 は実装を要求し、owner も `task-dispatch` / `task-worker::local_worktree` を含む。旧leafの scope check は次の6 pathを拒否したが、いずれもこの承認済み D5 実装に必要な配線・公開・計時撤去・未知結果試験である。別ownerへの移動や実装差分の削除はしない。ADR §9 の「D5を replan する」旧記載を取り除き、承認済み6 pathをこの WU の scope として明記した。

- `crates/task-dispatch/src/dispatcher.rs`
- `crates/task-dispatch/src/lib.rs`
- `crates/task-dispatch/src/phase_timing.rs`
- `crates/task-dispatch/src/repo_facts.rs`
- `crates/task-worker/src/local_worktree.rs`
- `crates/task-worker/src/local_worktree/tests.rs`

## 未解決と後続
- 旧leafの一括試験は task-dispatch 244件・campaign 1件が失敗。今回の単独診断は成功したが、244件全体の再分類・fixture修復は未実施。campaign の停止境界も未修復。
- 次は `probe-events` / `dispatch-fixtures` / `base-contract` / `campaign-boundary` / `delivery-contract` の各 owner が担当する修復と契約確認を行う。D6 の `delivery::begin`、task-api、`task-ops/src/stranded.rs`、DB/configは変更しない。
- 最終検査（test-affected、workspace clippy、fmt）はこの引継ぎ単位では未実施。各変更単位および closeout で規則どおり実行する。
- 2026-12-14 追記（task 01M9SF7CEZETH07YRME1Q881YS の record）: 上の「未実施」「未修復」は済んだ。fixture の再分類と修復は [dispatch-fixtures](dispatch-fixtures.md)、campaign の停止境界は [campaign-boundary](campaign-boundary.md)、closeout の検査は [offtick.md](offtick.md) §6。D5 の scope（6 path）について人の決定を待つ項目は無い。

## 根拠コマンド
- `git log --all --oneline --decorate --grep='tick-git-stall offtick'` — 3件を特定。
- `git show --stat --oneline <対象commit>` — 変更範囲を照合。
- `git merge-base --is-ancestor <対象commit> HEAD`（移入前）— 3件とも exit 1。
- `cargo nextest run -p task-dispatch -E 'test(wu_cp_repro_reclaimed_with_zero_continuations_gets_the_checkpoint)'` — exit 0、1 passed、2133 skipped。
- 基準: `$CELERIS_WU_BASE`。
