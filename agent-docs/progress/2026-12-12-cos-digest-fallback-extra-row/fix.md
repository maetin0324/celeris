---
title: cos-digest-extra-row fix — 試験の config で disk guard と disk_watch を止める
tasks: [01M9P4YK0RD58B6JJRX2T6YB8Z, 01M9P4M5G2T37DEVVDJG6CM51G]
status: done
updated: 2026-12-13
---
# cos-digest-extra-row fix（WorkUnit fix）

結論: 試験の config（`config_text`）に `[dispatch] min_free_disk_pct = 0.0` と `[maintenance] disk_watch = []` を足し、
`write_config` でその値を assert した。再現の試験 `script_compare_cos_digest_ts_mode_extra_inbox_row_repro` は、
repro の commit では exit 100、この直しの commit では exit 0 になった。製品 code・既存の試験の assert・`ts_digest_pass`・
再現の試験は変えていない。

人の決定 fix-placement は child（この子 task の中で直す）なので、この unit で直した。

## 直した箇所（`crates/celeris/tests/support/script_compare.rs`）

- 409〜418 行（`config_text`、382 行から始まる関数の中）: 理由のコメント（409〜413 行）と
  `[dispatch]` `min_free_disk_pct = 0.0`（414〜415 行）、`[maintenance]` `disk_watch = []`（417〜418 行）。
  書き方は 71f9ae2e（『phase 1: script_compare の試験の config が host の release 置き場を読まないようにする』）の
  `[selfdeploy]` と同じで、その直前に置いた。
- 444〜450 行（`write_config`、432 行から始まる関数の中）: `config.dispatch.min_free_disk_pct == 0.0` と
  `config.disk_watch_entries().is_empty()` を assert する。`Env::with_config`（`config_text` → `write_config`）と
  `long_run_soak.rs` の `holding_env`（`config_text` を置換して `write_config`）の両方がこの assert を通る。

## 試験側を直した理由

- 製品の disk guard は仕様どおりに動いている。`HostMaintenance::check_disk_space`
  （`crates/task-dispatch/src/host_maintenance.rs:610`）は、空きが下限を割るか読めない path があれば通知を 1 回積み、
  「通知済み」を dispatcher の memory（`disk_low`）に持つ（ADR 2026-11-11-disk-aware-dispatch）。daemon の再起動の後に
  不足を通知し直すのは意図した挙動である。disk_watch も、DB の level が上がったときに通知を積む仕様どおりの動き。
- 落ちたのは、試験の config が guard の既定（`min_free_disk_pct = 10`）と disk_watch の既定（`/`・`/local`・`/tmp`）の
  まま host の disk を測っていたためで、受信箱の行を比べる試験の結果が host の空きで変わっていた（repro.md の手順 1〜7）。
  直すべき owner は host の状態を試験に持ち込んでいた試験の config（`config_text`）である。
- disk_watch も止めたのは、repro.md の「もう 1 つの経路（disk_watch）」が同じ形の行を足しうるからである。失敗の時刻に
  guard と disk_watch のどちらが発火したかは log から決められず（repro.md）、本番の記録とは disk_watch の方が合う。
  guard だけを止めると disk_watch の経路が残る。repo の中の前例 `crates/celeris/src/daemon/cos_reload_tests.rs:29〜40`
  も同じ 2 つを止めている。
- 試験の期待に disk guard の行を足すこと、比較を緩めること、再試行・ignore は行っていない。

## 再現の試験の直す前と直した後

- 直す前（repro の commit『cos-digest-extra-row repro: disk guard の通知が作り直した dispatcher で受信箱の行を 1 行
  増やすことを決定的に再現する』）: `support/script_compare.rs` をその commit の内容に戻して
  `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail -E 'test(=script_compare_cos_digest_ts_mode_extra_inbox_row_repro)'`
  → exit 100（`1 test run: 0 passed, 1 failed, 9 skipped`）。assert の出力は
  `no re-apply (restarted dispatcher: true; notices [id, title]: [["01M9PMY0X7DNQMM2VPWNRAQQN6","ディスク不足 (infra): unreadable\u0000build-cache: cannot read the filesystem. 新規 run を保留します。"]])`
  で、repro.md の記録（exit 100）と同じ。確認の後に直しの内容へ戻した。
- 直した後（この commit『cos-digest-extra-row fix: 試験の config で disk guard と disk_watch を止め、write_config で
  assert する』）: `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail`
  → exit 0（`10 tests run: 10 passed, 0 skipped`、2.9 秒）。再現の試験と
  `script_compare_cos_digest_ts_mode_falls_back_to_rust` を含む。

guard が止まると再現の試験は 611 行の早期 return を通るので、`build_cache_dir` が読めない path のままでも通知を積まない。
この試験は、`config_text` から `min_free_disk_pct = 0.0` が消えたときに落ちる回帰の試験として残る。

## config_text を使う他の試験に disk guard を検査する試験が無いこと

`config_text`・`load_config`・`write_config`・`Env`（`support/script_compare.rs`）を使う試験 file は
`script_compare_cos_digest.rs`・`script_compare_lane_rules.rs`・`script_compare_route_priority.rs`・
`script_generation_e2e.rs`・`long_run_soak.rs`。`grep -n "\[dispatch\]\|\[maintenance\|disk_watch\|min_free_disk\|disk_low\|disk-low\|ディスク\|build_cache_dir\|disk"`
で当たるのは `script_compare_cos_digest.rs` の再現の試験（1079〜1166 行）だけで、guard の発火を期待する試験は無い。
`script` の引数（`[cos]`・`[script]`）と `sources` の引数（`endpoint`・`credential_ref`）に `[dispatch]`・`[maintenance]` を
書く呼び出しも無いので、表の重複で読み込みが落ちることは無い。

## 検査（提出時の HEAD で実行）

- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（1 分 49 秒）。
- `cargo fmt --all -- --check` → exit 0。
- `bash scripts/dev/test-affected.sh`（`--list` の対象 crate: celeris・celerisctl）→ exit 0（9 分 0 秒）。
  repo-health は mode=full で `repo_health_gate: all checks passed`、nextest は
  `985 tests run: 985 passed (2 slow), 2 skipped`（64 binaries。263 binaries は script の選択で skip）、doc test は通過。
- 統合先のブランチ（`$CELERIS_WU_TARGET`）に HEAD に無い commit は無い（`git log HEAD..$CELERIS_WU_TARGET` が 0 行）。

## 親 task の WorkUnit fix での確認（task 01M9P4M5G2T37DEVVDJG6CM51G）

結論: 直しは子 task 01M9P4YK0RD58B6JJRX2T6YB8Z の commit『cos-digest-extra-row fix: 試験の config で disk guard と disk_watch を
止め、write_config で assert する』として、段 repro の統合（commit『integrate wu/fix (phase repro)』）で親の branch に
入っている。この unit は同じ直しを実装し直さず、親の branch の HEAD で次を確かめた。code は変えていない。

- 原因は repro.md のとおり試験の config（host の disk を測る guard と disk_watch の既定）で、製品の code の外ではない。
  replan は要らない。
- 直した後（この unit の HEAD）: `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail`
  → exit 0（`10 tests run: 10 passed, 0 skipped`）。再現の試験と `script_compare_cos_digest_ts_mode_falls_back_to_rust` を
  `-E 'test(=…) | test(=…)'` で 2 件だけ流しても exit 0（`2 tests run: 2 passed, 8 skipped`）。
- 直す前: 作業ツリーの `support/script_compare.rs` だけを repro の commit の内容に戻して再現の試験を流すと exit 100
  （`1 test run: 0 passed, 1 failed, 9 skipped`、assert の出力は
  `no re-apply (restarted dispatcher: true; notices [id, title]: [[…,"ディスク不足 (infra): unreadable\u0000build-cache: cannot read the filesystem. 新規 run を保留します。"]])`）。
  確認の後に `git checkout --` で戻し、作業ツリーの差分が 0 であることを確かめた。
- `script_compare_cos_digest.rs` の base（`git merge-base HEAD main`）からの差分は追加だけ（削除の行 0）で、
  `ts_falls_back`・`ts_digest_pass`・`world` の assert と比較は変わっていない。
- 補足（「config_text を使う他の試験」節への追記）: `script_exhaustive.rs` も `support::script_compare::Env`
  （`Env::new` → `with_config` → `config_text` → `write_config`）を使い、新しい assert を通る。この file にも
  `min_free_disk|disk_watch|disk_low|ディスク|build_cache_dir|[dispatch]|[maintenance]` に当たる行は無く、guard の発火を
  期待する試験は無い。`project_controller_e2e.rs`・`project_controller_replay.rs`・`project_cos_shadow.rs` は
  `support::script_compare` から `dist_bundle`・`start_code`・`start_policy`・`LONG_DEADLINE` だけを使い、config は使わない。

検査（この unit の HEAD で実行。code は上の commit から変わっていない）:

- `cargo fmt --all -- --check` → exit 0。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0（2 分 27 秒）。
- `CELERIS_WU_BASE=$(git merge-base HEAD main) bash scripts/dev/test-affected.sh`（対象 crate: celeris・celerisctl）→ exit 0
  （1081 秒）。repo-health は mode=full で `verdict=pass`（new 0・worsened 0）、`repo_health_gate: all checks passed`。
  nextest は `985 tests run: 985 passed (2 slow), 2 skipped`（64 binaries）、doc test は通過。終わりの
  `rm: cannot remove … own-eval: Permission denied` は exit 0 のままで、検査の結果には関係しない。
- unit の基準（`$CELERIS_WU_BASE`）での `bash scripts/dev/test-affected.sh` は、この記録の commit の後に流した
  （結果は報告に書く。変えたのはこの file だけなので repo-health の doc-only の検査になる）。

## 提案

1. 同じ型の漏れ（試験の config が `[dispatch] min_free_disk_pct` と `[maintenance] disk_watch` を書かず host の disk を
   測る）が、受信箱を参照する他の試験にもある。`crates/celeris/tests/` の `daily_curation.rs`・`credential_wait_notify.rs`・
   `instance_handoff.rs`・`integration_api.rs`・`root_done_summary.rs`・`script_runtime.rs` は config を自分で書き、
   どちらの欄も無い。これらが受信箱の行の数を厳密に比べるかは未確認。この unit の範囲の外なので直していない。
2. `config_text` は `[workspace] build_cache_dir` を書かないので、既定の `~/.local/celeris/build-cache` と、その親の
   `scratch/`（既定の scratch dir）を host の HOME の下に向けたままである。この host では HOME が NFS なので scratch は
   無効になるが、HOME が NFS でない host では scratch が有効になる。guard は止めたので緊急 GC は走らないが、
   試験の dir の下に向けるかは別の task で決めるとよい。
3. 再現の試験の doc comment（`env_with_low_disk_guard`「guard が『空きが足りない』と答える Env」）は直す前の条件を
   述べている。直した後は guard が止まるので答えない。試験は変えない指示なのでそのままにした。
