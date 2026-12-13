---
title: cos-digest-extra-row repro — fallback の行が 1 行多くなる経路と決定的な再現
tasks: [01M9P4YK0RD58B6JJRX2T6YB8Z]
status: done
updated: 2026-12-13
---
# cos-digest-extra-row repro（WorkUnit repro）

結論: 増えた行は、dispatcher の disk guard が積んだ通知を CoS の取り込み（`triage_notices`）が受信箱の行にし、CoS が無効
なので同じ tick の fallback が `fallback` にした行である。guard の「通知済み」の印は dispatcher の memory にしか無いので、
`ts_digest_pass` が dispatcher を作り直すと同じ不足をもう一度通知に積み、それが取り込まれる。発火の条件は、試験の config
（`config_text`）が guard の既定（`min_free_disk_pct = 10`）のまま host の disk を見ていること。再現の試験
`script_compare_cos_digest_ts_mode_extra_inbox_row_repro` はこの WorkUnit の commit で exit 100 で落ちる。
同じ形の行を足しうる経路がもう 1 つある（disk_watch。下の「もう 1 つの経路」）。leaf fix は `config_text` で両方を止める必要がある。

## 失敗の log

- file: `/local/celeris/data/workspaces/01M9MS9T3CBE822MAXF27SKTTA/runs/01M9MYFBY3M0V0ZDEXB8Q9P136/stdout.jsonl`
  （task 01M9MS9T3CBE の WU fix-ctx の `test-affected.sh` の出力。JSON の行 404、0 起点）
- `FAIL [ 2.134s] ( 694/4157) celeris::script_compare_cos_digest script_compare_cos_digest_ts_mode_falls_back_to_rust`
- `panicked at crates/celeris/tests/script_compare_cos_digest.rs:687:9: assertion `left == right` failed: no re-apply`
- message の直列化は left と right で一致。item の行は left が 3 行、right が 2 行:
  - left: `[["01M9N024P85W1H4542PFW0027B","fallback",null,"CoS が無効（cos.enabled=false）"],["run-a-done","observed","run-a-done","確認済み"],["run-b-stop","fallback",null,"CoS が無効（cos.enabled=false）"]]`
  - right: `[["run-a-done","observed","run-a-done","確認済み"],["run-b-stop","fallback",null,"CoS が無効（cos.enabled=false）"]]`
- 687 行は `ts_digest_pass` の `for again in [false, true]` の中の assert（同じ dispatcher の 2 回目の tick か、作り直した
  dispatcher の tick）。落ちたのは最初の `ts_falls_back`（`DIFFERENT_BUNDLE` の場面）。
- 増えた行の `source_key` は ULID で、時刻は 2026-12-12T11:26:24.968Z。

## 行を足す経路（行番号は base の commit、`$CELERIS_WU_BASE`）

1. `crates/celeris/tests/support/script_compare.rs:382` `config_text` は `[dispatch]` を書かないので、guard の下限は
   `crates/celeris/src/config/dispatch.rs:130` の既定 10%。`[workspace] build_cache_dir` も書かないので
   `crates/celeris/src/config/workspace.rs:52` の既定 `~/.local/celeris/build-cache`（host の HOME の下）になる。
2. `crates/task-dispatch/src/dispatcher.rs:1625` tick の頭の `refresh_disk_ready` → `host_maintenance.rs:318` →
   `host_maintenance.rs:610` `check_disk_space`。611 行の `min_free_disk_pct <= 0.0` の早期 return は試験では通らない。
   見る path は 626〜630 行の `/`・実効の workspace root（試験の一時 dir の `ws`）・`build_cache_dir`、scratch が有効なら
   633 行の scratch dir。
3. `crates/task-dispatch/src/disk_admission.rs:54` `find_low_disk` が、空きが下限を割る path か、statvfs できない path
   （68 行「cannot read the filesystem」）を返す。
4. `host_maintenance.rs:658〜676`: `self.disk_low` が false なら `notice_record`（kind bad_news、group_key
   `bad_news:project:none`）を積んで `disk_low = true` にする。`disk_low` は `HostMaintenance`（dispatcher の memory）
   にしか無いので、作り直した dispatcher は同じ不足をもう一度積む。
5. `crates/task-dispatch/src/dispatcher/cos_chat/launch.rs:329` `triage_ingest` → `triage.rs:372` 初回の
   `triage_reconcile` が、notice の cursor が無ければ最新の通知に置く（`triage.rs:526〜552`）。1 回目の dispatcher の
   通知は tick の頭で積まれ、この cursor の位置になるので取り込まれない。作り直した dispatcher では cursor が DB に
   あるので置き直さない。
6. `triage.rs:387` → `triage.rs:652` `triage_notices` が cursor より新しい通知を `cos_triage_ingest_batch`（695 行）で
   受信箱の行にする。`source_key` は通知の id（`triage.rs:337`、`notice_source`）なので ULID の行になる。
7. `triage.rs:401` `triage_fallback` → `fallback.rs:89` `unavailable_reason` が、CoS が無効なので 96 行の
   「CoS が無効（cos.enabled=false）」を返し、行は `fallback`・`run_id` null になる。

log と合うこと: 同じ dispatcher の 2 回目の tick は `disk_low` が true なので積まない。`baseline`（`digest_pass`）は
dispatcher を作り直さないので落ちない。落ちるのは `ts_digest_pass` の作り直しだけで、log の 687 行と同じ。
再現では通知の束は 1 つだけで（作り直した後の通知は同じ group_key の束に足される）、その束の id が増えた行の
`source_key` になった。log の ULID の時刻は束を作った時刻、つまり 1 回目の dispatcher の tick の時刻と読める。

## 他の通知の口が当たらない理由

- `crates/task-dispatch/src/dispatcher/route_failure.rs:183` `notify_account_auth_failed`: worker run の認証失敗で
  account が外れたときだけ。試験には task も worker run も無い。
- `crates/task-dispatch/src/dispatcher/review_spawn.rs:1321`: review の再同期が上限で止まった task だけ。task が無い。
- `crates/task-dispatch/src/dispatcher/project_wake.rs:837`: 案件の controller の通知。案件が無い。
- `crates/task-dispatch/src/cos_skill_gate.rs:41`: `launch.rs:340` の `launch.config.enabled && launch.skill_gate.ready(..)`
  からだけ呼ばれる。試験は `cos.enabled = false` なので呼ばれない（Env は KB の CoS skill も合わせて書いている）。
- `host_maintenance.rs:1100` の target sweep の通知: target sweep の保守 task を走らせたときだけ。task が無い。
- `dispatcher/housekeeping.rs:51` `task_ops::notify_feed::sync_notifications`: DB の events・reports・cron run から通知を
  作り、cursor は DB にある。試験の DB にはその材料が無く、作り直しで結果が変わらない。
- `crates/celeris/src/daemon/routing_guardrail.rs`・`completion_evidence_tick.rs` は daemon の口で、
  `Env::dispatcher()` の tick では走らない。

## もう 1 つの経路（disk_watch）と、log から決められないこと

- `crates/celeris/src/daemon/bootstrap.rs:643` `build_dispatcher`（`Env::dispatcher()` が使う）は
  `set_disk_watch(config.disk_watch_entries())` を呼ぶ。`config_text` は `[[maintenance.disk_watch]]` を書かないので、
  既定の `/`・`/local`・`/tmp`（80% / 95%、`crates/task-dispatch/src/disk_watch.rs:30`）を host で測る。
- `dispatcher.rs:1629` `tick_disk_watch` → `DiskWatchRunner::tick`（`disk_watch.rs:540`。60 秒に 1 回、前回の時刻は
  memory）→ `evaluate`（`disk_watch.rs:319`）が level の上がり（ok → warn）で kind disk の通知を積む。level は DB
  （`disk_watch_state`）にある。作り直した dispatcher は測り直すので、1 回目の測定が 80% 未満で作り直した後が 80% 以上なら
  通知が 1 つ増え、手順 5〜7 と同じく受信箱の行になる。
- 本番の DB（読み取りのみ）の事実: `feed_sources` に /local の warn の通知が 2026-12-12T10:38:21Z と 11:28:13Z にあり、
  失敗の時刻の前後で /local は 75〜80% を上下していた（level を下げるのは 75% 未満のとき）。本番の disk guard の通知
  （`dispatch:disk-low:*`）は 2026-10-14 が最後で、本番の guard は /local の空き 10% 未満を見ていない。
  `/` は 11%、`/home/rmaeda`（NFS、hard mount）は 13% の使用率（2026-12-13 の `df`）。
- 失敗の時刻にどちらが発火したかは log から決められない。通知の題（どの path か）は試験の一時 DB にあって消えており、
  試験は tracing を出さない。guard なら試験が見る path（`/`・/local の一時 dir・NFS の `~/.local/celeris`）のどれかの
  空きが 10% 未満か statvfs の失敗、disk_watch なら /local の 80% の上への跨ぎが 2 回の測定の間（1 秒未満）に起きた
  ことになる。本番の記録とは disk_watch の方が合う。
- leaf fix への申し送り: `config_text` で guard と disk_watch の両方を止める必要がある。`[dispatch] min_free_disk_pct = 0`
  と `[maintenance] disk_watch = []`（空の配列が通ることは `crates/celeris/src/config/maintenance_tests.rs:140` が
  確かめている）。guard だけを止めると disk_watch の経路が残り、同じ試験が負荷の下で落ちうる。
  関連して、既定の scratch dir は `build_cache_dir` の親の `scratch/`（host の `~/.local/celeris/scratch`）で、この host
  では NFS なので無効になるが、HOME が NFS でない host では scratch が有効になり、guard が発火すると緊急 GC がその dir に
  向かう。`build_cache_dir` を試験の dir の下に向けることも leaf fix で検討してほしい。

## 再現の方法

- 試験: `crates/celeris/tests/script_compare_cos_digest.rs` の `script_compare_cos_digest_ts_mode_extra_inbox_row_repro`。
- `env()`（`config_text` のまま）を作った後、`env.config.workspace.build_cache_dir` を、存在する祖先を持たない相対 path
  `"unreadable\0build-cache"` にし、scratch を止める（`env_with_low_disk_guard`）。guard は host の空きに依らず
  「cannot read the filesystem」で毎回発火する。
- 例に挙がっていた「試験の dir の下の存在しない path」は使えなかった。`crates/task-dispatch/src/scratch_gc.rs:283`
  `fs_stats` は存在する祖先まで辿って statvfs するので、絶対 path は祖先（最後は `/`）で必ず測れてしまう。config の
  読み込みは path を絶対にする（`workspace.rs:117` など）ので、読み込んだ後の Config の値を変えた。NUL を含む名前は
  cwd に依らず存在せず作れもしないので、試験が crate の dir に何かを作ることもない。scratch を止めるのは、既定の scratch
  dir が `build_cache_dir` の親から組まれ、相対 path になるのを避けるため。
- 試験側では TOML の表（`[dispatch]` など）を足していない。leaf fix が `config_text` に `[dispatch] min_free_disk_pct = 0`
  を足せば、guard は 611 行で止まり、この試験は通る（下の確認）。
- （再現作成時の歴史）この時点では通常 `ts_digest_pass` が自分で `env()` を作って検査本体を持ち、Env を受け取れなかった。
  そのため再現用の `ts_digest_pass_on` を別に追加し、通常 helper の検査本体はまだ変更しなかった。
  phase 2 では通常 `ts_digest_pass` が `env()` を作って `ts_digest_pass_on` に委譲する薄い wrapper になり、両経路が同じ
  digest 検査本体を使う。検査・assert の現行内容は変更していない。`no re-apply` の assert の文には、作り直した後かどうかと通知の一覧
  （id と題）を添えた。続く assert は `ts_falls_back` と同じ（message・item が基準と一致、記録 2 件、`applied_by` rust、
  `fallback.code` run_missing、outcome invalid_output）。
- `start_code(DIFFERENT_BUNDLE)` を使うので、node の bundle が無くても走る。

`agent-docs/guides/testing.md` の 4 方法を使わない理由: 原因は時刻でも並行でもない。guard の通知済みの印が process の
memory にしか無いことと、試験の config が host の disk を見ることが原因で、発火の条件は「guard が見る path の空きが
足りない・読めない」という外部の状態である。その状態を試験の Config の値で決定的に作れるので、時計の差し替え・出来事待ち・
SIGSTOP/SIGCONT・遅延の注入は要らない。CPU 負荷・cargo の並走・確率的な反復・再試行も使っていない。

## 結果（提出時の HEAD で実行）

- `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail -E 'test(=script_compare_cos_digest_ts_mode_extra_inbox_row_repro)'`
  → exit 100（`1 test run: 0 passed, 1 failed, 9 skipped`、2.38 秒）。assert の出力の抜粋:

  ```
  panicked at crates/celeris/tests/script_compare_cos_digest.rs:1132:9:
  assertion `left == right` failed: no re-apply (restarted dispatcher: true; notices [id, title]: [["01M9PKYA7EC8SQ0E2AM2N23V72","ディスク不足 (infra): unreadable\u0000build-cache: cannot read the filesystem. 新規 run を保留します。"]])
    left:  (…, "[[\"01M9PKYA7EC8SQ0E2AM2N23V72\",\"fallback\",null,\"CoS が無効（cos.enabled=false）\"],[\"run-a-done\",\"observed\",\"run-a-done\",\"確認済み\"],[\"run-b-stop\",\"fallback\",null,\"CoS が無効（cos.enabled=false）\"]]")
    right: (…, "[[\"run-a-done\",\"observed\",\"run-a-done\",\"確認済み\"],[\"run-b-stop\",\"fallback\",null,\"CoS が無効（cos.enabled=false）\"]]")
  ```

  増えた行の `source_key` は guard の通知の id と同じで、形は失敗の log の行と同じ（ULID・`fallback`・null・CoS が無効）。
  message の直列化は一致した（left と right の 1 つ目の要素が同じ）。
- 直しの見込みの確認（commit していない）: `config_text` に `[dispatch]` `min_free_disk_pct = 0` を一時的に足して
  `cargo nextest run -p celeris --test script_compare_cos_digest --no-tests=fail` → exit 0（`10 tests run: 10 passed`）。
  確認の後に `support/script_compare.rs` を元に戻した。
- `cargo fmt --all -- --check` → exit 0。`cargo clippy --workspace --all-targets -- -D warnings` → exit 0（2 分 13 秒）。
  `bash scripts/dev/test-affected.sh` は再現の試験が意図して落ちるので、この unit では exit 0 にならない（直しの unit で流す）。

## 再現作成時に変えていなかったもの（当時の履歴）

再現・config 修正時点では製品 code、既存の試験とその assert、`ts_digest_pass`・`ts_falls_back`・`world`・`baseline` などの
比較 helper、`crates/celeris/tests/support/script_compare.rs` を変えなかった。これは再現と config 修正を作成した当時の
範囲を示す記録である。phase 2 では通常 `ts_digest_pass` の重複していた検査本体を除き、`ts_digest_pass_on` への委譲に
変更した。現在の構成と共通化後の binary 全件の証拠は `repair-helper.md` を参照する。
