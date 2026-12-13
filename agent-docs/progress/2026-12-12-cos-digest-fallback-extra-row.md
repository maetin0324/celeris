---
title: CoS digest fallback の受信箱に余分な行が入る問題
tasks: [01M9P4M5G2T37DEVVDJG6CM51G]
status: done
updated: 2026-12-13
---
# CoS digest fallback の受信箱に余分な行が入る問題

完了日: 2026-12-13

依頼の出どころ: 運用者が 2026-12-12T22:02:08Z に取り次いだ人の決定（chat message `01M9P4EQQXE5XYWBB7AG18R139`）と、task `01M9MMY3CPBA17GV9VNYGEXJ36` の進捗「提案」4。

## 変更

- `cos-digest-extra-row repro: disk guard の通知が作り直した dispatcher で受信箱の行を 1 行増やすことを決定的に再現する` — 意図的な再現試験 `script_compare_cos_digest_ts_mode_extra_inbox_row_repro` を追加し、通知から余分な行へ至る経路を記録した。
- `cos-digest-extra-row fix: 試験の config で disk guard と disk_watch を止め、write_config で assert する` — 試験 config で host の disk guard と disk_watch を無効にし、設定値を assert した。再現試験と既存試験は通過した。
- repro/fix 完了時点ではコードと試験を変更していなかった（当時の WorkUnit の範囲）。後続の phase 2 では通常
  `ts_digest_pass` の検査本体を除き、`env()` を作って共通の `ts_digest_pass_on` へ委譲する wrapper にした。再現試験・通常試験の
  検査本体は現在一か所にある。詳細・phase 2 の最終検査は `repair-helper.md` に記録する。

## 原因と責務

失敗は試験側の環境設定が原因で、製品側の disk 通知は仕様どおりである。`crates/celeris/tests/support/script_compare.rs` の `config_text`（base の 382 行付近）は `[dispatch] min_free_disk_pct` と `[maintenance] disk_watch` を指定せず、host のディスク状態を読む既定値を使っていた。disk guard の入口は `crates/task-dispatch/src/dispatcher.rs:1625`、判定は `crates/task-dispatch/src/host_maintenance.rs:610`、読めない filesystem を低容量として扱う箇所は `crates/task-dispatch/src/disk_admission.rs:54,68`。通知を積む箇所は `host_maintenance.rs:658-676` で、「通知済み」の `disk_low` は dispatcher の memory にあるため、dispatcher 再生成後に同じ状態を再通知しうる。

通知を CoS 受信箱の行にする経路は `crates/celeris/src/daemon/bootstrap.rs:643`（disk_watch 設定）、`crates/task-dispatch/src/dispatcher.rs:1629`（disk_watch tick）、`crates/task-dispatch/src/dispatcher/cos_chat/triage.rs:372,652,695`（notice の取り込み）、同 `triage.rs:337`（notice id を source_key とする）である。CoS 無効時の fallback 行は `crates/task-dispatch/src/dispatcher/cos_chat/fallback.rs:89,96` が作る。

失敗 log は repro 記録にある `/local/celeris/data/workspaces/01M9MS9T3CBE822MAXF27SKTTA/runs/01M9MYFBY3M0V0ZDEXB8Q9P136/stdout.jsonl` の JSON 行 404（0 起点）。`script_compare_cos_digest.rs:687` の `no re-apply` 比較が落ち、左側だけに ULID source_key・`fallback`・null run_id・「CoS が無効」の行があった。受信箱の行は 3 件、期待値は 2 件で、message の比較は一致していた。失敗時の log だけでは disk guard と disk_watch のどちらが通知を発生させたかを区別できない。両方が同じ形の行を足しうるので、試験 config で両方を無効にした。

## 再現と修正の証拠

- 再現は `script_compare_cos_digest.rs` の専用試験で、`build_cache_dir` を NUL を含む必ず読めない相対 path に設定して guard の通知を決定的に発生させた。固定時間待ち、CPU 負荷、cargo の並走、確率的反復は使っていない。時刻・並行性ではなく config と filesystem 判定が原因なので、時計差し替え・出来事待ち・SIGSTOP/SIGCONT・遅延フックは不要だった。
- 直す前: `cos-digest-extra-row repro: disk guard の通知が作り直した dispatcher で受信箱の行を 1 行増やすことを決定的に再現する`。専用 nextest filter は exit 100（1 run、0 passed、1 failed、9 skipped）。
- 直した後: `cos-digest-extra-row fix: 試験の config で disk guard と disk_watch を止め、write_config で assert する`。全 10 件の nextest は exit 0（10 passed、0 skipped）。専用の再現試験と `script_compare_cos_digest_ts_mode_falls_back_to_rust` の両方も exit 0（2 passed、8 skipped）。
- しなかったこと: 再試行の追加、ignore、assert の弱化、比較の緩和は行っていない。期待する行や製品動作を変えず、host 状態が試験結果へ入る設定だけを固定した。
- phase 2 の helper 共通化では、通常の `ts_digest_pass` を `env()` 生成後に `ts_digest_pass_on` へ委譲した。製品 code、既存試験の assert、`ts_falls_back` / `world` 等の比較 helper、および再現条件・試験 config は変更していない。再現用 helper の歴史と共通化後の実装を区別した。詳細と提出時の検査結果は `agent-docs/progress/2026-12-12-cos-digest-fallback-extra-row/repair-helper.md` を参照。

## 証拠（提出時の HEAD で実行。基準は `$CELERIS_WU_BASE`）

- phase 2 提出時の `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail` → exit 0（10 件中 10 passed）。`bash scripts/dev/test-affected.sh --list` → exit 0（`celeris celerisctl`）。`bash scripts/dev/test-affected.sh` → exit 2。repo-health（既存 findings 742、new 0・worsened 0）と Python 前段（126 件・8 件ほか）は通過したが、Rust 検査開始時に check-slot が `/run/user/1001/celeris/check-slots/slot-0.lock: Read-only file system` で停止した。再実行も同じ exit 2。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/check-doc-links.sh` → exit 0。
- `sh scripts/dev/check-adr-numbers.sh` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。
- `sh "$CELERIS_WU_SCOPE_PATHS"` → exit 0。変更 path はこの進捗ファイルのみ。

## 未解決

- `daily_curation.rs`、`credential_wait_notify.rs`、`instance_handoff.rs`、`integration_api.rs`、`root_done_summary.rs`、`script_runtime.rs` など、別の受信箱関連試験が host disk 設定を固定しているかは未確認。
- `config_text` の既定 `build_cache_dir` と scratch の置き先は host HOME に依存する。今回の guard と disk_watch は無効化したが、別 task で試験専用 path にするか検討できる。
- 再現試験の doc comment は直す前の guard 条件を説明しており、修正後の無効設定とは表現が一致しない。試験内容を変えない範囲での更新は行っていない。

## 提案

- 受信箱の行数を厳密に比較する他の試験について、host disk を参照する guard・disk_watch 設定が同様に残っているか個別に確認する。
- `build_cache_dir` の試験専用化は、該当試験の scratch/GC の前提と合わせて別 task で判断する。

## 本番への移行

無し。製品 code、本番 DB、config は変更していない。
