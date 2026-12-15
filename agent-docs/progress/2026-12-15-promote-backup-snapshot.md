---
title: 昇格前・rollback 前の DB の backup を 1 つの読み取り transaction の写しにし、検査してから最終の名前にする
tasks: [01M9XEQ0MDGSVSC24QGGBCT7DZ]
status: done
updated: 2026-12-15
---
# 昇格前・rollback 前の DB の backup を 1 つの読み取り transaction の写しにし、検査してから最終の名前にする

完了日: 2026-12-15

起点: 人の決定 2026-12-15T18:13Z。release 9ac82755e996 の昇格で、promote.sh の backup が 17:21:45Z から 45 分を超え、運用者の
timeout 2700 秒で打ち切られた。決定は [ADR 2026-12-15-promote-backup-read-snapshot](../adr/2026-12-15-promote-backup-read-snapshot.md)。

## 実装前 brief

1. 根本原因: `sqlite3 .backup` は 100 page ごとに読み取り transaction を開いて閉じ、その間に別の接続が書くと最初からやり直す。
   昇格の間は旧 daemon が書き続ける。症状は promote.sh の backup の時間（promote の log で 2026-12-13〜15 に 4 秒〜44 分 4 秒）と、
   打ち切ったときに最終の名前で残る途中の file。
2. 責務 owner: promote.sh の `backup_db` と rollback.sh の書き戻し前の写し。共通の処理は lib.sh、写しの本体は `snapshot_db.py`。
3. 再利用先: verify.sh が使う `snapshot_db.py` の `snapshot()`。`.partial` と rename の形は `task_core::backup_database` と
   daemon の定期 backup に合わせた。
4. 選択肢: `snapshot_db.py` を使う（採用）、`VACUUM INTO`、`backup(pages=-1)`。理由は ADR D1。
5. 新しい状態・分岐・fallback・port: 途中の file の名前 `<最終の名前>.partial`、`--keep-damaged`（rollback.sh だけ。ADR D4）。
   fallback と切替の flag は無し。
6. 撤去対象: promote.sh の `backup_db` と rollback.sh の `.backup`、試験の偽 sqlite3 の `.backup` の枝（3 本）、文書の `.backup` の記述。
7. 不変条件: 写しの途中の書き込みで最初に戻らない。最終の名前の file は検査済みの完全な写しだけ。backup に失敗したら新しい unit を
   起こさない。`unpromoted-release-no-takeover`（昇格中の印を置くのは backup の後）は変えない。確かめる試験は下の「試験」。

## 変更

- `promote-backup-snapshot fix: 昇格前・rollback 前の backup を 1 つの読み取り transaction の写しにし、integrity_check の後に最終の名前にする`
  - `scripts/selfdeploy/snapshot_db.py`: `--backup`（`.partial` に写す → 本番の接続を閉じる → `PRAGMA integrity_check` → rename。
    失敗・SIGTERM・SIGINT・SIGHUP では途中の file を消す）と `--keep-damaged`。引数 2 つだけの形（verify.sh）は変えていない。
  - `scripts/selfdeploy/lib.sh`: `sd_backup_db <dest> [--keep-damaged]`。秒数と integrity_check の結果、失敗の理由を promote の log に書く。
  - `scripts/selfdeploy/promote.sh`: live・停止→起動の両方が `sd_backup_db` を呼ぶ。失敗したら新しい unit を起こさない。停止→起動
    では旧 unit を起こし直してから止まる（今までは旧を止めたまま終わっていた）。
  - `scripts/selfdeploy/rollback.sh`: 同じ `sd_backup_db` に `--keep-damaged` を付けて呼ぶ（壊れた DB からの rollback を止めない）。
  - `scripts/selfdeploy/prune-backups.sh`: SIGKILL などで残った `.partial` のうち、最新の backup より古いものを消す。
  - 文書: ADR-0040・ADR-0041・ADR 2026-11-06・ADR 2026-10-10、`docs/ops/{selfdeploy,project-controller,local-disk-growth}.md`、
    `docs/architecture-map.md`、lib.sh の注釈。
- `promote-backup-snapshot record: 進捗を書き、signal の試験が無視された SIGINT を継がないようにする`
- `promote-backup-snapshot record: 提出時の HEAD の検査の結果を進捗に書く`

## 試験

新しい試験が守る不変条件と、既存の試験で検出できない理由:
- `scripts/selfdeploy/tests/test_snapshot_db.py`（`BackupTests` 6 件を追加）。既存の 2 件は `snapshot()` だけを見ていて、最終の名前・
  integrity_check・打ち切りを見ていなかった。
  - 写しの step の間に 8 回、別の接続が WAL に commit しても、残りの page 数が減り続け（最初に戻らない）、commit 前の 1200 行で、
    integrity_check が ok。commit の時点は backup API の progress の callback で決める。
  - 対照: 読み取り transaction を開かない写し（`.backup` と同じ 100 page ごと）では、残りの page 数が増え（やり直し）、中身は
    8 回の commit の後の 1192 行になる。上の判定がやり直しを検出できることを示す。
  - 写しの途中の例外、integrity_check が ok でない写し、SIGTERM・SIGINT・SIGHUP で、最終の名前も `.partial` も残らない。
- `scripts/selfdeploy/tests/promote_backup_snapshot.sh`（新規）。本物の promote.sh・rollback.sh・snapshot_db.py を一時 DB で丸ごと
  走らせる（systemctl・curl・ss は偽物）。既存の promote の試験は偽の sqlite3 が `.backup` を真似ていて、写しの中身と失敗を見ていなかった。
  - A: live で写しの途中に書き込む → 昇格は成功、backup は書き込み前の 600 行で ok。log に秒数と integrity_check が出る。
  - B 読めない DB・C 壊れた DB・D 写しの途中で process group に SIGTERM（運用者の `timeout` と同じ）: 昇格は失敗（1・1・143）、
    `*-pre-*` の file は残らず、`systemctl start celeris@<新>` は一度も呼ばれず、`current` は旧のまま。
  - D2: promote.sh だけに SIGTERM → exit 143、新しい unit は起きず、残る file は完全な backup。
  - E: 停止→起動で C → 新しい unit を起こさず、旧 unit を起こし直す。
  - F〜H: rollback --restore-db（写しの途中の書き込み・壊れた DB でも続ける・読めない DB では止める前に終わる）。戻し元に `.partial` を選ばない。
- `scripts/selfdeploy/tests/promote_backup_retention.sh` に 1 件追加: 古い `.partial` だけを消し、書いている最中の写しと他の名前を残す。
- 既存の `test_snapshot_db.py` の 2 件、`promote_backup_retention.sh` の 6 件、`bundle_includes_verify_helpers.sh` は変えていない。
  `promote_authorization_marker.sh`・`promote_live_abort.sh`・`credentiald_switch.sh` は、偽 sqlite3 の `.backup` の枝を消し、一時 DB を
  本物の SQLite の file にして本物の写しを通す形にした（確かめる項目は変えていない）。

どの経路で走るか: 新しい `crates/celeris/tests/cos_delivery_suite/deployment_backup.rs` が `test_snapshot_db.py`・
`promote_backup_snapshot.sh`・`promote_backup_retention.sh`・`bundle_includes_verify_helpers.sh` を起こす。
- release gate（`scripts/selfdeploy/release.sh` の nextest、全 crate）: 毎回走る。
- `bash scripts/dev/test-affected.sh`: celeris が対象のときに走る（この変更の検査で走った）。`scripts/selfdeploy/` だけの変更では
  celeris が対象にならず走らない（提案 1）。この 4 本は今まで、どの自動の経路からも呼ばれていなかった。

直す前の `.backup` で落ちること（1 回だけの確認。commit していない。本番の DB は使っていない）: promote.sh と同じ形の
`sqlite3 "file:<db>?mode=ro" ".backup '<file>'"` を strace で起こし、2000 回目の `pwrite64` で SIGSTOP で止め、止めている間に別の接続が
1 行消して commit してから再開した（6000 行・6754 page の一時 DB）。

| | 写しの行数（commit 前 6000） | 途中の file の名前 | 途中で SIGTERM の後に残る file |
|---|---|---|---|
| `sqlite3 .backup` | 5999（やり直した。読んだ page は 11754） | 最終の名前と `-journal` | 最終の名前と `-journal` |
| `snapshot_db.py --backup` | 6000 | `.partial` と `.partial-journal` | 無し |

## 本番への移行

DB の migration・config・systemd の unit の変更は無い。途中の file を手で消す作業も、この変更の後は SIGKILL のときだけになる。

**昇格で走る promote.sh の版**: 今動いている release（`current`）のもの。
- GUI・API・CoS の昇格は `crates/celeris/src/releases.rs` の `start_promote_with_launcher` が `<current>/scripts/promote.sh` を起こす
  （`current` に無いときだけ昇格先のもの。ADR-0041 D4）。
- 運用者の手の昇格も `/local/celeris/state/current/scripts/promote.sh <sha12>` を起こしている（2026-12-15 20:21Z の昇格の process の
  command line で確かめた）。promote.sh は隣の lib.sh と snapshot_db.py を読むので、版は起こした promote.sh の release で決まる。

**直しが効く最初の昇格**: この変更を含む最初の release を R1、その次の release を R2 とする。
1. R1 への昇格は前の版の promote.sh が走る。backup はまだ `sqlite3 .backup` で、時間に上限が無い。**timeout は 5400 秒のままにする。**
   打ち切ったときは、今までと同じく `<ts>-pre-<sha12>.sqlite3` と `-journal` の途中の file を人が消す（消さないと
   `rollback.sh --restore-db` の戻し元になりうる）。
2. R1 が `current` になった後の、R2 への昇格から直しが効く。**timeout を前の値（2700 秒）に戻してよいのは、この昇格から。**
3. R1 より前の release に rollback すると `current` がその release になり、次の昇格は 1 と同じ前の版に戻る。timeout も 5400 秒に戻す。

R1 への昇格から新しい版を使いたいときは、人の判断で `releases/<R1>/scripts/promote.sh <R1>` を起こせば効く。ただし ADR-0041 D4 は、
まだ一度も昇格していない promote.sh を走らせないために `current` のものを使うと決めているので、既定の手順にはしない。

**昇格の後に確かめること**（読むだけ。R2 以降）:

```sh
L="$(ls -t /local/celeris/state/logs/promote-*.log | head -n 1)"
grep -E 'backing up|backup (ok|DAMAGED|failed)' "$L"
```

- `backup ok: copied in <秒>s, integrity_check ok in <秒>s (<大きさ>)` が 1 行出る。前の版の行は `backup ok: 2.2G` だけで、秒数が無い
  （秒数が無ければ、前の版の promote.sh が走っている）。
- 目安: verify.sh の同じ写しは 16 秒（運用者の記録）、integrity_check は prune-backups.sh の実績（削除を含めて 4〜14 秒）と同じくらい。
  R2 の実際の値は未確認。
- `ls /local/celeris/state/backups/*.partial*` が何も出さない。
- `backup failed; …` のときは昇格していない。理由はその行と GUI の失敗の表示に出る。integrity_check が ok でないなら本番の DB を人が調べる。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

main の取り込み: 作業の間に main が進んだ（commit『offtick-rest record: 提出時の HEAD の検査の結果を進捗に書く（attempt 3）』まで）。
重なる file は無く、main の上へ衝突なしで rebase した。下の検査はその後の commit『promote-backup-snapshot record: 進捗を書き、
signal の試験が無視された SIGINT を継がないようにする』の時点で実行した（この節を足す commit は進捗だけ）。
- `bash scripts/dev/test-affected.sh`: exit 0（769 秒）。repo-health は verdict pass（new 0・worsened 0）。対象 crate は celeris・celerisctl。
  nextest 1012 passed・2 skipped、script bundle の SKIP 0 件。
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0。
- `cargo clippy --workspace -- -D warnings && cargo fmt --all -- --check`: exit 0。
- `sh scripts/dev/progress-index.sh --check`: exit 0。
- `cargo nextest run -p celeris --test cos_delivery_suite deployment_backup`: 4 passed（rebase の前に実行）。
- 単体: `python3 scripts/selfdeploy/tests/test_snapshot_db.py` 8 passed。`promote_backup_snapshot.sh`・`promote_backup_retention.sh`・
  `bundle_includes_verify_helpers.sh`・`promote_authorization_marker.sh`・`promote_live_abort.sh`・`credentiald_switch.sh`・
  `promote_handoff_settled.sh`・`promote_web_follows_release.sh`・`sync_skills.sh`・`prune_tests_stay_in_tmp.sh` はすべて exit 0
  （rebase の前に実行。rebase で scripts/selfdeploy は変わっていない）。

負荷による失敗の記録: rebase の前の 1 回目の `test-affected.sh` は exit 100 だった（1011 件のうち 13 件が落ちた。load average 約 29）。
落ちたのは daemon の tick と run の起動を待つ試験（`celeris` の `tests::a_publickey_cluster_with_a_ready_task_does_not_panic_the_first_tick_phase_81`、
`cap_probe_real_daemon` 4 件、`evidence_mode_e2e` 1 件、`trial_context_canary_e2e` 3 件、`unmapped_suite variant_propagation` 4 件）で、
この変更の経路（scripts と新しい試験 module）を通らない。同じ HEAD で 13 件だけを走らせ直すと 13 passed（13 秒）、`test-affected.sh` の
2 回目は exit 0（1011 passed）だった。

## 未解決事項

- 本番の DB での時間（写し・integrity_check）と、その間の WAL の伸びは測っていない（本番の DB に触らない制約）。R2 への昇格の log で確かめる。
- SIGKILL・host の停止で残った `.partial`（本番の DB の大きさで 2.2 GB）は、次に成功した昇格まで disk に残る。
- 停止→起動の昇格を backup の途中で打ち切ると、旧 daemon は止まったまま（今までと同じ。人が起こす）。

## 提案

1. `scripts/dev/test-affected.sh` が `scripts/selfdeploy/` の変更で celeris を対象に足す。今は script だけの変更が、試験を 1 本も
   走らせずに exit 0 になり、落ちるのは release gate になる。
2. `scripts/selfdeploy/tests/` には、どの自動の経路からも呼ばれない試験がまだある（例: `promote_live_abort.sh`・`credentiald_switch.sh`・
   `promote_handoff_settled.sh`）。release gate で走らせるかを別の task で決める。
3. `prune-backups.sh` の integrity_check は `mode=ro` で開くので、検査した backup の横に `-wal`・`-shm` を残す（本番の backups で各 backup に
   残っている。本体と一緒に消えるので害は無い）。`immutable=1` を付ければ残らない。
