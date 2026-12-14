---
title: tick-git-stall verify — 提出時の HEAD で必須 3 検査を再実行し、結果と完了日を進捗に書く
tasks: [01M9SF7CEZETH07YRME1Q881YS]
status: done
updated: 2026-12-14
---
# verify: 提出時の HEAD で必須 3 検査を再実行し、結果と完了日を進捗に書く

完了日: 2026-12-14。コード（crates/・web/）は変えていない。検査の基準は `git merge-base HEAD main`（`env -u CELERIS_WU_BASE` で WorkUnit の基準を外した）。

## 変えたこと
- 親の進捗 [2026-12-13-tick-git-nfs-stall.md](../2026-12-13-tick-git-nfs-stall.md) に節「検査（提出時の HEAD）」を足し、各コマンドの exit code と要点を書いた。
  冒頭の結論の「必須 3 検査の結果は unit `verify` が書く」を結果に置き換え、「変更」にこの unit の commit の件名を足した。
- front matter の `status: done`・`updated: 2026-12-14` と本文の「完了日: 2026-12-14」は unit `record` が書いた値のままで正しいことを確かめた（実行日 2026-12-14）。

## 実装前 brief
1. 根本原因: 親の進捗に、提出時の HEAD（task 全体の変更を含む）で流した必須 3 検査の結果が無かった。
2. 責務 owner: task の進捗 `agent-docs/progress/2026-12-13-tick-git-nfs-stall.md`（ADR-0128 D3）とこの記録。
3. 既存の再利用先: `scripts/dev/test-affected.sh`・`check-doc-links.sh`・`check-adr-numbers.sh`・`progress-index.sh --check`。
4. 選択肢: `$CELERIS_WU_BASE` のままだと差分が文書だけになり試験が走らないので、`env -u CELERIS_WU_BASE` で基準を `git merge-base HEAD main` にした。
5. 新しい状態・分岐・fallback・port: 無し（文書だけ）。
6. 撤去対象: 結論の「unit `verify` が書く」という予定の記載。
7. 不変条件: 子 task の過去の合格を転載しない。hash を書かない。doc links・ADR 番号・進捗の索引の検査が通る。

## 証拠（基準は `git merge-base HEAD main`）
commit `tick-git-stall record: 文書の検査と必須 3 検査の結果を記録する` の上（この unit の commit の前。この unit の commit は agent-docs/progress の文書だけを変える）で実行した。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh --list` → celeris・celeris-campaign・celerisctl・llm-proxy・task-api・task-dispatch・task-worker。`web:` の行は無い。
- `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（869 秒）。repo-health verdict pass（findings 741、new 0・worsened 0、fail_grade 0）、
  `repo_health_gate: all checks passed`、nextest 6591 tests run・6591 passed・32 skipped（11 slow）、doc test の失敗 0、script bundle の SKIP 0 件。
  scratch の片付けの `rm: … own-eval: Permission denied` が 6 行出たが exit code は 0（原因は調べていない）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（84 秒）。
- `cargo fmt --all -- --check` → exit 0、出力なし。
- `cargo nextest run -p celeris -E 'test(tick_git_stall_) or test(delivery_git_unknown_)'` → exit 0、16 tests run、16 passed、787 skipped。
- `sh scripts/dev/check-doc-links.sh && sh scripts/dev/check-adr-numbers.sh && sh scripts/dev/progress-index.sh --check` → exit 0（496 files）。
- commit `tick-git-stall verify: 提出時の HEAD で必須 3 検査・対象試験・文書の検査を実行し、結果を記録する` の後の HEAD で再実行:
  `env -u CELERIS_WU_BASE bash scripts/dev/test-affected.sh` → exit 0（692 秒）。対象 crate は同じ 7 つ、repo-health verdict pass（new 0・worsened 0）、
  nextest 6591 tests run・6591 passed・32 skipped（7 slow）、doc test の失敗 0、`Permission denied` の警告 6 行。
  `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。`cargo fmt --all -- --check` → exit 0。

## 未解決
- この unit で新しく見つけた不具合は無い。親の「未解決」の項目はそのまま。
- `test-affected.sh` の出力の `rm: … Permission denied`（`/local/celeris/data/scratch/tr-1001/.trash-*`）の原因は未確認。検査の exit code には影響しない。

## 提案
- 親の進捗の「提案」1〜5 のとおり。この unit から足すものは無い。
