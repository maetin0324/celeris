---
title: tick の外へ (f) — review 材料と run の文書一覧
tasks: [01M9XWG8JJZ4YST6MR6MB9K6BM]
status: running
updated: 2026-12-16
---
# tick の外へ (f)

未完了。#18・#9a の実装と試験を先に進めている。#16 は呼び出し元の調査中。
基準は `git merge-base HEAD main`。開始時の `git merge main` は Already up to date。
提出前の main 同期・提出時の HEAD の検査は未実施。

## 対象の表

位置は開始時の main。path は `crates/task-dispatch/src/` 相対。

| 対象 | 位置・呼び出し | tick 上か | 上限 | 今回の扱い |
|---|---|---|---|---|
| #16 policy | `health_review/policy.rs:219,260,290` の `with_base_checker`・`git_stdout` | 呼び出しによる。worker_profile は非同期、design_gate の `plan_review_policies`・`requested_policy` は tick | 方針全体20秒、git は残り時間 | 未変更。設計 review 起動と planner 完了の保留の扱いを確認中 |
| #16 check_item | `health_review/check_item.rs:533` の `head_commit` ← `phase_target` ← `phase_health` ← `dispatcher/phase_integration.rs:645` | tick | 無し（Command::output） | 未変更。段の統合の開始前の読みを移す必要あり |
| #16 target_base | `health_review/target_base.rs:40` の `git` ← `health_base` ← check_item の `evaluate` | `run_item` が spawn_blocking で呼ぶ経路は tick 外 | 無し（Command::output） | 未変更。他の呼び出しの確認と上限つき起動への交換が残る |
| #16 checkpoint / review | `checkpoint.rs:43` ← `dispatcher/review_verdict.rs:598`（`try_review_repair`） | tick | changes の各 git 30秒 | 未変更。判定の保留と stale 判定の再検証が残る |
| #16 checkpoint / integration | `checkpoint.rs:43` ← `dispatcher/phase_integration.rs:1171` | tick | changes の各 git 30秒 | 未変更。統合の repair の処理と一体で移す必要あり |
| #18 docs | `dispatcher/run_context.rs:830` の `repo_doc_items` ← mounted_knowledge ← run_extras ← dispatch_one | tick | resolve_default_branch・docs::list 各30秒 | `run_prepare::KnowledgeInput::read` へ移動。lease 前で待ち、mount 順序を維持 |
| #9a start HEAD | `dispatcher/write_set_record.rs:66` の run_start_head ← `dispatch_run.rs:971` | tick | 各30秒 | `run_prepare::run_write_bases` へ移動。#18 と同じ worker が起動前に固定 |

## 変更

- commit 件名: `phase 1: run の文書一覧と開始 HEAD を tick 外で用意する`（#16 は継続）。
- commit 件名: `phase 1: Git を読まない run の起動を同じ tick に保つ` — Git の採取場所も repo mount も無い入力は同じ組み立て関数を即時実行する。

- `run_prepare.rs`: 入力と結果。既存 OffTickAnswers を使い、task と WU ごとに高々1本。入力が変わった答えは使わない。
- `dispatcher/run_context.rs`: SQLite から入力を導き、run_extras は用意済みの knowledge を受ける。
- `dispatcher/dispatch_run.rs`: lease 前に用意を求め、答え待ちは起動を見送る。
- `execution_coordination.rs`: 起動前の読みの表。開始 HEAD の型は読みの owner に移した。
- `offtick_answers.rs`: 未消費の完了を一度だけ pending と報告する。
- ADR tick-git-nfs-stall の新しい §25 に #18・#9a の決定と再起動の扱い。

## 検証

検証中。`run_prepare_repo_docs_wait_off_tick`・`run_prepare_start_head_wait_off_tick` は GitGate の停止の印を待つ。
守る条件は「待つ間に tick が返り、run を起こさず、解除後に元の内容で起動する」。既存試験は git を止めないので追加した。
変更前の HEAD に追加試験2件だけを載せた `cargo nextest run -p task-dispatch -E 'test(run_prepare_)'` は exit 100。2件とも `!tick_waited_for_git` の assert で失敗した（`run-prepare-before.log`）。編集内容は自動復元済み。
変更後の関係試験8件は exit 0（`run-prepare-tests.log`）。その後の健全性検査の指摘2件（巨大関数の増加・owner の method 数）は文脈の組み立てを run_context に、読みの表を ProcessTable に寄せて直した。KB 索引の更新は tick 側に保ち、並行書き込みを増やさない。最新の修正後の clippy（workspace・all-targets）と fmt は exit 0。最初の test-affected は健全性合格後、sandbox の host check slot への書き込み制限で exit 2。権限つき再実行は host の検査枠待ち。健全性の最新修正後の再確認も実行中。

### 影響範囲試験で見つけた不備

権限つき test-affected の Rust 試験で、Git を使わない run にも追加の tick 待ちを入れたため routing の試験12件が失敗した（long_run_soak、tick_scale_baseline、script_compare_lane_rules、script_compare_route_priority）。Git の無い入力だけ同じ関数で即時に組み、既存試験は変えない。さらに owner の構造検査1件が、新しい `run_prepare` field をまだ期待しておらず失敗した。期待する field の一覧にその1件だけを足した。private・owner・循環の検査と、一覧との完全一致は維持する。再検査の doc.links が試験内の仮パスを参照として検出したため、fixture の文書名を既存文書と同じ README にした（試験の条件は不変）。修正版の再検証は残作業。

## 本番への移行

設定・DB migration は無い。昇格は人が行う。昇格後は run の開始前に `started off the tick`（what=run-input）、停止中は `off-tick git still running` が出ること、同時刻の heartbeat が進むことをログの読み取りで確認する。run が始まったら従来の文書索引と write-set の開始 SHA が記録されることを確認する。本番で停止を注入しない。

## 未解決事項

#16 の実装、stale 対象の試験、変更前での再現、最終同期と検査。未完了として次の session に引き継ぐ。

## 提案

無し。今回の対象だけを続ける。
