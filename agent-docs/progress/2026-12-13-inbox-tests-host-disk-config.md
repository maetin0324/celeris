---
title: 受信箱を比べる試験の host の disk 設定（disk guard・disk_watch）の確認と固定
tasks: [01M9R6N4M8GPWVCZJC2MAQVQ4C]
status: done
updated: 2026-12-13
---
# 受信箱を比べる試験の host の disk 設定（disk guard・disk_watch）の確認と固定

完了日: 2026-12-13

依頼の出どころ: 運用者が 2026-12-13T17:16:29Z に取り次いだ人の決定（chat message `01M9R6FVRJS067JX0D98PWXT12`）。
[2026-12-12-cos-digest-fallback-extra-row.md](2026-12-12-cos-digest-fallback-extra-row.md) の「提案」1 だけを扱う。
提案 2（`build_cache_dir` の試験専用化）は扱わない。

結論: 受信箱に関わる試験のうち、build_dispatcher か celeris::run で dispatcher を作り、config に
`[dispatch] min_free_disk_pct` と `[maintenance] disk_watch` を書いていなかった 5 file を見つけた。
`credential_wait_notify.rs`・`root_done_summary.rs`・`instance_handoff.rs`・`script_runtime.rs`・
`crates/celeris/src/daemon/classify_tick/e2e.rs` である。5 file とも、686612fc71b0（統合『integrate wu/repair-helper』）の
直しと同じく、試験の config で両方を止めた。`daily_curation.rs` と `integration_api.rs` は dispatcher を作らず、
guard と disk_watch が走らないので直していない。製品 code、assert、期待値は変えていない。ignore と retry も足していない。

## 変更

- `inbox-host-disk fix: dispatcher を作る受信箱関連の試験の config で disk guard と disk_watch を止める` — 上の 5 file の
  試験の config に `[dispatch] min_free_disk_pct = 0.0` と `[maintenance] disk_watch = []` を足し、理由のコメントを付けた。
  差分は config の文字列とコメントだけ（5 file で +47 行・−1 行。−1 行は `script_runtime.rs` の `format!` の 1 行を書き直したもの）。

## host の disk を読む仕組み（根拠）

- disk guard: `Dispatcher::tick` は先頭で `refresh_disk_ready` を呼ぶ（`crates/task-dispatch/src/dispatcher.rs:1625`）。
  `HostMaintenance::check_disk_space`（`crates/task-dispatch/src/host_maintenance.rs:610`）は host の `/`・workspace root・
  build cache dir（scratch が有効なら scratch dir も）の空きを測る。空きが `min_free_disk_pct`（celeris の config の既定は 10。
  `crates/celeris/src/config/dispatch.rs:130`）を割るか、filesystem が読めないと、『ディスク不足 (infra)』の notice を積む
  （`host_maintenance.rs:658-676`）。同時に `disk_ready` を false にする。false の間は、dispatch（`dispatcher.rs:1707`）、
  review の回収（`dispatcher.rs:1684`）、評価 run（`dispatcher.rs:1714`）、CoS の run（`cos_chat/launch.rs:344`・`:396`）、
  cron（`cron_tick.rs:30`）が止まる。`min_free_disk_pct <= 0.0` なら何も測らずに true を返す（`host_maintenance.rs:611`）。
- disk_watch: build_dispatcher は `config.disk_watch_entries()` を `set_disk_watch` に渡す（`crates/celeris/src/daemon/bootstrap.rs:643`）。
  欄を省くと `/`・`/local`・`/tmp` を 80% / 95% で測る（`crates/celeris/src/config/maintenance.rs:21`）。warn と critical の
  notice は CoS の取り込みで受信箱の行になり、critical は human inbox に `disk_full` を出す。さらに critical の間は、genre の無い
  task と coding の task を dispatch しない（`dispatcher/dispatch_run.rs:160` の `held_by_disk_critical`）。entry が空なら
  `DiskWatchRunner::tick` は何も測らずに戻る（`crates/task-dispatch/src/disk_watch.rs:545`）。verify mode では tick の段ごと
  飛ばす（`host_maintenance.rs:299`）。
- notice から受信箱の行への経路は親 task の進捗の「原因と責務」節のとおり（`cos_chat/triage.rs` の notice の取り込み、
  `cos_chat/fallback.rs` の fallback の行）。
- task-dispatch の crate の中の試験はこの既定を使わない。共通の `DispatchConfig` は `min_free_disk_pct: 0.0`
  （`crates/task-dispatch/src/dispatcher/tests/mod.rs:216`・`:1353`）で、`set_disk_watch` を呼ばない。この表は celeris の
  config（`Config::load`）を使う試験に絞った。

## 試験ごとの host の disk 設定

行番号は提出時の HEAD の行。「修正前」は `git merge-base HEAD main` の版。

| 試験（file・試験名） | 受信箱の行の比べ方 | dispatcher・daemon | 修正前の disk 設定 | 対応と根拠 |
|---|---|---|---|---|
| `crates/celeris/tests/credential_wait_notify.rs` `wait_notify_register_verify_and_resume_once_through_the_fake_webhook` | 待機の受信箱 item は 1 件（:434）、`cos_inbox_items` の pending・running は 0 行（:442-445）、outbox は 1 行（:414・:448） | `build_dispatcher`（:375） | 無し（既定の guard 10%・disk_watch 3 path） | 直した。config :136-140 |
| `crates/celeris/tests/root_done_summary.rs` 4 試験 | 受信箱の triage の run と通知は数えない（:222・:264）。root 完了の CoS の run（:355・:422）、スレッドの書込み（:356）、Discord の通知（:337・:438）を 1 件で比べる | `build_dispatcher`（:125） | 無し | 直した。config :74-78。guard が低いと root 完了の CoS の run が起きない（下の「確認」） |
| `crates/celeris/tests/instance_handoff.rs` `verify_mode_never_dispatches_and_never_touches_daemon_instances` ほか（全 8 試験が同じ土台） | verify で `cos_inbox_items` と `chat_runs` が 0 行（:447-452） | `celeris::run`（:286・:302・:378・:619・:642） | 無し | 直した。共通の土台 `Env::with_body_and_grace` の config :130-134 |
| `crates/celeris/tests/script_runtime.rs` 22 試験 | script の受信箱の item を domain で 1 件探す（:507-518）。件数は比べない | `celeris::run`（:140） | 無し | 直した。`Env::config` :365-373 |
| `crates/celeris/tests/daily_curation.rs` | 受信箱を比べない。`inputs/inbox.json` の `attention` が配列かだけを見る（:224） | 作らない。`knowledge_curation::tick` を直接呼ぶ（:126）。config（:72）は cron の種だけに使う | 無し | 直さない。guard と disk_watch は `Dispatcher::tick` の中でしか走らない。`crates/celeris/src/knowledge_curation*` に host の disk を読む code は無い（`statvfs`・`fs_stats`・`disk` の grep で 0 件） |
| `crates/celeris/tests/integration_api.rs` | `/api/v1/inbox` から、この task の `unintegrated` item を探すだけ（:405-407・:538-540・:738-740・:763-765・:837-839）。件数は比べない | 作らない。API server（`ApiState`、:117）を立て、`sweep_stranded_branches` を直接呼ぶ（:369 ほか） | 無し | 直さない。dispatcher が無いので guard と disk_watch は走らない。`disk_full` は `disk_watch_state` の行から出るが、この試験の DB には行が無い。task-api に host の disk を読む code は無い |
| `crates/celeris/src/daemon/classify_tick/e2e.rs` 2 試験（未解決に挙がった 6 file の外） | 待機の受信箱 item の数（:467 で 1、:504・:555 で 0） | `build_dispatcher`（:279） | 無し | 直した。config :219-223 |
| `crates/celeris/tests/script_compare_cos_digest.rs` | `no re-apply` で受信箱の行（`cos_inbox_items`）が一致（:1102） | `support::script_compare::Env`（:57） | 固定済み（`support/script_compare.rs:414-418`、`write_config` の assert :444-450） | 不要（親 task で直した） |
| `crates/celeris/tests/script_generation_e2e.rs` | script の受信箱の open item が 1 件（:953・:1030） | `Env::with_config`（:128）→ `config_text` | 固定済み（同上） | 不要 |
| `crates/celeris/tests/routing_budget_suite/tick_scale_baseline.rs` | `cos_inbox_items` の pending・running が 0 行であることを落ち着きの条件に使う（:198-212） | `Env::new`（:280） | 固定済み（同上） | 不要 |
| `crates/celeris/src/daemon/cos_reload_tests.rs` | 受信箱の triage の run を数えない形で比べる（:81） | 試験の config（`write_config`） | 固定済み（:29-40） | 不要 |
| `actor_trace_flow2.rs`・`actor_trace_flow5.rs`・`actor_trace/support.rs`・`cos_delivery_suite/cos_chat_*`・`daemon/script_guard*_tests.rs`・`daemon/script_ops_measure_tests.rs`・`delivery/prepare_failure_inbox_tests.rs` | `cos_inbox_items` の数（例: `actor_trace_flow5.rs:226`）、human inbox の item | 作らない（store と notifier の関数を直接呼ぶ） | 該当無し | 不要。guard と disk_watch は走らない |

列挙の方法: `crates/celeris`・`crates/celerisctl`・`crates/campaign` の試験から、`human_inbox(`・`/inbox`・`cos_inbox_items`・
`script_inbox_open`・`InboxKind::` を読む file を grep で拾った。それに、dispatcher か daemon を作る file
（`build_dispatcher`・`celeris::run(`・`Dispatcher::new`・`dispatch_config()`）と、親 task が名指しした 6 file を合わせた。

## 直した試験が host の disk の状態に依らない根拠

- config の該当行（上の表の「対応と根拠」）。どの file も `Config::load`（`deny_unknown_fields`。欄名を間違えると読み込みで落ちる）
  を通し、`min_free_disk_pct = 0.0` で `check_disk_space` が :611 で戻る。disk_watch は entry が空なので `disk_watch.rs:545` で戻る。
  どちらも host の filesystem を測らない。
- 確認（作業ツリーだけで行い、commit していない）: 5 file の config の 2 つの表だけを、host が空き不足・使用率超過と答える値に
  一時的に替えた。替えたうえで、同じ nextest の filter（5 binary の 38 試験）を流し、終わったら `git checkout --` で戻した。
  - guard が「空きが足りない」と答える host（`min_free_disk_pct = 99.0`、disk_watch は空のまま）: exit 100、38 件中 8 件が失敗した。
    失敗したのは `credential_wait_notify` の 1 件（:414 の outbox 1 行が 0 行）、`classify_tick::e2e` の 1 件（:313 の待機の行が無い）、
    `instance_handoff` の 3 件（:287 の dispatch 待ち、:407・:654 の smoke が `Ready` のまま）、`root_done_summary` の 4 件中 3 件
    （:316 の 60 秒の待ちで通知が出ない）。
  - disk_watch が critical と答える host（`[[maintenance.disk_watch]] path = "/"`・`warn_pct = 1.0`・`critical_pct = 2.0`、guard は 0.0）:
    exit 100、38 件中 3 件が失敗した。失敗したのは `credential_wait_notify`（:261 の待機の行が無い）、`classify_tick::e2e`（:313）、
    `instance_handoff` の `a_newer_release_takes_over_while_the_old_one_finishes_its_run`（:287）。verify の試験は disk_watch を
    飛ばす（`host_maintenance.rs:299`）ので通った。
  - 直した config のまま: exit 0、38 件全部が通過（`credential_wait_notify` 2、`instance_handoff` 8、`root_done_summary` 4、
    `script_runtime` 22、`classify_tick::e2e` 2）。
  - `script_runtime` はどちらの変種でも 22 件が通った。この file の結果は今の assert では host の disk に依らない。それでも直したのは、
    この file の daemon が host の `/` などを測るためである。測った結果で notice と `disk_watch_state` の行を書き、scratch が有効な
    host では guard の緊急 GC（`host_maintenance.rs:643-644`）が既定の scratch dir に触れうる。
- 参考: 提出時の host（home-dev）は `/` 11%、`/local` 77%、`/tmp` 18%。`/local` は disk_watch の既定の warn 80% の 3 point 手前で、
  直す前の 5 file は `/local` が 80% を超えると warn の notice を受け、95% を超えると critical で止まる状態だった。

## 証拠（提出時の HEAD で実行。基準は git merge-base HEAD main）

- `cargo nextest run -p celeris --no-tests=fail --test credential_wait_notify --test root_done_summary --test instance_handoff --test script_runtime --lib -E 'binary(credential_wait_notify) | binary(root_done_summary) | binary(instance_handoff) | binary(script_runtime) | test(/classify_tick::e2e::/)'`
  → exit 0（38 tests run: 38 passed, 538 skipped）。
- `bash scripts/dev/test-affected.sh` → 結果は報告に書く（この記録の commit の後に流す）。
- `cargo clippy --workspace --all-targets -- -D warnings` → 結果は報告に書く。
- `cargo fmt --all -- --check` → exit 0。

## 再提出（attempt 2）

1 回目の提出の review は、受け入れ条件 0〜3 を reviewer が満たすと書いたうえで、全条件が
『health verdict missing or invalid in review.json』で fail になった（reviewer 01M9R8R5Q30G30DRF4HJFTNXXQ の review.json の
`health` に verdict が無かった）。同じ review で、celeris の決定的な検査（test-affected.sh・clippy・fmt・health）は pass だった。
落ちた原因は reviewer の出力の形で、差分ではない。そのため code と試験は変えず、この節だけを足して検査を流し直した。
main は 1 回目の提出から動いていない（`git merge-base HEAD main` は main の先頭と同じ）。
health の advisory（5 file に同じ config の塊を写した `duplicate_implementation`）は、下の「提案」の共通 helper の task で扱う。

## 未解決

- 次の試験 file でも、dispatcher か daemon を作る呼び出し（`build_dispatcher`・`celeris::run(`・`dispatch_config()` など）が
  grep に当たる。そのうえで config に disk の 2 つの表が無い。`crates/celeris/tests/` の `script_generation_daemon.rs`・
  `campaign_wiring_e2e.rs`・`evidence_mode_e2e.rs`・`trial_context_canary_e2e.rs`・`routing_eval_run.rs`・`tick_prod_copy_steps.rs`・
  `unpromoted_release.rs`・`unmapped_suite/legacy_event_startup.rs`・`unmapped_suite/variant_propagation.rs`・
  `browser_eval_surface_suite/workspace_roots.rs` と、`crates/celeris/src/` の `lib/tests.rs`・`daemon/api_chat_tests.rs`・
  `daemon/api_account_limits_tests.rs`・`accounts_admin/tests.rs` である。どれも受信箱の行を比べないので、この task の範囲
  （受信箱の行を比べる試験）の外として直していない。試験ごとの挙動は未確認で、dispatch を待つ試験なら host の空きが 10% を割ったとき
  同じ形で落ちうる。
- `build_cache_dir`・scratch dir の既定が host の HOME を指す件（親 task の提案 2）は扱っていない。

## 提案

- 上の「未解決」の 1 点目の試験も、dispatch を待つものは同じ 2 つの表で host の disk から切り離すとよい。試験ごとに config を
  書く今の形では、新しい試験が同じ漏れを繰り返す。試験の config を組み立てる共通の helper（`support/script_compare.rs` の
  `write_config` の assert のような検査を含むもの）に寄せるかは、別 task で決めるとよい。

## 本番への移行

無し。変えたのは試験の config の文字列とコメントだけで、製品 code、本番 DB、本番 config、migration は変えていない。本番の
`[dispatch] min_free_disk_pct` と `[maintenance] disk_watch` の扱いも変わらない。
