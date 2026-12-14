---
title: tick-git-stall record — 進捗の節を整え、直した後の結果と本番への移行を書く
tasks: [01M9SF7CEZETH07YRME1Q881YS]
status: done
updated: 2026-12-14
---
# record: 進捗の節を整え、直した後の結果と本番への移行を書く

完了日: 2026-12-14。コード（crates/・web/）は変えていない。基準は `$CELERIS_WU_BASE`（WorkUnit の base）。

## 変えたこと
- 親の進捗 [2026-12-13-tick-git-nfs-stall.md](../2026-12-13-tick-git-nfs-stall.md) を、「止まった git 呼び出しの呼び出し元」（trace の要約と trace (d) の一覧を
  「tick の外へ出したもの」と「残り」に分けた箇条）、「方式」（ADR の D1〜D7 の要点）、「直す前の失敗」、「直した後」、「変更」、「解決済みの記載」、
  「本番への移行」、「未解決」、「提案」の節に整えた。front matter の tasks にこの task を足した。
- 本文に転載していた子 task の検査結果（repro の検査、offtick と修復の結果の closeout の検査）を消した。どちらも leaf の記録（repro.md・offtick.md §6）に残る。
  提出時の HEAD の必須 3 検査は unit `verify` が書く。
- 「直した後」に、この WorkUnit で実行した `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'` の exit と件数、
  ADR D3（不明を Merging の取得の前で判定）・D4（書き込みの段と handoff の排他）・D5（probe）を書いた。
- 「本番への移行」に、DB・config の変更が無いこと（根拠の `git diff --stat`）と、昇格後に人が実行する確認 5 項目（`slow tick`、`heartbeat_at` の遅れを
  `sqlite3 -readonly` で読む、`delivery pass still running` の debug／warn と `running_secs`、`handoff deferred: delivery write stage held` の
  `request_age_secs`・`held_secs` と所要、`repo_facts_pending`）のコマンドと確認方法を書いた。740 s は名目の値で保証ではなく、書き込みの段の git が NFS の
  D state で SIGKILL でも回収できなければ handoff の待ちに厳密な上限が無いこと（ADR D4・§7）を明記した。
- 古い「D5 未実装」「D5 の対象化・scope は人の決定待ち」を「解決済みの記載」節で整理した。leaf の記録（repro.md・claim.md・inherit.md・dispatch-fixtures.md）の
  未解決の節に、後の unit で済んだことを 1 行ずつ足した。claim.md の未解決のうち今も残る 3 項目（`is_dirty`、notice、`check_required_evidence`）は親の「未解決」に移した。
- ADR は整合だけ直した: D4 の段落を「名目の値と、上限が無くなる条件」に改め 740 s が保証でないことを書いた。§5 の表の handoff の行を同じ内容にした。
  §9 の `claim` に notice が未実装であること、D5 の範囲に人の決定を待つ項目が残っていないこと、`closeout` にこの unit が本番への移行を書いたことを足した。

## 実装前 brief
1. 根本原因: 親の進捗が途中の記録の寄せ集めで、受け入れ条件の節（直した後の試験結果・昇格後に人が実行する確認手順・740 s の制約）が欠け、子 task の
   検査結果の転載と古い予定の記載が残っていた。
2. 責務 owner: task の進捗 `agent-docs/progress/2026-12-13-tick-git-nfs-stall.md`（ADR-0128 D3）と leaf の記録、ADR は D4・§5・§9 の記述だけ。
3. 既存の再利用先: trace.md・repro.md・claim.md・offtick.md の内容、ADR の D2〜D5・§6・§7、コードの log の文言（`crates/celeris/src/delivery.rs` の `spawn_pass`、
   `crates/celeris/src/instance.rs` の `TickDecision::Drain`、`crates/celeris/src/daemon/tick_loop.rs` の `slow tick`）、`daemon_instances` の列
   （`crates/task-core/migrations/0011_daemon_instances.sql`）。
4. 選択肢: 証拠の節をこの unit で書く案は、unit `verify` と同じ節を書き換えることになるので採らない。提出時の検査は verify に任せた。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ）。
6. 撤去対象: 進捗の本文に転載した子 task の検査結果、古い予定の記載。
7. 不変条件: 直す前の失敗の記録（repro の commit の件名と exit 100）は変えない。hash を書かない。doc links・ADR 番号・進捗の索引の検査が通る。

## 証拠（この WorkUnit で実行。基準は `$CELERIS_WU_BASE`）
- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'` → exit 0、16 tests run、16 passed、787 skipped（5.6 秒、build 1 分 27 秒）。
- `git diff --stat $(git merge-base HEAD main) HEAD -- crates/task-core/migrations crates/celeris/src/config` → 出力なし（DB・config の変更なし）。
- `sh scripts/dev/check-doc-links.sh`・`sh scripts/dev/check-adr-numbers.sh`（496 files）・`sh scripts/dev/progress-index.sh --check` → いずれも exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更は ADR 1 file と進捗 6 file（親の進捗、claim・dispatch-fixtures・inherit・record・repro）だけ。
- 親の受け入れ条件 1 の grep（`^## 本番への移行`・`tick_git_stall_`・`100`・`heartbeat`）→ exit 0。
- 記録 commit `tick-git-stall record: 進捗の節を整え、…を書く` の後の HEAD で:
  - `bash scripts/dev/test-affected.sh` → exit 0。WU の基準では変更が文書だけで「試験対象の変更なし」。repo-health は verdict pass、new 0・worsened 0、repo_health_gate は all checks passed（2 分 42 秒）。
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 30 秒）。
  - `cargo fmt --all -- --check` → exit 0。
  - 統合後の提出時の HEAD（基準 `git merge-base HEAD main`）での必須 3 検査は unit `verify` が流して親の進捗に書く。

## 未解決
- この unit で新しく見つけた不具合は無い。親の「未解決」にある項目（D3 の notice・`is_dirty`、`check_required_evidence` の失敗の扱い、D5 の残り、
  `changes::run` の SIGKILL の後の待ち、trace (d) の残り）はそのまま。

## 提案
- 親の進捗の「提案」1〜5 のとおり。この unit から足すものは無い。
