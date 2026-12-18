---
title: scripts/selfdeploy/tests/ の試験をすべて自動の経路に入れ、test-affected が scripts/selfdeploy/ の変更で試験を選ぶ
tasks: [01M9Y642RJ0GZYKMEXR69Z75ZZ]
status: done
updated: 2026-12-16
---
# scripts/selfdeploy/tests/ の試験をすべて自動の経路に入れ、test-affected が scripts/selfdeploy/ の変更で試験を選ぶ

完了日: 2026-12-16

起点: 人の決定 2026-12-16T00:59Z。root 01M9XEQ0MDGS の進捗 [2026-12-15-promote-backup-snapshot](2026-12-15-promote-backup-snapshot.md)
の「提案」1（test-affected が `scripts/selfdeploy/` の変更で試験を選ぶ）と 2（`scripts/selfdeploy/tests/` の経路一覧と自動の経路への追加）を
1 つの task で直す。提案 3（prune-backups.sh の immutable=1）は扱わない。設計は
[ADR 2026-12-16-selfdeploy-tests-run-from-cargo](../adr/2026-12-16-selfdeploy-tests-run-from-cargo.md)。

## 結論

- `scripts/selfdeploy/tests/` の試験 35 本は、すべて cargo の試験として release gate の `cargo-test` 段で走る。34 本は
  `celeris::selfdeploy_scripts` の同名の試験、`release_notes_promote.sh` は `celerisctl::unmapped_suite` の
  `release_notes_script::release_notes_promote`。重複していた 1 本（`browser_ledger_credential_evidence.sh`）は消した。
  走らせない試験は無い。
- `bash scripts/dev/test-affected.sh` は、`scripts/selfdeploy/` の file が変わると、path `scripts/selfdeploy` を書く試験の binary を
  選ぶ（今の木では 5 つ）。`docs/ops/selfdeploy.md` などの文書だけの変更では何も選ばない。
- release.sh は変えていない。この変更を含む最初の release の gate から、`cargo-test` 段でこれらの試験が走る。本番の config・unit の
  書き換えは無い。
- 今落ちる試験は無かった。ただし 2 本は道具（sqlite3・`/usr/bin/node`）が無いと exit 0 で抜けていたので、失敗にした。

## 実装前 brief

1. 根本原因: `scripts/selfdeploy/tests/` の試験を起こす仕組みが、cargo の試験 3 file（6 本を起こす）しか無かった。release.sh の gate は
   この dir の試験を呼ばない。`test-affected.sh` は crate の file だけを見て、`scripts/selfdeploy/` の変更では何も走らせずに exit 0 になる。
2. 責務 owner: 試験を起こすのは `crates/celeris/tests/selfdeploy_scripts.rs`（新規）、選ぶのは `scripts/dev/test-affected.sh`。
   release gate で走らせるのは既存の `cargo-test` 段（`scripts/dev/test-parallel.sh`）。
3. 再利用先: test target の束（ADR 2026-11-10-test-target-bundles）、`control-ts/fixtures/` を読む crate を `git grep` で選ぶ既存の方法、
   gate の試験の偽の木 `scripts/selfdeploy/tests/fixtures/release-gate-tree.sh`。
4. 選択肢: (a) 1 本ずつ cargo の試験にする（採用）、(b) release.sh に `selfdeploy-tests` 段を足す、(c) test-affected で変えた `tests/*.sh` を
   直接走らせる。選ぶ範囲は (i) 該当の試験 binary（採用）、(ii) celeris crate 全体。理由は下の「設計の決定と理由」。
5. 新しい状態・分岐・fallback・port: test-affected の `selfdeploy:` の選択（`binary_id(=…)`）と、test-affected.sh 自身の変更で
   `test-affected-list.sh` を走らせる分岐。fallback と切替の flag は無し。
6. 撤去対象: `crates/celeris/tests/cos_delivery_suite/deployment_audit.rs`・`deployment_backup.rs`、`crates/celeris/tests/cos_skill_sync.rs`
   （起こしていた 6 本は新しい試験が起こす）、`scripts/selfdeploy/tests/browser_ledger_credential_evidence.sh`（中身は
   `exec bash browser_ledger_release_stages.sh` だけ）、2 本の「道具が無ければ skip して exit 0」。
7. 不変条件: (1) dir の試験は 1 本も自動の経路から漏れない、(2) script が落ちたら cargo の試験が落ち、gate が `cargo-test` で落ちて
   gate.json と log に残る、(3) script は本番の path・host の検査の枠・gate の指定を継がない、(4) `scripts/selfdeploy/` だけの変更で
   該当の試験を選び、文書だけの変更では選ばない。確かめる試験は下の「試験と不変条件」。

## 変更

- `selfdeploy-tests-auto fix: scripts/selfdeploy/tests の全試験を cargo の試験で起こし、test-affected が scripts/selfdeploy の変更でその binary を選ぶ`
  — 新しい cargo の試験、隔離して起こす関数、test-affected.sh とその試験、gate の試験の 2b、5 本の script の修正、ADR、文書。
- `selfdeploy-tests-auto record: 進捗（経路一覧・設計の決定・提出時の HEAD の検査）`
  — このファイル。

### 直した script（検出を弱めていない）

| script | 変更 | 理由 |
|---|---|---|
| `verify_web_app_start.sh` | sqlite3・`/usr/bin/node` が無いと skip(exit 0) → FAIL(exit 1)。probe の待ち 2 → 30 秒 | 自動の経路では skip が見えない（ADR D3）。並列の nextest で負荷が高いと 2 秒では node が起動しきらない |
| `promote_handoff_settled.sh` | sqlite3 が無いと skip(exit 0) → FAIL(exit 1) | 同上 |
| `web_follow_health_gate.sh` | probe・health の待ちの既定を 30 秒にし、待ち切れを確かめる 2 ケースだけ 2 秒 | 合格するケースが負荷で落ちないようにする。待ち切れのケースは今までどおり短い待ちで失敗を確かめる |
| `web_probe_owner_isolation.sh` | 偽 node が env を書いた後に `/healthz` へ release を返す。待ち 1 → 30 秒、probe の結果を `\|\| true` で捨てず検査する | 今までは probe が落ちても合格した（偽 node が答えなかった）。probe が偽 node の答えを見たことまで確かめる。検出は強くなった |
| `release_lock_bundled_scripts.sh` | lock の解放の待ち 200 → 600 回（2 箇所） | 並列の負荷で待ちが足りない。判定は変えていない |
| `release_parallel_test_gate.sh` と `fixtures/release-gate-tree.sh` | ケース 2b を足した。偽 nextest の落ちる試験の名前を `FAKE_NEXTEST_FAIL_NAME` で指定できる | 受け入れ条件 4（下） |

## 経路一覧（`scripts/selfdeploy/tests/` の全試験。fixtures を除く）

「旧」は直す前（`git merge-base HEAD main`）の自動の経路。「新」の cargo の試験名は nextest の `<binary id> <test 名>`。release gate の段は全行
`cargo-test`（`scripts/dev/test-parallel.sh` の workspace 全体の nextest）。test-affected の条件は全行「`scripts/selfdeploy/` の file の変更」、
または celeris（celerisctl の行は celerisctl）とその依存 crate の変更（逆依存の閉包）。秒は下の「足した時間」の実行での 1 本の時間。

| script | 旧の経路 | 新の cargo の試験 | 秒 |
|---|---|---|---|
| browser_ledger_credential_evidence.sh | 無し | 消した（`browser_ledger_release_stages.sh` の `exec` だけ。同じ試験を 2 回走らせない） | — |
| browser_ledger_default_target.sh | 無し | `celeris::selfdeploy_scripts browser_ledger_default_target` | 1.2 |
| browser_ledger_launcher_credential.sh | 無し | `celeris::selfdeploy_scripts browser_ledger_launcher_credential` | 0.7 |
| browser_ledger_release_stages.sh | 無し | `celeris::selfdeploy_scripts browser_ledger_release_stages` | 21.0 |
| bundle_includes_verify_helpers.sh | `celeris::cos_delivery_suite`（deployment_backup.rs） | `celeris::selfdeploy_scripts bundle_includes_verify_helpers` | 0.4 |
| credentiald_switch.sh | 無し | `celeris::selfdeploy_scripts credentiald_switch` | 8.3 |
| install_units_hot_dir.sh | 無し | `celeris::selfdeploy_scripts install_units_hot_dir` | 1.2 |
| local_state_layout.sh | 無し | `celeris::selfdeploy_scripts local_state_layout` | 16.1 |
| migrate_to_local_test.sh | 無し | `celeris::selfdeploy_scripts migrate_to_local_test` | 17.9 |
| pid_resolution_test.sh | 無し | `celeris::selfdeploy_scripts pid_resolution_test` | 0.3 |
| prepare_timeout_test.sh | 無し | `celeris::selfdeploy_scripts prepare_timeout_test` | 0.2 |
| promote_authorization_marker.sh | `celeris::cos_delivery_suite`（deployment_audit.rs）。`celeris::actor_trace_flow4` は前半だけを読む | `celeris::selfdeploy_scripts promote_authorization_marker`（actor_trace_flow4 はそのまま） | 38.2 |
| promote_backup_retention.sh | `celeris::cos_delivery_suite`（deployment_backup.rs） | `celeris::selfdeploy_scripts promote_backup_retention` | 1.4 |
| promote_backup_snapshot.sh | `celeris::cos_delivery_suite`（deployment_backup.rs） | `celeris::selfdeploy_scripts promote_backup_snapshot` | 10.8 |
| promote_handoff_settled.sh | 無し | `celeris::selfdeploy_scripts promote_handoff_settled` | 1.0 |
| promote_live_abort.sh | 無し | `celeris::selfdeploy_scripts promote_live_abort` | 31.3 |
| promote_web_follows_release.sh | 無し | `celeris::selfdeploy_scripts promote_web_follows_release` | 6.1 |
| prune_tests_stay_in_tmp.sh | 無し | `celeris::selfdeploy_scripts prune_tests_stay_in_tmp` | 0.2 |
| release_host_tests_gate.sh | 無し | `celeris::selfdeploy_scripts release_host_tests_gate` | 15.9 |
| release_lock_bundled_scripts.sh | 無し | `celeris::selfdeploy_scripts release_lock_bundled_scripts` | 24.6 |
| release_notes_promote.sh | 無し | `celerisctl::unmapped_suite release_notes_script::release_notes_promote`（celerisctl の binary が要る） | 0.6 |
| release_parallel_test_gate.sh | 無し | `celeris::selfdeploy_scripts release_parallel_test_gate` | 15.1 |
| release_prune_production_scale.sh | 無し | `celeris::selfdeploy_scripts release_prune_production_scale` | 4.5 |
| release_prune_stale_test_binaries.sh | 無し | `celeris::selfdeploy_scripts release_prune_stale_test_binaries` | 7.4 |
| release_record_summary_survives_prune.sh | 無し | `celeris::selfdeploy_scripts release_record_summary_survives_prune` | 12.0 |
| release_target_delete_retry.sh | 無し | `celeris::selfdeploy_scripts release_target_delete_retry` | 0.1 |
| release_target_settled_after_build.sh | 無し | `celeris::selfdeploy_scripts release_target_settled_after_build` | 0.1 |
| release_uses_scratch_lease.sh | 無し | `celeris::selfdeploy_scripts release_uses_scratch_lease` | 2.5 |
| release_web_bundle_requires_deps.sh | 無し | `celeris::selfdeploy_scripts release_web_bundle_requires_deps` | 7.7 |
| release_web_required.sh | 無し | `celeris::selfdeploy_scripts release_web_required` | 12.9 |
| repo_health_bundle.sh | 無し | `celeris::selfdeploy_scripts repo_health_bundle` | 0.6 |
| sync_skills.sh | `celeris::cos_skill_sync`（cos_skill_sync.rs） | `celeris::selfdeploy_scripts sync_skills` | 0.5 |
| test_snapshot_db.py | `celeris::cos_delivery_suite`（deployment_backup.rs） | `celeris::selfdeploy_scripts test_snapshot_db` | 2.8 |
| verify_web_app_start.sh | 無し | `celeris::selfdeploy_scripts verify_web_app_start` | 13.4 |
| web_follow_health_gate.sh | 無し | `celeris::selfdeploy_scripts web_follow_health_gate` | 5.2 |
| web_probe_owner_isolation.sh | 無し | `celeris::selfdeploy_scripts web_probe_owner_isolation` | 0.7 |

旧の経路があったのは 6 本（test-affected では celeris とその依存の変更のときだけ）。新では 35 本すべて（1 本は消した）。
`scripts/selfdeploy/tests/` の外で、`scripts/selfdeploy/` の変更で test-affected が選ぶ binary は次の 5 つ（今の木。`--list` の出力）:
`celeris-credentiald::installed_unit`（install-units.sh を起こす）、`celeris::actor_trace_flow4`（promote_authorization_marker.sh の前半で
promote.sh・rollback.sh を起こす）、`celeris::cos_delivery_suite`（releases_api.rs が path を data として書く）、`celeris::selfdeploy_scripts`、
`celerisctl::unmapped_suite`。

## 設計の決定と理由

詳細は ADR。要点:

- **release.sh に段を足さず、cargo の試験にした（D1）。** gate は `current` の release.sh で走るので、段を足すとこの変更を含む release の
  gate では走らず次の release からになる。cargo の試験はビルドする sha の木から走るので、最初の release から効き、rollback 後の gate でも
  走る。release の試験は偽の release.sh を丸ごと起こすので、段を足すと試験の中でまた全試験が走り、飛ばす切替が要る。落ちたときの記録は
  `cargo-test` 段の gate.json と log で足りる（下の受け入れ条件 4 で確かめた）。
- **script は隔離した環境で起こす（D2）。** worker と gate の環境は本番の `CELERIS_LOGS_DIR` などを持つ。環境を空にして PATH・LANG・
  LC_ALL・USER・LOGNAME だけを継ぎ、HOME・TMPDIR・`CELERIS_CHECK_SLOTS_DIR` を試験ごとの一時 dir にした。偽の release の試験は中で
  `test-parallel.sh` が host の検査の枠を取るので、枠の dir を一時 dir にしないと本物の枠を取り合う（初回の確認で `XDG_RUNTIME_DIR` が
  無い環境では 8 本が枠の dir を決められず落ち、`CELERIS_CHECK_SLOTS_DIR` を一時 dir にして通った）。出力は一時 file に書かせる
  （pipe だと、script が残した孫の process が pipe を握る間、試験が終わらない）。
- **道具が無いことを合格にしない（D3）。** 自動の経路では「走らなかった」ことが見えない。
- **test-affected は該当の試験 binary だけを選ぶ（D4）。** celeris crate 全体を足す案は採らない。script の変更は crate の code を変えないので、
  script を読まない約 1000 件の試験を足しても検出は増えない。install-units.sh を起こす試験は celeris-credentiald にあり、celeris だけでは
  漏れる。変えた `tests/*.sh` だけを直接走らせる案も採らない。`promote.sh` や `lib.sh` の変更がどの試験に効くかを別に書き写すことになり、
  起こし方（環境の隔離）も 2 つになる。選ぶ一覧を書かず `git grep` で探すので、新しい試験を足しても漏れない。
- 文書だけの変更で走る試験は増やしていない。選ぶ条件は `scripts/selfdeploy/` の下の file の変更だけ（文書の `docs/ops/selfdeploy.md` は対象外）。
  `scripts/dev/test-affected.sh` とその試験の変更では `scripts/dev/tests/test-affected-list.sh`（約 4 秒）を走らせる。この試験を呼ぶ自動の
  経路は今まで無かった。

## 試験と不変条件

既存の試験で検出できなかった理由: 経路の漏れ（どの試験が呼ばれないか）と test-affected の選択を確かめる試験が無かった。

- (1) dir の試験は自動の経路から漏れない: `celeris::selfdeploy_scripts every_script_has_a_cargo_test`（dir の file 集合 ＝ 起こす一覧、
  subdir は fixtures と `__pycache__` だけ）。
- (2) script が落ちると cargo の試験が落ちる: `a_failing_script_fails_its_test`。gate が落ちて記録が残る: `release_parallel_test_gate.sh` の 2b。
- (3) 環境の隔離: `scripts_run_in_an_isolated_environment`（`CARGO_`・`CELERIS_`・`SD_`・`NEXTEST_`・`XDG_` の変数は
  `CELERIS_CHECK_SLOTS_DIR` だけ、HOME は親と別で空）。
- (4) 選択: `scripts/dev/tests/test-affected-list.sh` の (h)。

## 受け入れ条件 3 の証拠: test-affected の選択と、直す前の版で落ちること

- `sh scripts/dev/tests/test-affected-list.sh` → `test-affected-list: ok`、exit 0（約 4 秒）。(h) は偽の repo で次を確かめる:
  `scripts/selfdeploy/promote.sh` の変更で `--list` が `selfdeploy: a::sd b::uses c::suite (理由: scripts/selfdeploy/ の変更。それを起こす・読む試験の binary)`
  （直接の試験 file・支援 file を取り込む binary・束）。`docs/ops/selfdeploy.md` だけの変更では `selfdeploy:` の行が無い。偽の cargo の
  nextest の引数が `nextest run --workspace -E binary_id(=a::sd) | binary_id(=b::uses) | binary_id(=c::suite)`。nextest が 100 で落ちると
  test-affected も落ちる。path を書く試験を消すと「起こす試験が無い」で落ちる。
- 直す前の test-affected.sh（`git merge-base HEAD main` の版を一時 dir の木に置き、新しい test-affected-list.sh で走らせた）→
  `FAIL: (h) selfdeploy change: got []`、exit 1。

## 受け入れ条件 4 の証拠: 足した試験が落ちると gate が落ちる

- `release_parallel_test_gate.sh` の 2b: 偽の nextest が `celeris::selfdeploy_scripts promote_live_abort` を落とす → release.sh が失敗、
  release の dir を作らない、gate.json は `failed_step == "cargo-test"`、`steps` の `cargo-test` が exit 100・`secs >= 0`・skip でない、
  `cargo_test.failed == 1`、`.build/<sha12>/.gate-cargo-test.log` に `test-parallel: failed: celeris::selfdeploy_scripts promote_live_abort`。
  隔離した環境で単独に走らせて ok（11 秒）。
- 本物の破壊でも確かめた: `scripts/selfdeploy/promote.sh` の先頭近くに `exit 9` を入れて
  `cargo nextest run --workspace -E 'binary_id(=celeris::selfdeploy_scripts)'` → exit 100、33 passed・4 failed
  （promote_live_abort・promote_backup_snapshot・credentiald_switch・promote_authorization_marker）、23.7 秒。promote.sh は戻し、
  `git diff` が空なのを確かめた。

## 足した時間

`cargo nextest run --workspace --no-fail-fast --status-level pass --test-threads 12 -E 'binary_id(=celeris::selfdeploy_scripts) | (binary_id(=celerisctl::unmapped_suite) & test(release_notes))'`
→ exit 0、38 passed、nextest の Summary 38.2 秒（ビルド済み、host の load 32〜45 の中で計測）。1 本ずつの秒の合計は 283.1 秒で、
並列で 38.2 秒になった。最長は promote_authorization_marker の 38.2 秒（旧の deployment_audit.rs でも走っていた）。
gate の `cargo-test` 段は workspace 全体を並列で走らせるので、延びる時間は 38 秒より短いはず（未計測。gate は走らせていない）。
消した旧の 3 file が起こしていた 6 本（約 54 秒分）は二重に走らない。

## 本番への移行

- release.sh・promote.sh・rollback.sh・lib.sh は変えていない。本番の config・unit・DB の書き換えは無い。
- 効く最初の release: この変更を含む最初の release の gate（`cargo-test` 段は、ビルドする sha の木の試験を走らせる）。
- 運用者の注意: (1) gate の `cargo-test` 段の時間が少し延びる（上の「足した時間」）。(2) sqlite3 と `/usr/bin/node` が無い host では
  `verify_web_app_start`・`promote_handoff_settled` が落ちる（本番の host には両方あるので、今は影響なし）。(3) `cargo-test` 段が
  `celeris::selfdeploy_scripts <script 名>` で落ちたら、その script を `bash scripts/selfdeploy/tests/<script 名>` で直接走らせると
  同じ出力が見える（cargo の試験は script の出力をそのまま失敗の message に入れる）。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main は `git merge-base HEAD main` から進んでいなかった（取り込みは不要だった）。
- `bash scripts/dev/test-affected.sh` → exit 0（1100 秒）。nextest `4366 tests run: 4366 passed (13 slow), 11 skipped`（599.9 秒）、
  doc test は全部 ok、`test-affected-list: ok`、`test-ts-verify: 20 passed, 0 failed`、test-runner-tmp の 2 本 ok、`script bundle SKIP: 0 件`。
  `selfdeploy の試験: celeris-credentiald::installed_unit celeris::actor_trace_flow4 celeris::cos_delivery_suite celeris::selfdeploy_scripts celerisctl::unmapped_suite`
  の行が出て、これらを走らせた。最後に scratch の後片付けの `rm: cannot remove …/own-eval: Permission denied` が 3 行出る
  （この変更が作る dir ではない。exit には効かない）。
- `cargo clippy --workspace --all-targets -- -D warnings` → exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check` → exit 0。
- `sh scripts/dev/progress-index.sh --check` → exit 0。

## 未解決

- gate を丸ごと走らせての `cargo-test` 段の延びは未計測（全体の試験は release gate だけで走らせる決まりのため）。

## 提案

1. `deploy/systemd/` の unit の変更でも、それを読む試験（`celeris-credentiald::installed_unit`・`install_units_hot_dir` など）を test-affected で
   選ぶ。今は `scripts/selfdeploy/` の変更だけを見る。
2. `celeris::cos_delivery_suite` は releases_api.rs が path を data として書くので選ばれる（script は起こさない）。選ぶ条件を
   「path `scripts/selfdeploy` を書く」から「script を起こす・読む」に絞るなら、印（例: `// selfdeploy-test`）を試験の file に書く形にできる。
   今は過剰に 1 binary を選ぶだけで、漏れは無いので直していない。
3. `scripts/dev/` の他の試験（`scripts/dev/tests/` の test-affected-list.sh 以外）の経路も、同じ一覧を作って確かめる。
